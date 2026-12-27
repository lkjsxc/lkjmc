package com.lkjsxc.lkjmc.paper;

import com.google.gson.*;
import com.lkjsxc.lkjmc.common.*;
import io.papermc.paper.event.player.AsyncPlayerSpawnLocationEvent;
import java.nio.file.*;
import java.util.*;
import java.util.concurrent.*;
import java.util.concurrent.atomic.AtomicInteger;
import org.bukkit.*;
import org.bukkit.block.Block;
import org.bukkit.entity.Player;
import org.bukkit.event.*;
import org.bukkit.event.block.*;
import org.bukkit.event.entity.*;
import org.bukkit.event.inventory.*;
import org.bukkit.event.player.*;
import org.bukkit.generator.ChunkGenerator;

/**
 * Initial starts and deaths use private holding cells. Expedition returns restore the captured
 * origin, with a validated bed or established SMP spawn as fallback.
 */
public final class SpawnPolicy implements Listener {
  private final PaperContext ctx;
  private final PlayerRecords records;
  private final World living, holding;
  private final ExpeditionReturns expeditionReturns;
  private final Set<UUID> searching = ConcurrentHashMap.newKeySet();
  private final Set<UUID> approvedTeleports = ConcurrentHashMap.newKeySet();
  private final AtomicInteger slots = new AtomicInteger();
  private static final Set<Material> HAZARDS =
      Set.of(
          Material.LAVA,
          Material.WATER,
          Material.POWDER_SNOW,
          Material.MAGMA_BLOCK,
          Material.CACTUS,
          Material.CAMPFIRE,
          Material.SOUL_CAMPFIRE,
          Material.FIRE,
          Material.SOUL_FIRE,
          Material.SWEET_BERRY_BUSH);

  public SpawnPolicy(PaperContext ctx, World living, World holding) throws Exception {
    this.ctx = ctx;
    this.living = living;
    this.holding = holding;
    expeditionReturns = new ExpeditionReturns(ctx, this, living);
    Path directory = ctx.plugin().getDataFolder().toPath().resolve("player-locations");
    Journal states = new Journal(directory);
    records =
        new PlayerRecords(
            new PlayerRecords.Store() {
              @Override
              public Optional<JsonObject> read(UUID id) throws java.io.IOException {
                return states.read(id);
              }

              @Override
              public void write(UUID id, JsonObject value) throws java.io.IOException {
                states.write(id, value);
              }
            });
    try (var files = Files.list(directory)) {
      for (Path file : files.filter(p -> p.getFileName().toString().endsWith(".json")).toList()) {
        UUID id = UUID.fromString(file.getFileName().toString().replace(".json", ""));
        JsonObject value = records.reload(id).orElseThrow();
        slots.accumulateAndGet(value.get("cell").getAsInt() + 1, Math::max);
      }
    }
    holding.setAutoSave(true);
    holding.setGameRule(GameRule.DO_MOB_SPAWNING, false);
    holding.setGameRule(GameRule.DO_DAYLIGHT_CYCLE, false);
    holding.setGameRule(GameRule.DO_WEATHER_CYCLE, false);
    holding.setTime(6000);
    holding.setDifficulty(Difficulty.PEACEFUL);
  }

  JsonObject state(UUID id) throws Exception {
    JsonObject existing = records.get(id);
    return existing != null ? existing : firstState(id);
  }

  private synchronized JsonObject firstState(UUID id) throws Exception {
    JsonObject existing = records.get(id);
    if (existing != null) return existing;
    var value =
        CoreClient.object(
            "cell", slots.getAndIncrement(), "phase", "needs_random", "reason", "first_join");
    records.save(id, value);
    return value;
  }

  void save(UUID id, JsonObject value) throws Exception {
    records.save(id, value);
  }

  public void reloadIdentity(UUID id) throws Exception {
    if (Bukkit.getPlayer(id) != null)
      throw new IllegalStateException("Cannot replace an online spawn state");
    records
        .reload(id)
        .ifPresent(
            saved -> slots.accumulateAndGet(saved.get("cell").getAsInt() + 1, Math::max));
  }

