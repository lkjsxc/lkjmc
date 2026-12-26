package com.lkjsxc.lkjmc.proxy;

import com.google.gson.JsonObject;
import com.lkjsxc.lkjmc.common.CoreClient;
import com.lkjsxc.lkjmc.common.Messages;
import com.sun.net.httpserver.HttpServer;
import com.velocitypowered.api.event.Continuation;
import com.velocitypowered.api.event.player.PlayerChooseInitialServerEvent;
import com.velocitypowered.api.proxy.Player;
import com.velocitypowered.api.proxy.ProxyServer;
import com.velocitypowered.api.proxy.server.RegisteredServer;
import java.lang.reflect.*;
import java.net.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;
import java.util.concurrent.atomic.AtomicReference;
import net.kyori.adventure.text.Component;
import org.slf4j.Logger;

/** Runs the actual initial-routing handler with an isolated Core view and Velocity API doubles. */
public final class InitialConnectionTest {
  private static final String WORLD_ID = "00000000-0000-0000-0000-000000000001";

  public static void main(String[] args) throws Exception {
    SocietyRouteTest.check();
    ArrivalTest.check();
    Path credential = Files.createTempFile("initial-connection-", ".token");
    Files.writeString(credential, "isolated-test-credential-" + UUID.randomUUID());
    HttpServer view = HttpServer.create(new InetSocketAddress("127.0.0.1", 0), 0);
    view.createContext(
        "/internal/v1/game/view",
        exchange -> {
          exchange.getRequestBody().readAllBytes();
          byte[] body =
              """
              {"servers":[{"id":"00000000-0000-0000-0000-000000000001",
                "name":"Modded world","software":"forge","version":"1.21.1",
                "listing":{"requires_client_mods":true,"connection_mode":"proxy",
                  "bedrock":false}}]}
              """
                  .getBytes(StandardCharsets.UTF_8);
          exchange.sendResponseHeaders(200, body.length);
          try (var response = exchange.getResponseBody()) {
            response.write(body);
          }
        });
    // What Core knows now; the proxy may still hold an older language.
    var accountLanguage = new AtomicReference<String>();
    view.createContext(
        "/internal/v1/game/profile/",
        exchange -> {
          byte[] body =
              ("{\"language\":\"" + accountLanguage.get() + "\"}").getBytes(StandardCharsets.UTF_8);
          exchange.sendResponseHeaders(200, body.length);
          try (var response = exchange.getResponseBody()) { response.write(body); }
        });
    var cancelled = new java.util.concurrent.atomic.AtomicInteger();
    view.createContext(
        "/internal/v1/game/route",
        exchange -> {
          JsonObject request = com.google.gson.JsonParser.parseString(
              new String(exchange.getRequestBody().readAllBytes(), StandardCharsets.UTF_8))
              .getAsJsonObject();
          if (!request.get("join_phase").getAsString().equals("cancel"))
            throw new AssertionError("Hub must cancel through the authoritative route");
          byte[] body = ("{\"cancelled\":" + cancelled.get() + "}")
              .getBytes(StandardCharsets.UTF_8);
          exchange.sendResponseHeaders(200, body.length);
          try (var response = exchange.getResponseBody()) { response.write(body); }
        });
    view.start();
    try (CoreClient core =
        new CoreClient(URI.create("http://127.0.0.1:" + view.getAddress().getPort()), credential)) {
      checkOrder();
      for (String language : new String[] {"en", "ja"}) {
        accountLanguage.set(language);
        check(core, language, "bedrock", true, true, "game.modded.bedrock");
        check(
            core, language, "java", true, false, "text.the_lobby_is_unavailable_please_reconnect");
        check(
            core, language, "java", false, true, "text.the_lobby_is_unavailable_please_reconnect");
        check(core, language, "java", true, true, null);
        cancelled.set(1);
        checkHub(core, language, language, true);
        cancelled.set(0);
        checkHub(core, language, language, false);
        String old = language.equals("en") ? "ja" : "en";
        checkHub(core, old, language, false);
        checkUnknownWorld(core, old, language);
      }
    } finally {
      view.stop(0);
      Files.deleteIfExists(credential);
    }
    System.out.println("Initial connection screens and routing passed in English and Japanese");
  }

