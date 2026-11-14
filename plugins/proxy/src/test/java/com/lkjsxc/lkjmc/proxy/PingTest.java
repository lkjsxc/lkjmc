package com.lkjsxc.lkjmc.proxy;

import com.google.gson.JsonObject;
import com.lkjsxc.lkjmc.common.CoreClient;
import com.lkjsxc.lkjmc.common.Messages;
import com.velocitypowered.api.event.proxy.ProxyPingEvent;
import com.velocitypowered.api.proxy.InboundConnection;
import com.velocitypowered.api.proxy.server.ServerPing;
import java.nio.file.Path;
import java.util.*;
import java.util.concurrent.ExecutorService;
import net.kyori.adventure.text.Component;

/** Status requests have no authenticated account; only public world names may be advertised. */
public final class PingTest {
  public static void main(String[] args) throws Exception {
    LkjmcProxy plugin = new LkjmcProxy(null, null, Path.of("."));
    try {
      UUID id = UUID.randomUUID();
      String name = "Hidden world";
      JsonObject world = CoreClient.object("id", id, "name", name);
      // The projection contains restricted worlds too.
      @SuppressWarnings("unchecked")
      Map<UUID, JsonObject> servers = (Map<UUID, JsonObject>) field("servers").get(plugin);
      servers.put(id, world);
      String generic = Messages.text("en", "server.motd");
      for (String target : List.of(id.toString(), name.toUpperCase(Locale.ROOT))) {
        field("hosts").set(plugin, Map.of("world.example.test", target));
        for (String visibility : List.of("private", "community", "unknown", "public")) {
          world.addProperty("visibility", visibility);
          check(
              plugin,
              "WORLD.example.test.:25565",
              "public".equals(visibility) ? "lkjmc - " + name : generic);
        }
        world.remove("visibility");
        check(plugin, "world.example.test", generic);
        world.add("visibility", com.google.gson.JsonNull.INSTANCE);
        check(plugin, "world.example.test", generic);
      }
      field("hosts").set(plugin, Map.of("missing.example.test", UUID.randomUUID().toString()));
      check(plugin, "missing.example.test", generic);
      check(plugin, "other.example.test", generic);
      check(plugin, null, generic);
    } finally {
      ((ExecutorService) field("io").get(plugin)).close();
      ((ExecutorService) field("timers").get(plugin)).close();
    }
    System.out.println(
        "Unauthenticated forced-host ping visibility and response preservation passed");
  }

  private static void check(LkjmcProxy plugin, String host, String expected) {
    InboundConnection connection =
        (InboundConnection)
            java.lang.reflect.Proxy.newProxyInstance(
                InboundConnection.class.getClassLoader(),
                new Class<?>[] {InboundConnection.class},
                (object, method, args) -> {
                  if (method.getName().equals("getRawVirtualHost"))
                    return Optional.ofNullable(host);
                  throw new AssertionError("Unexpected connection call: " + method.getName());
                });
    ServerPing original =
        ServerPing.builder()
            .version(new ServerPing.Version(769, "1.21.4"))
            .onlinePlayers(7)
            .maximumPlayers(42)
            .samplePlayers(new ServerPing.SamplePlayer("Player", UUID.randomUUID()))
            .description(Component.text("Original MOTD"))
            .build();
    ProxyPingEvent event = new ProxyPingEvent(connection, original);
    plugin.ping(event);
    if (!event.getPing().equals(original.asBuilder().description(Component.text(expected)).build()))
      throw new AssertionError("Wrong public ping response for " + host + ": " + event.getPing());
  }

  private static java.lang.reflect.Field field(String name) throws Exception {
    var field = LkjmcProxy.class.getDeclaredField(name);
    field.setAccessible(true);
    return field;
  }
}