  /**
   * Writes where everyone stands and what still waits for the disk; the plugin is stopping. Paper
   * disables plugins before it disconnects the players, so no quit event follows for them.
   */
  void close() throws Exception {
    try {
      for (Player player : Bukkit.getOnlinePlayers())
        if (!player.isDead()) rememberSoon(player.getUniqueId(), player.getLocation());
    } finally {
      records.close();
    }
  }

  public static JsonObject location(Location loc) {
    return CoreClient.object(
        "world",
        loc.getWorld().getName(),
        "x",
        loc.getX(),
        "y",
        loc.getY(),
        "z",
        loc.getZ(),
        "yaw",
        loc.getYaw(),
        "pitch",
        loc.getPitch());
  }

  public Location decode(JsonObject point) {
    World world = Bukkit.getWorld(point.get("world").getAsString());
    if (world == null) return null;
    return new Location(
        world,
        point.get("x").getAsDouble(),
        point.get("y").getAsDouble(),
        point.get("z").getAsDouble(),
        point.get("yaw").getAsFloat(),
        point.get("pitch").getAsFloat());
  }

  public Location cell(UUID id) throws Exception {
    int index = state(id).get("cell").getAsInt();
    if (index >= 1_000_000) throw new IllegalStateException("Holding capacity exhausted");
    int x = (index % 1000) * 1024 + 512, z = (index / 1000) * 1024 + 512;
    return ctx.main(
        () -> {
          for (int dx = -2; dx <= 2; dx++)
            for (int dz = -2; dz <= 2; dz++) {
              holding.getBlockAt(x + dx, 100, z + dz).setType(Material.BEDROCK, false);
              for (int dy = 101; dy <= 104; dy++)
                holding
                    .getBlockAt(x + dx, dy, z + dz)
                    .setType(
                        Math.abs(dx) == 2 || Math.abs(dz) == 2 ? Material.GLASS : Material.AIR,
                        false);
            }
          return new Location(holding, x + .5, 101, z + .5);
        });
  }

  @EventHandler(priority = EventPriority.HIGHEST)
  public void firstAppearance(AsyncPlayerSpawnLocationEvent event) {
    UUID id = event.getConnection().getProfile().getId();
    try {
      JsonObject state = state(id);
      if (expeditionReturns.pending(id)) {
        event.setSpawnLocation(cell(id));
        return;
      }
      if (!ctx.mustIsolate(id)
          && state.get("phase").getAsString().equals("known")
          && state.has("location")) {
        Location destination = ctx.main(() -> decode(state.getAsJsonObject("location")));
        if (destination != null
            && !destination.getWorld().equals(holding)
            && ctx.main(
                () ->
                    allowedWorld(destination.getWorld())
                        && AdventureTransactions.permits(ctx, id, destination.getWorld())
                        && !ctx.quarantined(destination))) {
          event.setSpawnLocation(destination);
          return;
        }
        if (state.has("location")
            && state
                .getAsJsonObject("location")
                .get("world")
                .getAsString()
                .startsWith("adventure_")) {
          state.addProperty("phase", "needs_return");
          state.addProperty("reason", "adventure_closed");
          expeditionReturns.invalidate(
              state, state.getAsJsonObject("location").get("world").getAsString());
          state.remove("location");
          save(id, state);
        }
      }
      // Resolving the first point may involve generation. Appearance happens only after this event.
      event.setSpawnLocation(cell(id));
    } catch (Exception e) {
      ctx.plugin().getLogger().severe("Unable to isolate joining player: " + e.getMessage());
      event
          .getConnection()
          .disconnect(
              ctx.text(
                  event.getConnection().getProfile().getId(),
                  "text.your_starting_area_could_not_be_prepared_wait_a_moment_8810fdb4d4"));
    }
  }