  private static void check(
      CoreClient core,
      String language,
      String client,
      boolean ready,
      boolean targetAvailable,
      String expectedId)
      throws Exception {
    UUID playerId = UUID.randomUUID();
    AtomicReference<Component> disconnected = new AtomicReference<>();
    Player player =
        stub(
            Player.class,
            (object, method, args) ->
                switch (method.getName()) {
                  case "getUniqueId" -> playerId;
                  case "getRawVirtualHost" -> Optional.of("lkjsxc.com");
                  case "getProtocolVersion" -> null;
                  case "disconnect" -> {
                    disconnected.set((Component) args[0]);
                    yield null;
                  }
                  default ->
                      throw new AssertionError("Unexpected Player call: " + method.getName());
                });
    RegisteredServer target =
        stub(
            RegisteredServer.class,
            (object, method, args) -> {
              throw new AssertionError("Unexpected server call: " + method.getName());
            });
    ProxyServer proxy =
        stub(
            ProxyServer.class,
            (object, method, args) -> {
              if (method.getName().equals("getServer")) {
                if (!args[0].equals("lkjmc-" + WORLD_ID))
                  throw new AssertionError("Modded client was routed through the lobby");
                return targetAvailable ? Optional.of(target) : Optional.empty();
              }
              throw new AssertionError("Unexpected proxy call: " + method.getName());
            });
    Logger log = stub(Logger.class, (object, method, args) -> null);
    LkjmcProxy plugin = new LkjmcProxy(proxy, log, Path.of(System.getProperty("java.io.tmpdir")));
    try {
      field(LkjmcProxy.class, "core").set(plugin, core);
      field(LkjmcProxy.class, "ready").set(plugin, ready);
      field(LkjmcProxy.class, "society")
          .set(plugin, new SocietyRoute("society.lkjsxc.com", target, () -> Set.of(playerId)));
      field(LkjmcProxy.class, "lobby").set(plugin, UUID.randomUUID());
      know(plugin, playerId, language);
      Class<?> sessionType = Class.forName(LkjmcProxy.class.getName() + "$Session");
      var constructor = sessionType.getDeclaredConstructor(Player.class, JsonObject.class);
      constructor.setAccessible(true);
      Object session =
          constructor.newInstance(
              player,
              CoreClient.object(
                  "client",
                  client,
                  "account_id",
                  UUID.randomUUID(),
                  "session_id",
                  UUID.randomUUID()));
      field(sessionType, "hostTarget").set(session, WORLD_ID);
      map(plugin, "sessions").put(playerId, session);
      var event = new PlayerChooseInitialServerEvent(player, null);
      plugin
          .initial(event)
          .execute(
              new Continuation() {
                public void resume() {}

                public void resumeWithException(Throwable failure) {
                  throw new AssertionError(failure);
                }
              });
      if (expectedId == null) {
        if (disconnected.get() != null || event.getInitialServer().orElseThrow() != target)
          throw new AssertionError("Java player did not reach the modded forced host");
      } else {
        Component expected =
            Chat.screen(
                Messages.text(language, "game.screen.refused"),
                expectedId.equals("game.modded.bedrock")
                    ? Messages.text(language, expectedId, "Modded world")
                    : Messages.text(language, expectedId));
        if (!expected.equals(disconnected.get()))
          throw new AssertionError(
              "Wrong disconnect screen for "
                  + language
                  + ": "
                  + expectedId
                  + "; received "
                  + disconnected.get());
        if (event.getInitialServer().isPresent())
          throw new AssertionError("Refused connection was assigned an initial server");
      }
    } finally {
      // Close only executors owned by this test instance; no proxy lifecycle/services are running.
      ((java.util.concurrent.ExecutorService) field(LkjmcProxy.class, "io").get(plugin)).close();
      ((java.util.concurrent.ExecutorService) field(LkjmcProxy.class, "timers").get(plugin))
          .close();
    }
  }

