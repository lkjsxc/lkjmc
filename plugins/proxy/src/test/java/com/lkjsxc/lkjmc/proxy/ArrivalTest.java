package com.lkjsxc.lkjmc.proxy;

import com.google.gson.JsonObject;
import com.lkjsxc.lkjmc.common.CoreClient;
import com.sun.net.httpserver.HttpServer;
import com.velocitypowered.api.event.Continuation;
import com.velocitypowered.api.event.player.ServerConnectedEvent;
import com.velocitypowered.api.proxy.Player;
import com.velocitypowered.api.proxy.ProxyServer;
import com.velocitypowered.api.proxy.server.*;
import java.lang.reflect.Field;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Proxy;
import java.net.InetSocketAddress;
import java.net.URI;
import java.nio.file.*;
import java.util.*;
import java.util.concurrent.atomic.AtomicBoolean;
import org.slf4j.Logger;

/** A player arrives in a world at the moment Core restarts, or after Core refused the session. */
final class ArrivalTest {
  static void check() throws Exception {
    if (disconnected(503))
      throw new AssertionError("A short Core outage disconnected a player who had arrived");
    if (!disconnected(403)) throw new AssertionError("A refused session stayed connected");
  }

  private static boolean disconnected(int status) throws Exception {
    HttpServer http = HttpServer.create(new InetSocketAddress("127.0.0.1", 0), 0);
    http.createContext(
        "/",
        exchange -> {
          exchange.sendResponseHeaders(status, 2);
          try (var out = exchange.getResponseBody()) {
            out.write("{}".getBytes());
          }
        });
    http.start();
    Path credential = Files.createTempFile("arrival-", ".token");
    Files.writeString(credential, "isolated-test-credential-" + UUID.randomUUID());
    UUID world = UUID.randomUUID(), playerId = UUID.randomUUID();
    var kicked = new AtomicBoolean();
    Player player =
        stub(
            Player.class,
            (o, m, a) ->
                switch (m.getName()) {
                  case "getUniqueId" -> playerId;
                  case "getCurrentServer" -> Optional.empty();
                  case "disconnect" -> {
                    kicked.set(true);
                    yield null;
                  }
                  default -> null;
                });
    var info = new ServerInfo("lkjmc-" + world, new InetSocketAddress("127.0.0.1", 1));
    RegisteredServer target = stub(RegisteredServer.class, (o, m, a) -> info);
    LkjmcProxy plugin =
        new LkjmcProxy(
            stub(ProxyServer.class, (o, m, a) -> null),
            stub(Logger.class, (o, m, a) -> null),
            Path.of("."));
    try (CoreClient core =
        new CoreClient(URI.create("http://127.0.0.1:" + http.getAddress().getPort()), credential)) {
      field("core").set(plugin, core);
      field("lobby").set(plugin, UUID.randomUUID());
      map(plugin, "servers").put(world, CoreClient.object("name", "World"));
      var type = Class.forName(LkjmcProxy.class.getName() + "$Session");
      var constructor = type.getDeclaredConstructor(Player.class, JsonObject.class);
      constructor.setAccessible(true);
      var data =
          CoreClient.object("account_id", UUID.randomUUID(), "session_id", UUID.randomUUID());
      map(plugin, "sessions").put(playerId, constructor.newInstance(player, data));
      plugin
          .connected(new ServerConnectedEvent(player, target, null))
          .execute(
              new Continuation() {
                public void resume() {}

                public void resumeWithException(Throwable failure) {
                  throw new AssertionError(failure);
                }
              });
      return kicked.get();
    } finally {
      plugin.shutdown(null);
      http.stop(0);
      Files.deleteIfExists(credential);
    }
  }

  private static Field field(String name) throws Exception {
    Field field = LkjmcProxy.class.getDeclaredField(name);
    field.setAccessible(true);
    return field;
  }

  @SuppressWarnings("unchecked")
  private static Map<UUID, Object> map(LkjmcProxy plugin, String name) throws Exception {
    return (Map<UUID, Object>) field(name).get(plugin);
  }

  private static <T> T stub(Class<T> type, InvocationHandler handler) {
    return type.cast(Proxy.newProxyInstance(type.getClassLoader(), new Class<?>[] {type}, handler));
  }
}