  boolean allowedWorld(World world) {
    if (world.getName().startsWith("adventure_")) {
      String id = world.getName().substring("adventure_".length());
      boolean active = false;
      for (JsonElement entry : ctx.projection().getAsJsonArray("adventures")) {
        JsonObject a = entry.getAsJsonObject();
        if (a.get("id").getAsString().equals(id)
            && a.get("state").getAsString().equals("active")
            && java.time.Instant.parse(a.get("expires_at").getAsString())
                .isAfter(java.time.Instant.now())) active = true;
      }
      if (!active) return false;
    }
    for (JsonElement element : ctx.projection().getAsJsonArray("worlds")) {
      JsonObject item = element.getAsJsonObject();
      if (item.get("name").getAsString().equals(world.getName()))
        return item.get("enabled").getAsBoolean()
            && !item.get("kind").getAsString().equals("holding");
    }
    return false;
  }

  @EventHandler(priority = EventPriority.MONITOR, ignoreCancelled = true)
  public void spawnSet(com.destroystokyo.paper.event.player.PlayerSetSpawnEvent event) {
    try {
      JsonObject state = state(event.getPlayer().getUniqueId());
      Location at = event.getLocation();
      if (at == null) state.remove("respawn_binding");
      else {
        JsonObject claim = ctx.spawnClaim(at);
        state.add(
            "respawn_binding",
            CoreClient.object(
                "location",
                location(at),
                "invalidated",
                false,
                "claim_id",
                claim == null ? null : claim.get("id"),
                "claim_job",
                claim == null ? null : claim.get("job_id")));
      }
      save(event.getPlayer().getUniqueId(), state);
    } catch (Exception e) {
      failClosed(event.getPlayer(), e);
    }
  }

  public void invalidateRespawns(WorldLocks.Box box) throws Exception {
    for (UUID id : records.ids()) {
      JsonObject state = state(id);
      JsonObject binding = state.getAsJsonObject("respawn_binding");
      if (binding == null || binding.get("invalidated").getAsBoolean()) continue;
      Location at = decode(binding.getAsJsonObject("location"));
      if (box.contains(at)) {
        binding.addProperty("invalidated", true);
        save(id, state);
      }
    }
  }

  boolean validRespawn(Player player, Location destination) {
    if (!ctx.mayRespawn(player.getUniqueId(), destination)) return false;
    try {
      JsonObject binding = state(player.getUniqueId()).getAsJsonObject("respawn_binding");
      if (binding == null) return true;
      if (binding.get("invalidated").getAsBoolean()) return false;
      Location original = decode(binding.getAsJsonObject("location"));
      if (!ctx.mayRespawn(player.getUniqueId(), original)) return false;
      if (binding.has("claim_id") && !binding.get("claim_id").isJsonNull()) {
        JsonObject claim = ctx.spawnClaim(original);
        if (claim == null
            || !claim.get("id").equals(binding.get("claim_id"))
            || !claim.get("job_id").equals(binding.get("claim_job"))) return false;
      }
      return true;
    } catch (Exception e) {
      return false;
    }
  }

  @EventHandler(priority = EventPriority.HIGHEST, ignoreCancelled = true)
  public void portal(PlayerPortalEvent event) {
    if (event.getFrom().getWorld().equals(holding)
        || ctx.inCombat(event.getPlayer().getUniqueId())) {
      event.setCancelled(true);
      return;
    }
    if (event.getCause() == PlayerTeleportEvent.TeleportCause.END_PORTAL) {
      if (event.getFrom().getWorld().getEnvironment() == World.Environment.THE_END) {
        teleported(event);
        return;
      }
      World end = Bukkit.getWorld("living_the_end");
      if (end == null) {
        event.setCancelled(true);
        return;
      }
      event.setTo(new Location(end, 100.5, 50, 0.5));
      return;
    }
    if (event.getCause() == PlayerTeleportEvent.TeleportCause.NETHER_PORTAL) {
      boolean returning = event.getFrom().getWorld().getEnvironment() == World.Environment.NETHER;
      World target = returning ? living : Bukkit.getWorld("living_nether");
      if (target == null) {
        event.setCancelled(true);
        return;
      }
      Location from = event.getFrom();
      double scale = returning ? 8 : 0.125;
      event.setTo(
          new Location(
              target,
              Math.clamp(from.getX() * scale, -29_999_872, 29_999_872),
              Math.clamp(from.getY(), target.getMinHeight() + 8, target.getMaxHeight() - 8),
              Math.clamp(from.getZ() * scale, -29_999_872, 29_999_872),
              from.getYaw(),
              from.getPitch()));
    }
  }