  /** A projection asked for before the change may arrive after it. */
  private static void checkOrder() {
    UUID player = UUID.randomUUID();
    Languages languages = new Languages();
    long projection = languages.ask(), profile = languages.ask();
    languages.learn(player, "en", profile);
    languages.learn(player, "ja", projection);
    if (!"en".equals(languages.get(player)))
      throw new AssertionError("An older answer replaced the current language");
    languages.learn(player, "ja", languages.ask());
    if (!"ja".equals(languages.get(player)))
      throw new AssertionError("A newer answer was ignored");
    languages.retain(Set.of());
    if (languages.get(player) != null) throw new AssertionError("A departed player was kept");
  }

  /** The account's language changed in a menu or on the Web since the last projection. */
  private static void checkUnknownWorld(CoreClient core, String known, String language)
      throws Exception {
    UUID playerId = UUID.randomUUID();
    var received = new java.util.concurrent.CompletableFuture<Component>();
    Player player = stub(Player.class, (object, method, args) -> switch (method.getName()) {
      case "getUniqueId" -> playerId;
      case "getProtocolVersion" -> null;
      case "sendMessage" -> { received.complete((Component) args[0]); yield null; }
      default -> throw new AssertionError("Unexpected Player call: " + method.getName());
    });
    LkjmcProxy plugin = new LkjmcProxy(stub(ProxyServer.class,
        (object, method, args) -> { throw new AssertionError("Unexpected proxy call"); }),
        stub(Logger.class, (object, method, args) -> null), Path.of(System.getProperty("java.io.tmpdir")));
    try {
      field(LkjmcProxy.class, "core").set(plugin, core);
      know(plugin, playerId, known);
      Class<?> type = Class.forName(LkjmcProxy.class.getName() + "$Session");
      var constructor = type.getDeclaredConstructor(Player.class, JsonObject.class);
      constructor.setAccessible(true);
      map(plugin, "sessions").put(playerId, constructor.newInstance(player, CoreClient.object(
          "account_id", UUID.randomUUID(), "session_id", UUID.randomUUID())));
      var go = LkjmcProxy.class.getDeclaredMethod("go", Player.class, String[].class);
      go.setAccessible(true);
      go.invoke(plugin, player, new String[] {"zzzz-no-such-world"});
      Component result = received.get(5, java.util.concurrent.TimeUnit.SECONDS);
      Component expected = Chat.line(com.lkjsxc.lkjmc.common.Tone.WARN,
          Messages.text(language, "game.go.unknown", "zzzz-no-such-world"));
      if (!expected.equals(result))
        throw new AssertionError("Answered in a language the account no longer uses: " + result);
    } finally {
      ((java.util.concurrent.ExecutorService) field(LkjmcProxy.class, "io").get(plugin)).close();
      ((java.util.concurrent.ExecutorService) field(LkjmcProxy.class, "timers").get(plugin)).close();
    }
  }

  private static void know(LkjmcProxy plugin, UUID player, String language) throws Exception {
    Languages languages = (Languages) field(LkjmcProxy.class, "languages").get(plugin);
    languages.learn(player, language, languages.ask());
  }

