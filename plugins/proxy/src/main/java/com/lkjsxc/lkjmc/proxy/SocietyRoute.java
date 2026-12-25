package com.lkjsxc.lkjmc.proxy;

import com.google.gson.JsonObject;
import com.lkjsxc.lkjmc.common.Hosts;
import com.velocitypowered.api.proxy.Player;
import com.velocitypowered.api.proxy.ProxyServer;
import com.velocitypowered.api.proxy.server.RegisteredServer;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.HashSet;
import java.util.function.Supplier;
import java.util.Set;
import java.util.UUID;
import java.util.concurrent.ExecutionException;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.TimeoutException;
import net.kyori.adventure.text.Component;

/**
 * One isolated Java backend. Velocity authenticates the player and Paper rechecks its whitelist.
 */
record SocietyRoute(String host, RegisteredServer server, Supplier<Set<UUID>> whitelist) {
  // Before the backend answers there is no saved language, so both are shown.
  static final Component STOPPED =
      Component.text(
          "サークルのサーバーは、いま止まっています。Discord の /server start で起動できます。\n"
              + "The Society server is stopped. Start it with /server start in Discord.");
  static final Component DENIED =
      Component.text(
          "このJavaアカウントでは、いまサークルのサーバーに入れません。参加登録を確認してください。\n"
              + "This Java account cannot join the Society server right now. Check your registration.");

  static SocietyRoute configured(ProxyServer proxy, JsonObject config) {
    String host = config.get("host").getAsString();
    String name = config.get("server").getAsString();
    if (!host.matches("[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\\.lkjsxc\\.com")
        || !name.matches("society-[a-z0-9-]{1,32}")
        || !proxy.getConfiguration().isOnlineMode())
      throw new IllegalArgumentException("Invalid Society server configuration");
    if (!config.get("membership").getAsString().equals("crew"))
      throw new IllegalArgumentException("Society membership authority required");
    return new SocietyRoute(
        host,
        proxy.getServer(name).orElseThrow(),
        () -> current(Path.of("/run/society-members"), System.currentTimeMillis() / 1000));
  }

  // Atomic local snapshot from the host. Losing contact cannot extend a grant.
  static Set<UUID> current(Path file, long now) {
    try {
      var lines = Files.readAllLines(file);
      long until = Long.parseLong(lines.removeFirst());
      if (until <= now || until > now + 120) return Set.of();
      Set<UUID> ids = new HashSet<>();
      for (String value : lines) {
        UUID id = UUID.fromString(value);
        if (!id.toString().equals(value) || id.version() != 4 || !ids.add(id)) return Set.of();
      }
      return Set.copyOf(ids);
    } catch (IOException | RuntimeException denied) {
      return Set.of();
    }
  }

  void enforce(Iterable<Player> players) {
    var allowed = whitelist.get();
    for (var player : players)
      if (selected(player) && (!player.isOnlineMode() || !allowed.contains(player.getUniqueId())))
        player.disconnect(DENIED);
  }

  boolean selected(Player player) {
    return player.getRawVirtualHost().map(Hosts::normalize).filter(host::equals).isPresent();
  }

  boolean permits(Player player) {
    return player.isOnlineMode() && whitelist.get().contains(player.getUniqueId());
  }

  // Only from Velocity's asynchronous pre-connect task. Do not wake a stopped server.
  boolean running() {
    try {
      return server.ping().get(3, TimeUnit.SECONDS) != null;
    } catch (InterruptedException e) {
      Thread.currentThread().interrupt();
    } catch (ExecutionException | TimeoutException | RuntimeException e) {
      // Missing, stopped or unresponsive. No fallback to the public lobby.
    }
    return false;
  }
}