  @EventHandler(priority = EventPriority.MONITOR)
  public void joined(PlayerJoinEvent event) {
    Player player = event.getPlayer();
    if (player.getWorld().equals(holding)) {
      isolate(player);
      if (!ctx.mustIsolate(player.getUniqueId())) {
        try {
          // The reason outlives the return; only a return that is still due may move the player.
          if (expeditionReturns.pending(player.getUniqueId()))
            Bukkit.getScheduler()
                .runTask(
                    ctx.plugin(),
                    () -> {
                      try {
                        returnFromEnd(player, "adventure_closed");
                      } catch (Exception e) {
                        failClosed(player, e);
                      }
                    });
          else search(player.getUniqueId());
        } catch (Exception e) {
          failClosed(player, e);
        }
      }
    } else {
      player.setInvulnerable(false);
      if (records.get(player.getUniqueId()).has("pending_used")) search(player.getUniqueId());
    }
  }

  private void isolate(Player player) {
    player.setInvulnerable(true);
    for (Player other : Bukkit.getOnlinePlayers())
      if (!other.equals(player)) {
        player.hidePlayer(ctx.plugin(), other);
        other.hidePlayer(ctx.plugin(), player);
      }
    player.sendMessage(ctx.say(
            player.getUniqueId(),
            "text.preparing_a_safe_starting_area_you_are_alone_in_this_waiting_area"));
  }

  @EventHandler(priority = EventPriority.MONITOR)
  public void death(PlayerDeathEvent event) {
    UUID id = event.getEntity().getUniqueId();
    try {
      JsonObject state = state(id);
      state.addProperty("phase", "needs_random");
      state.addProperty("reason", "death");
      state.remove("location");
      save(id, state);
    } catch (Exception e) {
      failClosed(event.getEntity(), e);
    }
  }

  @EventHandler(priority = EventPriority.HIGHEST)
  public void respawn(PlayerRespawnEvent event) {
    Player player = event.getPlayer();
    try {
      if ((event.isBedSpawn() || event.isAnchorSpawn())
          && !event.isMissingRespawnBlock()
          && allowedWorld(event.getRespawnLocation().getWorld())
          && validRespawn(player, event.getRespawnLocation())) {
        remember(player.getUniqueId(), event.getRespawnLocation());
        return;
      }
      JsonObject state = state(player.getUniqueId());
      state.addProperty("phase", "needs_random");
      state.addProperty(
          "reason",
          event.getRespawnReason() == PlayerRespawnEvent.RespawnReason.END_PORTAL
              ? "end_portal"
              : "death");
      state.remove("location");
      save(player.getUniqueId(), state);
      event.setRespawnLocation(cell(player.getUniqueId()));
      Bukkit.getScheduler()
          .runTask(
              ctx.plugin(),
              () -> {
                isolate(player);
                search(player.getUniqueId());
              });
    } catch (Exception e) {
      // This player already owns a cell from its login. Never share an emergency spawn.
      int index = records.get(player.getUniqueId()).get("cell").getAsInt();
      event.setRespawnLocation(
          new Location(holding, (index % 1000) * 1024 + 512.5, 101, (index / 1000) * 1024 + 512.5));
      failClosed(player, e);
    }
  }

  @EventHandler(priority = EventPriority.MONITOR)
  public void quit(PlayerQuitEvent event) {
    Player player = event.getPlayer();
    try {
      try {
        if (!player.isDead()) remember(player.getUniqueId(), player.getLocation());
      } finally {
        // Identity changes replace the file of an absent player: no write may still be waiting.
        records.settle(player.getUniqueId());
      }
    } catch (Exception e) {
      ctx.plugin().getLogger().severe("Unable to save last position: " + e.getMessage());
    }
  }