  /** A queued move may not have an action bar yet, or may have lost its progress projection. */
  private static void checkHub(
      CoreClient core, String known, String language, boolean pending) throws Exception {
    UUID playerId = UUID.randomUUID(), lobby = UUID.randomUUID();
    var received = new java.util.concurrent.CompletableFuture<Component>();
    var arrival = new java.util.concurrent.CompletableFuture<byte[]>();
    var backend = stub(com.velocitypowered.api.proxy.ServerConnection.class, (object, method, args) -> {
      if (method.getName().equals("sendPluginMessage")) { arrival.complete((byte[])args[1]); return true; }
      throw new AssertionError("Unexpected lobby backend call: " + method.getName());
    });
    Player player = stub(Player.class, (object, method, args) -> switch (method.getName()) {
      case "getUniqueId" -> playerId;
      case "getCurrentServer" -> Optional.of(backend);
      case "sendMessage" -> { received.complete((Component) args[0]); yield null; }
      default -> throw new AssertionError("Unexpected Player call: " + method.getName());
    });
    LkjmcProxy plugin = new LkjmcProxy(stub(ProxyServer.class,
        (object, method, args) -> { throw new AssertionError("Hub must not initiate another move"); }),
        stub(Logger.class, (object, method, args) -> null), Path.of(System.getProperty("java.io.tmpdir")));
    try {
      field(LkjmcProxy.class, "core").set(plugin, core);
      field(LkjmcProxy.class, "lobby").set(plugin, lobby);
      Path key=Files.createTempFile("hub-test-bridge", ".key");
      byte[] keyBytes=new byte[32];new java.security.SecureRandom().nextBytes(keyBytes);
      Files.writeString(key,HexFormat.of().formatHex(keyBytes));
      var bridge=new com.lkjsxc.lkjmc.common.SignedBridge(key);Files.delete(key);
      field(LkjmcProxy.class,"bridge").set(plugin,bridge);
      know(plugin, playerId, known);
      Class<?> type = Class.forName(LkjmcProxy.class.getName() + "$Session");
      var constructor = type.getDeclaredConstructor(Player.class, JsonObject.class);
      constructor.setAccessible(true);
      Object session = constructor.newInstance(player, CoreClient.object(
          "account_id", UUID.randomUUID(), "session_id", UUID.randomUUID()));
      field(type, "serverId").set(session, lobby);
      map(plugin, "sessions").put(playerId, session);
      var hub = LkjmcProxy.class.getDeclaredMethod("hub", Player.class);
      hub.setAccessible(true);
      hub.invoke(plugin, player);
      Component result = received.get(5, java.util.concurrent.TimeUnit.SECONDS);
      Component expected = Chat.line(com.lkjsxc.lkjmc.common.Tone.INFO, Messages.text(language,
          pending ? "text.travel_cancelled_choose_a_server_when_you_are_ready" : "game.hub.already"));
      if (!expected.equals(result)) throw new AssertionError("Hub ignored an unpainted move");
      var decoded=((com.lkjsxc.lkjmc.common.SignedBridge)field(LkjmcProxy.class,"bridge").get(plugin)).decode(arrival.get(5,java.util.concurrent.TimeUnit.SECONDS));
      if (!decoded.get("op").getAsString().equals("lobby-arrival")
          || !decoded.get("native_uuid").getAsString().equals(playerId.toString()))
        throw new AssertionError("Local hub did not request an authenticated exact arrival");
    } finally {
      ((java.util.concurrent.ExecutorService) field(LkjmcProxy.class, "io").get(plugin)).close();
      ((java.util.concurrent.ExecutorService) field(LkjmcProxy.class, "timers").get(plugin)).close();
    }
  }

  private static Field field(Class<?> type, String name) throws Exception {
    Field field = type.getDeclaredField(name);
    field.setAccessible(true);
    return field;
  }

  @SuppressWarnings("unchecked")
  private static Map<Object, Object> map(LkjmcProxy plugin, String name) throws Exception {
    return (Map<Object, Object>) field(LkjmcProxy.class, name).get(plugin);
  }

  private static <T> T stub(Class<T> type, InvocationHandler handler) {
    return type.cast(
        java.lang.reflect.Proxy.newProxyInstance(
            type.getClassLoader(), new Class<?>[] {type}, handler));
  }
}
