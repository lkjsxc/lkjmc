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
    view.start();
    try (CoreClient core =
        new CoreClient(URI.create("http://127.0.0.1:" + view.getAddress().getPort()), credential)) {
      for (String language : new String[] {"en", "ja"}) {
        check(core, language, "bedrock", true, true, "game.modded.bedrock");
        check(
            core, language, "java", true, false, "text.the_lobby_is_unavailable_please_reconnect");
        check(
            core, language, "java", false, true, "text.the_lobby_is_unavailable_please_reconnect");
        check(core, language, "java", true, true, null);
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
      field(LkjmcProxy.class, "lobby").set(plugin, UUID.randomUUID());
      map(plugin, "languages").put(playerId, language);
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