  public void remember(UUID id, Location location) throws Exception {
    if (!location.getWorld().equals(holding)) save(id, standingAt(id, location));
  }

  /** The periodic position. The game does not wait for the disk here, as it does for a transition. */
  void rememberSoon(UUID id, Location location) throws Exception {
    if (!location.getWorld().equals(holding)) records.saveSoon(id, standingAt(id, location));
  }

  /** Throws when a position could not be written, even if nobody is online any more. */
  void checkWrites() throws Exception {
    records.check();
  }

  private JsonObject standingAt(UUID id, Location location) throws Exception {
    JsonObject state = state(id);
    state.addProperty("phase", "known");
    state.add("location", location(location));
    return state;
  }

  public void invalidateWorld(String name) throws Exception {
    for (UUID id : records.ids()) {
      JsonObject value = state(id);
      if (value.has("location")
          && value.getAsJsonObject("location").get("world").getAsString().equals(name)) {
        value.addProperty("phase", "needs_return");
        value.addProperty("reason", "adventure_closed");
        expeditionReturns.invalidate(value, name);
        value.remove("location");
        save(id, value);
      }
    }
  }

  public void returnFromEnd(Player player, String reason) throws Exception {
    if (reason.equals("adventure_closed")
        || expeditionReturns.pending(player.getUniqueId())
        || player.getWorld().getName().startsWith("adventure_")) {
      expeditionReturns.returnToSmp(player);
      return;
    }
    Location bed = player.getRespawnLocation();
    if (bed != null
        && allowedWorld(bed.getWorld())
        && validRespawn(player, bed)
        && bed.getBlock().isPassable()
        && bed.clone().add(0, 1, 0).getBlock().isPassable()) teleport(player, bed);
    else fallback(player, reason);
    WorldDurability.flush(List.of(), List.of(player));
  }

  JsonObject captureExpeditionOrigin(Player player, UUID expedition, UUID job) throws Exception {
    return expeditionReturns.capture(player, expedition, job);
  }

  boolean expeditionEntryApplied(Player player, UUID job, UUID expedition) throws Exception {
    return expeditionReturns.entryApplied(player, job, expedition);
  }

  boolean expeditionEntryRecorded(UUID player, UUID job) throws Exception {
    return expeditionReturns.entryRecorded(player, job);
  }

  void recordExpeditionEntry(Player player, UUID job) throws Exception {
    expeditionReturns.recordEntry(player, job);
  }

  void returnFromExpedition(Player player) throws Exception {
    expeditionReturns.returnToSmp(player);
  }

  /** Whether a player's 1.8 blocks of height fit here; blocks they stand on do not obstruct. */
  static boolean fits(Location at) {
    for (int dy = 0; dy <= 2; dy++) {
      Block block = at.clone().add(0, dy, 0).getBlock();
      if (block.isPassable()) continue;
      for (var box : block.getCollisionShape().getBoundingBoxes())
        if (block.getY() + box.getMaxY() > at.getY() + 0.001
            && block.getY() + box.getMinY() < at.getY() + 1.8) return false;
    }
    return true;
  }

  boolean safeStanding(Location at) {
    var feet = at.getBlock();
    var head = at.clone().add(0, 1, 0).getBlock();
    var floor = at.clone().add(0, -1, 0).getBlock();
    // On a slab, path, farmland or carpet, the block at the feet is the floor.
    boolean raised = !feet.isPassable();
    return at.getWorld().getWorldBorder().isInside(at)
        && (raised || floor.getType().isSolid() && !HAZARDS.contains(floor.getType()))
        && fits(at)
        && !feet.isLiquid()
        && !head.isLiquid()
        && !HAZARDS.contains(feet.getType())
        && !HAZARDS.contains(head.getType());
  }

