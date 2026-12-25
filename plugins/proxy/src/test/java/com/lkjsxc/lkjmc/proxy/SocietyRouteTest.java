package com.lkjsxc.lkjmc.proxy;

import com.google.gson.JsonParser;
import com.velocitypowered.api.event.Continuation;
import com.velocitypowered.api.event.EventTask;
import com.velocitypowered.api.event.connection.LoginEvent;
import com.velocitypowered.api.event.player.*;
import com.velocitypowered.api.plugin.PluginManager;
import com.velocitypowered.api.proxy.Player;
import com.velocitypowered.api.proxy.ProxyServer;
import com.velocitypowered.api.proxy.config.ProxyConfig;
import com.velocitypowered.api.proxy.server.RegisteredServer;
import com.velocitypowered.api.proxy.server.ServerPing;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.Optional;
import java.util.UUID;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicReference;
import net.kyori.adventure.text.Component;

/** One public listener, one source address, two destinations. No external services. */
final class SocietyRouteTest {
  static void check() throws Exception {
    var online = new AtomicBoolean(true);
    var running = new AtomicBoolean(true);
    var id = UUID.randomUUID();
    var user = new AtomicReference<>(id);
    var host = new AtomicReference<>("SOCIETY.lkjsxc.com.:25565");
    var reason = new AtomicReference<Component>();
    Player player =
        stub(
            Player.class,
            (o, m, a) ->
                switch (m.getName()) {
                  case "getUniqueId" -> user.get();
                  case "getRawVirtualHost" -> Optional.of(host.get());
                  case "getCurrentServer" -> Optional.empty();
                  case "isOnlineMode" -> online.get();
                  case "disconnect" -> {
                    reason.set((Component) a[0]);
                    yield null;
                  }
                  default -> throw new AssertionError(m);
                });
    ServerPing ping =
        ServerPing.builder()
            .version(new ServerPing.Version(774, "1.21.11"))
            .description(Component.text("test"))
            .build();
    RegisteredServer target =
        stub(
            RegisteredServer.class,
            (o, m, a) -> {
              if (!m.getName().equals("ping")) throw new AssertionError(m);
              return running.get()
                  ? CompletableFuture.completedFuture(ping)
                  : CompletableFuture.failedFuture(new java.net.ConnectException());
            });
    RegisteredServer lobby =
        stub(
            RegisteredServer.class,
            (o, m, a) -> {
              throw new AssertionError(m);
            });
    ProxyServer proxy =
        stub(
            ProxyServer.class,
            (o, m, a) ->
                switch (m.getName()) {
                  case "getConfiguration" -> stub(ProxyConfig.class, (cfg, method, args) -> true);
                  case "getPluginManager" -> stub(PluginManager.class, (pm, method, args) -> false);
                  case "getServer" -> Optional.of(a[0].equals("society-pilot") ? target : lobby);
                  default -> throw new AssertionError(m);
                });
    LkjmcProxy plugin = new LkjmcProxy(proxy, null, Path.of("."));
    var file = Files.createTempFile("membership", ".txt");
    try {
      var config =
          JsonParser.parseString(
                  """
                  {"host":"society.lkjsxc.com","server":"society-pilot","membership":"crew"}
                  """)
              .getAsJsonObject();
      var configured = SocietyRoute.configured(proxy, config);
      var route =
          new SocietyRoute(configured.host(), configured.server(), () -> SocietyRoute.current(file, 100));
      Files.writeString(file, "110\n" + id + "\n");
      set(plugin, "society", route);
      set(plugin, "ready", true);
      checkLogin(plugin, player, true);
      online.set(false);
      checkLogin(plugin, player, false);
      online.set(true);
      user.set(UUID.randomUUID());
      checkLogin(plugin, player, false);
      user.set(id);
      var initial = new PlayerChooseInitialServerEvent(player, lobby);
      run(plugin.initial(initial));
      if (initial.getInitialServer().orElseThrow() != target)
        throw new AssertionError("wrong destination");
      var connect = new ServerPreConnectEvent(player, target);
      run(plugin.connecting(connect));
      if (!connect.getResult().isAllowed()) throw new AssertionError("valid path blocked");
      run(plugin.connected(new ServerConnectedEvent(player, target, null)));
      if (reason.get() != null) throw new AssertionError("valid player disconnected");
      route.enforce(List.of(player));
      if (reason.get() != null) throw new AssertionError("current member disconnected");
      for (String bad : List.of("110", "100\n" + id, "221\n" + id, "110\n" + id + "\nbad")) {
        Files.writeString(file, bad);
        checkLogin(plugin, player, false);
        route.enforce(List.of(player));
        if (!SocietyRoute.DENIED.equals(reason.getAndSet(null))) throw new AssertionError("revoke");
      }
      Files.delete(file);
      checkLogin(plugin, player, false);
      Files.writeString(file, "110\n" + id);
      checkLogin(plugin, player, true);
      var redirected = new ServerPreConnectEvent(player, lobby);
      run(plugin.connecting(redirected));
      if (redirected.getResult().isAllowed()) throw new AssertionError("redirect allowed");
      reason.set(null);
      running.set(false);
      var stopped = new ServerPreConnectEvent(player, target);
      run(plugin.connecting(stopped));
      if (stopped.getResult().isAllowed() || !SocietyRoute.STOPPED.equals(reason.get()))
        throw new AssertionError("stopped server");
      var failure =
          new KickedFromServerEvent(
              player, target, null, true, KickedFromServerEvent.RedirectPlayer.create(lobby));
      plugin.backendFailure(failure);
      if (!(failure.getResult() instanceof KickedFromServerEvent.DisconnectPlayer))
        throw new AssertionError("fell back into lobby");
      for (String other :
          new String[] {"lkjsxc.com", "society.lkjsxc.com.invalid", "other.lkjsxc.com", ""}) {
        host.set(other);
        if (route.selected(player)) throw new AssertionError("host collision");
      }
    } finally {
      Files.deleteIfExists(file);
      plugin.shutdown(null);
    }
    System.out.println(
        "Society hostname, online identity, whitelist, pre-connect, arrival, stop and fallback"
            + " passed");
  }

  private static void checkLogin(LkjmcProxy plugin, Player player, boolean expected) {
    LoginEvent event = new LoginEvent(player, "");
    run(plugin.login(event));
    if (event.getResult().isAllowed() != expected) throw new AssertionError("login mismatch");
  }

  private static void run(EventTask task) {
    task.execute(
        new Continuation() {
          public void resume() {}

          public void resumeWithException(Throwable failure) {
            throw new AssertionError(failure);
          }
        });
  }

  private static void set(LkjmcProxy plugin, String field, Object value) throws Exception {
    var f = LkjmcProxy.class.getDeclaredField(field);
    f.setAccessible(true);
    f.set(plugin, value);
  }

  private static <T> T stub(Class<T> type, InvocationHandler handler) {
    return type.cast(Proxy.newProxyInstance(type.getClassLoader(), new Class<?>[] {type}, handler));
  }
}
