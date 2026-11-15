package com.lkjsxc.lkjmc.paper;

import java.io.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.Objects;
import org.bukkit.*;
import org.bukkit.entity.Player;
import org.bukkit.event.*;
import org.bukkit.event.entity.EntityDamageEvent;
import org.bukkit.event.player.*;
import org.bukkit.inventory.EquipmentSlot;

/** Installs only the behavior described by the generated manifest; never edits terrain. */
final class LobbyHooks implements Listener {
  private final LobbyManifest manifest;
  private final World world;
  private final GameMenus menus;
  private final LkjmcPaper plugin;

  LobbyHooks(LkjmcPaper plugin, GameMenus menus) throws IOException {
    this.menus = menus;
    this.plugin = plugin;
    String path = plugin.getConfig().getString("lobby-manifest-file", "");
    try (Reader reader = path.isBlank()
        ? new InputStreamReader(Objects.requireNonNull(plugin.getResource("lobby-manifest.json")), StandardCharsets.UTF_8)
        : Files.newBufferedReader(Path.of(path))) {
      manifest = LobbyManifest.read(reader);
    }
    world = Objects.requireNonNull(Bukkit.getWorld(manifest.world), "Lobby manifest world is not loaded");
    world.setSpawnLocation(spawn());
    world.setDifficulty(Difficulty.PEACEFUL);
  }
  Location spawn() {
    return new Location(world, manifest.spawn.x(), manifest.spawn.y(), manifest.spawn.z(), manifest.yaw, manifest.pitch);
  }
  private boolean here(Location location) { return location != null && location.getWorld().equals(world); }
  private void clearFall(Player player) { player.setFallDistance(0); player.setFireTicks(0); }
  @EventHandler(priority = EventPriority.HIGHEST, ignoreCancelled = true)
  public void move(PlayerMoveEvent event) {
    Location to = event.getTo();
    if (here(to) && manifest.rescue(to.getX(), to.getY(), to.getZ())) {
      clearFall(event.getPlayer());
      event.setTo(spawn());
    } else if (here(to)) {
      for (var approach : manifest.approaches.entrySet()) {
        var point = approach.getValue();
        double dx = to.getX() - point.x(), dy = to.getY() - point.y(), dz = to.getZ() - point.z();
        if (dx*dx + dy*dy + dz*dz <= 9)
          event.getPlayer().sendActionBar(plugin.say(event.getPlayer().getUniqueId(), "game.dir.category." + approach.getKey()));
      }
    }
  }
  @EventHandler(priority = EventPriority.HIGHEST, ignoreCancelled = true)
  public void teleport(PlayerTeleportEvent event) { move(event); }
  @EventHandler(priority = EventPriority.HIGHEST)
  public void respawn(PlayerRespawnEvent event) {
    if (here(event.getRespawnLocation()) || here(event.getPlayer().getLocation())) {
      event.setRespawnLocation(spawn());
      clearFall(event.getPlayer());
    }
  }
  @EventHandler(priority = EventPriority.HIGHEST)
  public void arrive(PlayerJoinEvent event) {
    event.getPlayer().setFlying(false);
    event.getPlayer().setAllowFlight(false);
    event.getPlayer().teleport(spawn());
    clearFall(event.getPlayer());
  }
  @EventHandler(priority = EventPriority.HIGHEST)
  public void damage(EntityDamageEvent event) {
    if (event.getEntity() instanceof Player player && here(player.getLocation())) {
      event.setCancelled(true);
      clearFall(player);
    }
  }
  @EventHandler(priority = EventPriority.HIGHEST)
  public void directory(PlayerInteractEvent event) {
    if (event.getHand() != EquipmentSlot.HAND || event.getClickedBlock() == null || !here(event.getClickedBlock().getLocation())) return;
    var block = event.getClickedBlock();
    String district = manifest.district(block.getX(), block.getY(), block.getZ());
    if (district == null) return;
    event.setCancelled(true);
    if (event.getAction() == org.bukkit.event.block.Action.RIGHT_CLICK_BLOCK || event.getAction() == org.bukkit.event.block.Action.LEFT_CLICK_BLOCK)
      menus.servers(event.getPlayer(), district);
  }
}