  public void search(UUID nativeId) {
    if (!searching.add(nativeId)) return;
    ctx.async(
        () -> {
          try {
            JsonObject session = ctx.session(nativeId);
            UUID account = CoreClient.uuid(session, "account_id");
            JsonObject state = state(nativeId);
            if (expeditionReturns.pending(nativeId)) {
              ctx.main(
                  () -> {
                    Player player = Bukkit.getPlayer(nativeId);
                    if (player != null) expeditionReturns.returnToSmp(player);
                    return null;
                  });
              return;
            }
            if (state.has("pending_used")) {
              ctx.core()
                  .post(
                      "/internal/v1/spawn/resolve",
                      CoreClient.object(
                          "id",
                          state.get("pending_used").getAsString(),
                          "account_id",
                          account,
                          "state",
                          "used"));
              // The player may have moved on, or into an expedition, during that call.
              state = records.update(nativeId, newest -> newest.remove("pending_used"));
            }
            if (CoreClient.string(state, "phase", "").equals("known") && state.has("location")) {
              JsonObject known = state.getAsJsonObject("location");
              boolean resumed =
                  ctx.main(
                      () -> {
                        Location saved = decode(known);
                        if (saved == null
                            || !allowedWorld(saved.getWorld())
                            || !AdventureTransactions.permits(ctx, nativeId, saved.getWorld()))
                          return false;
                        if (ctx.quarantined(saved))
                          throw new IllegalStateException(
                              com.lkjsxc.lkjmc.common.SystemMessage.of("text.waiting_for_building_and_land_saves_to_finish").toString());
                        Player player = Bukkit.getPlayer(nativeId);
                        if (player != null && player.getWorld().equals(holding))
                          teleport(player, saved);
                        return true;
                      });
              if (resumed) return;
            }
            Location destination = null;
            JsonObject reservation = null;
            for (int attempt = 0; attempt < 16; attempt++) {
              reservation =
                  ctx.core()
                      .post(
                          "/internal/v1/spawn/reserve",
                          CoreClient.object(
                              "account_id",
                              account,
                              "reason",
                              CoreClient.string(state, "reason", "recovery")));
              int x = reservation.get("x").getAsInt(), z = reservation.get("z").getAsInt();
              living
                  .getChunkAtAsync(Math.floorDiv(x, 16), Math.floorDiv(z, 16), true)
                  .get(60, TimeUnit.SECONDS);
              destination = ctx.main(() -> safeSurface(x, z));
              if (destination != null) break;
              ctx.core()
                  .post(
                      "/internal/v1/spawn/resolve",
                      CoreClient.object(
                          "id",
                          reservation.get("id").getAsString(),
                          "account_id",
                          account,
                          "state",
                          "rejected"));
            }
            if (destination == null)
              throw new IllegalStateException(com.lkjsxc.lkjmc.common.SystemMessage.of("text.still_searching_for_safe_ground").toString());
            String spawnId = reservation.get("id").getAsString();
            ctx.core()
                .post(
                    "/internal/v1/spawn/resolve",
                    CoreClient.object(
                        "id",
                        spawnId,
                        "account_id",
                        account,
                        "state",
                        "ready",
                        "y",
                        destination.getBlockY()));
            try {
              arrive(nativeId, state, location(destination), spawnId);
            } catch (IllegalStateException e) {
              ctx.core()
                  .post(
                      "/internal/v1/spawn/resolve",
                      CoreClient.object(
                          "id", spawnId, "account_id", account, "state", "rejected"));
              throw e;
            }
            ctx.core()
                .post(
                    "/internal/v1/spawn/resolve",
                    CoreClient.object("id", spawnId, "account_id", account, "state", "used"));
            records.update(nativeId, newest -> newest.remove("pending_used"));
            Location target = destination;
            ctx.main(
                () -> {
                  Player player = Bukkit.getPlayer(nativeId);
                  if (player != null && player.getWorld().equals(holding)) {
                    teleport(player, target);
                    player.sendMessage(ctx.say(
                            player.getUniqueId(),
                            "text.you_have_arrived_at_your_first_starting_point"));
                  }
                  return null;
                });
          } catch (Exception e) {
            ctx.plugin().getLogger().warning("Spawn remains isolated: " + e.getMessage());
            Bukkit.getScheduler()
                .runTaskLater(
                    ctx.plugin(),
                    () -> {
                      Player player = Bukkit.getPlayer(nativeId);
                      if (player != null && player.getWorld().equals(holding)) search(nativeId);
                    },
                    100);
          } finally {
            searching.remove(nativeId);
          }
        });
  }

