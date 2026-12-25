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
  private final java.util.function.BiConsumer<Player, String> menus;
  private final LkjmcPaper plugin;

  LobbyHooks(LkjmcPaper plugin, GameMenus menus) throws IOException {
    this(plugin, menus::servers, load(plugin), null);
  }
  private static LobbyManifest load(LkjmcPaper plugin) throws IOException {
    String path = plugin.getConfig().getString("lobby-manifest-file", "");
    try (Reader reader = path.isBlank()
        ? new InputStreamReader(Objects.requireNonNull(plugin.getResource("lobby-manifest.json")), StandardCharsets.UTF_8)
        : Files.newBufferedReader(Path.of(path))) {
      LobbyManifest manifest = LobbyManifest.read(reader);
      if (manifest.naturalGateways)
        throw new IllegalStateException("A region lobby requires a native install receipt");
      return manifest;
    }
  }
  LobbyHooks(LkjmcPaper plugin, java.util.function.BiConsumer<Player, String> menus,
      LobbyManifest manifest, World loaded) {
    this.plugin = plugin;
    this.menus = menus;
    this.manifest = manifest;
    world = loaded == null ? Objects.requireNonNull(Bukkit.getWorld(manifest.world), "Lobby manifest world is not loaded") : loaded;
    world.setSpawnLocation(spawn());
    world.setDifficulty(Difficulty.PEACEFUL);
  }
  Location spawn() {
    return new Location(world, manifest.spawn.x(), manifest.spawn.y(), manifest.spawn.z(), manifest.yaw, manifest.pitch);
  }
  private boolean here(Location location) { return location != null && location.getWorld().equals(world); }
  private void clearFall(Player player) {
    player.setFallDistance(0); player.setFireTicks(0);
    player.setFoodLevel(20); player.setSaturation(20);
  }
  /** Which lectern each player stands at, and when its prompt was last shown. */
  private final java.util.Map<java.util.UUID, String> near = new java.util.HashMap<>();
  private final java.util.Map<java.util.UUID, Long> prompted = new java.util.HashMap<>();

  private boolean bedrock(Player player) {
    try {
      return com.lkjsxc.lkjmc.common.CoreClient.string(
              plugin.session(player.getUniqueId()), "client", "java")
          .equals("bedrock");
    } catch (Exception e) {
      return false;
    }
  }
  @EventHandler(priority = EventPriority.HIGHEST, ignoreCancelled = true)
  public void move(PlayerMoveEvent event) {
    Location to = event.getTo();
    if (!here(to)) return;
    Player player = event.getPlayer();
    java.util.UUID id = player.getUniqueId();
    if (manifest.rescue(to.getX(), to.getY(), to.getZ())) {
      clearFall(player);
      event.setTo(spawn());
      near.remove(id);
      // Being moved without a word feels like a glitch: say what happened.
      player.sendActionBar(
          Chat.bar(
              com.lkjsxc.lkjmc.common.Tone.INFO,
              GameText.rescued(plugin == null ? "en" : plugin.language(id), manifest.fell(to.getY()))));
      return;
    }
    // A natural lobby's gateways open nothing and show nothing: menus that open by themselves at
    // particular spots are not wanted. The star and /worlds stay.
    if (manifest.naturalGateways) return;
    String district = manifest.near(to.getX(), to.getY(), to.getZ());
    if (district == null) {
      near.remove(id);
      return;
    }
    // Once on walking up, then at most every ten seconds: the line above the hotbar is shared
    // with the proxy's waiting line, which must not be overwritten on every step.
    long now = System.nanoTime();
    if (!district.equals(near.put(id, district))
        || now - prompted.getOrDefault(id, 0L) > 10_000_000_000L) {
      prompted.put(id, now);
      player.sendActionBar(
          Chat.bar(
              com.lkjsxc.lkjmc.common.Tone.INFO,
              GameText.lectern(plugin == null ? "en" : plugin.language(id), district, bedrock(player))));
    }
  }
  @EventHandler
  public void quit(PlayerQuitEvent event) {
    near.remove(event.getPlayer().getUniqueId());
    prompted.remove(event.getPlayer().getUniqueId());
  }
  /**
   * Says where the player is and how to pick a world: a few short lines and a title the very
   * first time, one line on every return. A player whose game is in another language than the
   * account is told, in the game's language, how to switch (at most three times).
   */
  void greet(Player player) {
    java.util.UUID id = player.getUniqueId();
    String language = plugin.language(id);
    boolean first = !player.hasPlayedBefore();
    for (String line : GameText.greeting(language, first)) {
      var shown = Chat.line(com.lkjsxc.lkjmc.common.Tone.INFO, line);
      player.sendMessage(
          line.contains("/guide")
              ? shown.clickEvent(net.kyori.adventure.text.event.ClickEvent.runCommand("/guide"))
              : shown);
    }
    if (first)
      player.showTitle(
          net.kyori.adventure.title.Title.title(
              net.kyori.adventure.text.Component.text(
                  com.lkjsxc.lkjmc.common.Messages.text(language, "game.lobby.welcome_title"),
                  Chat.ACCENT),
              Chat.muted(
                  com.lkjsxc.lkjmc.common.Messages.text(language, "game.lobby.welcome_subtitle")),
              net.kyori.adventure.title.Title.Times.times(
                  java.time.Duration.ofMillis(400),
                  java.time.Duration.ofSeconds(4),
                  java.time.Duration.ofMillis(800))));
    // The client reports its language a moment after joining.
    Bukkit.getScheduler()
        .runTaskLater(
            plugin,
            () -> {
              if (!player.isOnline()) return;
              String hint =
                  GameText.languageHint(plugin.language(id), player.locale().getLanguage());
              if (hint == null) return;
              NamespacedKey key = new NamespacedKey(plugin, "language_hints");
              var data = player.getPersistentDataContainer();
              int shown =
                  data.getOrDefault(key, org.bukkit.persistence.PersistentDataType.INTEGER, 0);
              if (shown >= 3) return;
              data.set(key, org.bukkit.persistence.PersistentDataType.INTEGER, shown + 1);
              player.sendMessage(Chat.line(com.lkjsxc.lkjmc.common.Tone.INFO, hint));
            },
            60L);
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
    returnToArrival(event.getPlayer());
  }
  void returnToArrival(Player player) {
    if (manifest.naturalGateways) player.setGameMode(GameMode.ADVENTURE);
    player.setFlying(false);
    player.setAllowFlight(false);
    player.teleport(spawn());
    clearFall(player);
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
    if (manifest.naturalGateways) return;
    if (event.getHand() != EquipmentSlot.HAND || event.getClickedBlock() == null || !here(event.getClickedBlock().getLocation())) return;
    var block = event.getClickedBlock();
    String district = manifest.district(block.getX(), block.getY(), block.getZ());
    if (district == null) return;
    event.setCancelled(true);
    if (event.getAction() == org.bukkit.event.block.Action.RIGHT_CLICK_BLOCK || event.getAction() == org.bukkit.event.block.Action.LEFT_CLICK_BLOCK)
      menus.accept(event.getPlayer(), district);
  }
}