  /** Records the place a search found, unless the player got another one since the search read it. */
  void arrive(UUID id, JsonObject read, JsonObject location, String spawnId) throws Exception {
    records.update(
        id,
        newest -> {
          for (String key : List.of("phase", "location"))
            if (!Objects.equals(read.get(key), newest.get(key)))
              throw new IllegalStateException("The player moved on during the search");
          newest.add("location", location);
          newest.addProperty("phase", "known");
          newest.addProperty("pending_used", spawnId);
        });
  }

  Location safeSurface(int x, int z) {
    int y = living.getHighestBlockYAt(x, z, HeightMap.MOTION_BLOCKING_NO_LEAVES) + 1;
    if (y <= living.getMinHeight() + 1 || y + 2 >= living.getMaxHeight()) return null;
    for (int dx = -1; dx <= 1; dx++)
      for (int dz = -1; dz <= 1; dz++) {
        Block ground = living.getBlockAt(x + dx, y - 1, z + dz);
        Block feet = living.getBlockAt(x + dx, y, z + dz),
            head = living.getBlockAt(x + dx, y + 1, z + dz);
        if (!ground.getType().isSolid()
            || HAZARDS.contains(ground.getType())
            || !feet.isPassable()
            || !head.isPassable()
            || feet.isLiquid()
            || head.isLiquid()
            || HAZARDS.contains(feet.getType())
            || HAZARDS.contains(head.getType())) return null;
      }
    Location target = new Location(living, x + .5, y, z + .5);
    return living.getWorldBorder().isInside(target) ? target : null;
  }

  public void teleport(Player player, Location destination) throws Exception {
    if (!allowedWorld(destination.getWorld())
        || !AdventureTransactions.permits(ctx, player.getUniqueId(), destination.getWorld()))
      throw new IllegalArgumentException(com.lkjsxc.lkjmc.common.SystemMessage.of("text.you_cannot_travel_to_this_world").toString());
    approvedTeleports.add(player.getUniqueId());
    try {
      if (!player.teleport(destination, PlayerTeleportEvent.TeleportCause.PLUGIN))
        throw new IllegalStateException(com.lkjsxc.lkjmc.common.SystemMessage.of("text.travel_was_cancelled").toString());
      player.setInvulnerable(false);
      remember(player.getUniqueId(), destination);
      player.saveData();
      for (Player other : Bukkit.getOnlinePlayers())
        if (!other.getWorld().equals(holding)) {
          player.showPlayer(ctx.plugin(), other);
          other.showPlayer(ctx.plugin(), player);
        }
    } finally {
      approvedTeleports.remove(player.getUniqueId());
    }
  }

  public void fallback(Player player, String reason) throws Exception {
    JsonObject state = state(player.getUniqueId());
    state.addProperty("phase", "needs_random");
    state.addProperty("reason", reason);
    state.remove("location");
    save(player.getUniqueId(), state);
    approvedTeleports.add(player.getUniqueId());
    try {
      player.teleport(cell(player.getUniqueId()), PlayerTeleportEvent.TeleportCause.PLUGIN);
    } finally {
      approvedTeleports.remove(player.getUniqueId());
    }
    isolate(player);
    search(player.getUniqueId());
  }

  @EventHandler(priority = EventPriority.HIGHEST, ignoreCancelled = true)
  public void moved(PlayerMoveEvent event) {
    if (event.getPlayer().getWorld().equals(holding)
        && event.hasChangedPosition()
        && !approvedTeleports.contains(event.getPlayer().getUniqueId())) event.setCancelled(true);
  }

  @EventHandler(priority = EventPriority.HIGHEST, ignoreCancelled = true)
  public void teleported(PlayerTeleportEvent event) {
    if (approvedTeleports.contains(event.getPlayer().getUniqueId())) return;
    if (event.getTo() != null
        && !AdventureTransactions.permits(
            ctx, event.getPlayer().getUniqueId(), event.getTo().getWorld())) {
      event.setCancelled(true);
      return;
    }
    if (ctx.inCombat(event.getPlayer().getUniqueId())) {
      event.setCancelled(true);
      return;
    }
    if (event.getPlayer().getWorld().equals(holding)) {
      event.setCancelled(true);
      return;
    }
    if (event.getCause() == PlayerTeleportEvent.TeleportCause.END_PORTAL
        && event.getFrom().getWorld().getEnvironment() == World.Environment.THE_END) {
      if (event.getFrom().getWorld().getName().startsWith("adventure_")) {
        event.setCancelled(true);
        try {
          expeditionReturns.returnToSmp(event.getPlayer());
        } catch (Exception e) {
          failClosed(event.getPlayer(), e);
        }
        return;
      }
      Location bed = event.getPlayer().getRespawnLocation();
      if (bed != null
          && allowedWorld(bed.getWorld())
          && validRespawn(event.getPlayer(), bed)
          && bed.getBlock().isPassable()
          && bed.clone().add(0, 1, 0).getBlock().isPassable()) {
        event.setTo(bed);
        try {
          remember(event.getPlayer().getUniqueId(), bed);
        } catch (Exception e) {
          event.setCancelled(true);
          failClosed(event.getPlayer(), e);
        }
      } else {
        event.setCancelled(true);
        try {
          fallback(event.getPlayer(), "end_portal");
        } catch (Exception e) {
          failClosed(event.getPlayer(), e);
        }
      }
    }
  }

  @EventHandler(priority = EventPriority.HIGHEST, ignoreCancelled = true)
  public void damage(EntityDamageEvent event) {
    if (event.getEntity() instanceof Player p && p.getWorld().equals(holding))
      event.setCancelled(true);
  }

  @EventHandler(priority = EventPriority.HIGHEST, ignoreCancelled = true)
  public void drop(PlayerDropItemEvent event) {
    if (event.getPlayer().getWorld().equals(holding)) event.setCancelled(true);
  }

  @EventHandler(priority = EventPriority.HIGHEST, ignoreCancelled = true)
  public void interact(PlayerInteractEvent event) {
    if (event.getPlayer().getWorld().equals(holding)) event.setCancelled(true);
  }

  @EventHandler(priority = EventPriority.HIGHEST, ignoreCancelled = true)
  public void inventory(InventoryClickEvent event) {
    if (event.getWhoClicked().getWorld().equals(holding)) event.setCancelled(true);
  }

  @EventHandler(priority = EventPriority.HIGHEST, ignoreCancelled = true)
  public void drag(InventoryDragEvent event) {
    if (event.getWhoClicked().getWorld().equals(holding)) event.setCancelled(true);
  }

  @EventHandler(priority = EventPriority.HIGHEST, ignoreCancelled = true)
  public void breakBlock(BlockBreakEvent event) {
    if (event.getBlock().getWorld().equals(holding)) event.setCancelled(true);
  }

  @EventHandler(priority = EventPriority.HIGHEST, ignoreCancelled = true)
  public void placeBlock(BlockPlaceEvent event) {
    if (event.getBlock().getWorld().equals(holding)) event.setCancelled(true);
  }

  private void failClosed(Player player, Exception e) {
    ctx.plugin().getLogger().severe("Spawn state failure: " + e.getMessage());
    player.kick(ctx.screen(
            player.getUniqueId(),
            "text.your_starting_point_could_not_be_saved_safely_contact_a_467d6c65c9"));
  }

  public static final class VoidGenerator extends ChunkGenerator {
    @Override
    public boolean shouldGenerateNoise() {
      return false;
    }

    @Override
    public boolean shouldGenerateSurface() {
      return false;
    }

    @Override
    public boolean shouldGenerateCaves() {
      return false;
    }

    @Override
    public boolean shouldGenerateDecorations() {
      return false;
    }

    @Override
    public boolean shouldGenerateMobs() {
      return false;
    }

    @Override
    public boolean shouldGenerateStructures() {
      return false;
    }
  }
}
