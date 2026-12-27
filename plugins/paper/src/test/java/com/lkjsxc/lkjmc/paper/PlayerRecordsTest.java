package com.lkjsxc.lkjmc.paper;

import static com.lkjsxc.lkjmc.paper.PlayerStateTest.*;

import com.google.gson.JsonObject;
import com.lkjsxc.lkjmc.common.*;
import io.papermc.paper.connection.PlayerConfigurationConnection;
import io.papermc.paper.event.player.AsyncPlayerSpawnLocationEvent;
import java.io.IOException;
import java.nio.file.*;
import java.util.*;
import java.util.concurrent.*;
import java.util.logging.*;
import org.bukkit.*;
import org.bukkit.block.Block;
import org.bukkit.entity.Player;
import org.bukkit.event.player.PlayerJoinEvent;
import org.bukkit.plugin.java.JavaPlugin;
import org.bukkit.scheduler.*;
import org.bukkit.util.*;

/** A disk that stalls must not stop the game, and must not put an old position over a newer record. */
public final class PlayerRecordsTest {
  /** The real journal behind a disk that can be stalled or broken. */
  static final class Disk implements PlayerRecords.Store {
    final Journal journal;
    volatile CountDownLatch stall = new CountDownLatch(0);
    volatile boolean broken;
    final Semaphore started = new Semaphore(0);
    final List<Double> written = Collections.synchronizedList(new ArrayList<>());

    Disk() throws IOException {
      journal = new Journal(Files.createTempDirectory("player-records"));
    }

    @Override
    public Optional<JsonObject> read(UUID id) throws IOException {
      return journal.read(id);
    }

    @Override
    public void write(UUID id, JsonObject value) throws IOException {
      started.release();
      try {
        stall.await();
      } catch (InterruptedException e) {
        throw new IOException(e);
      }
      if (broken) throw new IOException("disk broken");
      journal.write(id, value);
      written.add(x(value));
    }
  }

  static void check(boolean ok, String message) {
    if (!ok) throw new AssertionError(message);
  }

  static double x(JsonObject state) {
    return state.has("location") ? state.getAsJsonObject("location").get("x").getAsDouble() : -1;
  }

  static SpawnPolicy policy(PlayerRecords records, World holding) throws Exception {
    return bare(SpawnPolicy.class, "records", records, "holding", holding);
  }

  /** Runs as the game's main thread would, while the disk is stalled until we return. */
  static void promptly(String what, Callable<?> body) throws Exception {
    var task = new FutureTask<>(body);
    Thread.ofPlatform().daemon().start(task);
    try {
      task.get(15, TimeUnit.SECONDS);
    } catch (TimeoutException e) {
      throw new AssertionError(what + " waited for the disk");
    }
  }

  static boolean fails(Callable<?> body) throws Exception {
    try {
      body.call();
      return false;
    } catch (IOException e) {
      return true;
    }
  }

  /** Everything saveSoon has queued so far has reached the disk, or failed. */
  static void drain(PlayerRecords records) throws Exception {
    records.writer.submit(() -> {}).get(60, TimeUnit.SECONDS);
  }

  static void started(Disk disk) throws Exception {
    check(disk.started.tryAcquire(60, TimeUnit.SECONDS), "No write reached the disk");
  }

  /** Starts something that has to wait for the stalled disk, and returns once it does. */
  static Thread waiting(FutureTask<?> task, String message) throws Exception {
    Thread thread = Thread.ofPlatform().daemon().start(task);
    long end = System.nanoTime() + TimeUnit.SECONDS.toNanos(60);
    // Blocked behind another write, or waiting in its own.
    while (!Set.of(Thread.State.BLOCKED, Thread.State.WAITING).contains(thread.getState())) {
      check(!task.isDone(), message);
      check(System.nanoTime() < end, "It never got to the disk: " + thread.getState());
      Thread.sleep(5);
    }
    return thread;
  }

  static World world(String name) {
    return stub(World.class, (m, a) -> m.equals("getName") ? name : null);
  }

  static Player player(UUID id, Location at, boolean dead, List<Location> arrivals) {
    return stub(
        Player.class,
        (m, a) ->
            switch (m) {
              case "getUniqueId" -> id;
              case "getWorld" -> at.getWorld();
              case "getLocation" -> at.clone();
              case "isDead" -> dead;
              case "teleport" -> {
                arrivals.add((Location) a[0]);
                yield false; // Stop here: the rest saves native player files.
              }
              default -> null;
            });
  }

  /** A server whose tasks run at once. A smooth slab floor lies at y=64 in every world. */
  static List<Player> server(World... worlds) throws Exception {
    List<Player> online = new ArrayList<>();
    BukkitScheduler scheduler =
        stub(
            BukkitScheduler.class,
            (m, a) -> {
              if (m.equals("runTask")) ((Runnable) a[1]).run();
              return null;
            });
    Server server =
        stub(
            Server.class,
            (m, a) ->
                switch (m) {
                  case "getOnlinePlayers" -> List.copyOf(online);
                  case "getPlayer" ->
                      online.stream()
                          .filter(p -> p.getUniqueId().equals(a[0]))
                          .findFirst()
                          .orElse(null);
                  case "getWorld" ->
                      Arrays.stream(worlds)
                          .filter(w -> w.getName().equals(a[0]))
                          .findFirst()
                          .orElse(null);
                  case "getScheduler" -> scheduler;
                  default -> null;
                });
    var running = Bukkit.class.getDeclaredField("server");
    running.setAccessible(true);
    running.set(null, server);
    return online;
  }

  static World ground(String name) {
    return stub(
        World.class,
        (m, a) ->
            switch (m) {
              case "getName" -> name;
              case "getWorldBorder" -> stub(WorldBorder.class, (n, b) -> true);
              case "getBlockAt" -> {
                int y = a.length == 1 ? ((Location) a[0]).getBlockY() : (int) a[1];
                yield stub(
                    Block.class,
                    (n, b) ->
                        switch (n) {
                          case "getY" -> y;
                          case "getType" -> y == 64 ? Material.SMOOTH_STONE_SLAB : Material.AIR;
                          case "isPassable" -> y != 64;
                          case "isLiquid" -> false;
                          case "getCollisionShape" ->
                              stub(
                                  VoxelShape.class,
                                  (o, c) -> List.of(new BoundingBox(0, 0, 0, 1, .5, 1)));
                          default -> null;
                        });
              }
              default -> null;
            });
  }

  /** Paper disables plugins before it disconnects the players, so no quit event saves them. */
  static void stopSavesWhereTheyStand() throws Exception {
    World living = ground("living"), nether = ground("living_nether"), holding = ground("holding");
    List<Player> online = server(living, nether, holding);
    UUID walked = UUID.randomUUID(), dead = UUID.randomUUID();
    Disk disk = new Disk();
    PlayerRecords records = new PlayerRecords(disk);
    SpawnPolicy spawns = policy(records, holding);
    spawns.save(walked, CoreClient.object("cell", 0, "phase", "known", "reason", "first_join"));
    spawns.save(dead, CoreClient.object("cell", 1, "phase", "needs_random", "reason", "death"));
    spawns.rememberSoon(walked, new Location(living, 10, 64.5, 0)); // The last periodic position.
    drain(records);
    // Seconds later they have gone through a portal, and the server stops.
    online.add(player(walked, new Location(nether, 90, 64.5, 0), false, List.of()));
    online.add(player(dead, new Location(living, 5, 64.5, 0), true, List.of()));
    spawns.close();
    online.clear();
    JsonObject saved = disk.read(walked).orElseThrow().getAsJsonObject("location");
    check(
        saved.get("world").getAsString().equals("living_nether") && saved.get("x").getAsInt() == 90,
        "Stopping kept an old position: " + saved);
    check(!disk.read(dead).orElseThrow().has("location"), "Stopping gave a dead player a position");
  }

  static final class Quiet extends JavaPlugin {
    @Override
    public Logger getLogger() {
      Logger logger = Logger.getAnonymousLogger();
      logger.setLevel(Level.OFF);
      return logger;
    }
  }

  /** An expedition the player has already come back from must not decide where they rejoin. */
  static void finishedExpeditionStaysFinished() throws Exception {
    World living = ground("living"), holding = ground("holding");
    List<Player> online = server(living, holding);
    UUID id = UUID.randomUUID();
    boolean[] locked = {true};
    JavaPlugin plugin = bare(Quiet.class);
    JsonObject projection =
        CoreClient.object(
            "worlds",
            List.of(CoreClient.object("name", "living", "enabled", true, "kind", "living")));
    PaperContext context =
        stub(
            PaperContext.class,
            (m, a) -> {
              switch (m) {
                case "async" -> ((Runnable) a[0]).run();
                case "main" -> {
                  try {
                    return ((Callable<?>) a[0]).call();
                  } catch (RuntimeException e) {
                    throw e;
                  } catch (Exception e) {
                    throw new IllegalStateException(e);
                  }
                }
              }
              return switch (m) {
                case "plugin" -> plugin;
                case "session" -> CoreClient.object("account_id", id);
                case "projection" -> projection;
                case "mustIsolate", "inCombat" -> false;
                case "mayRespawn" -> true;
                case "quarantined" -> locked[0] && ((Location) a[0]).getX() > 400;
                default -> null;
              };
            });
    PlayerRecords records = new PlayerRecords(new Disk());
    SpawnPolicy spawns =
        bare(
            SpawnPolicy.class,
            "ctx", context,
            "records", records,
            "living", living,
            "holding", holding,
            "searching", new HashSet<>(),
            "approvedTeleports", new HashSet<>());
    var returns = SpawnPolicy.class.getDeclaredField("expeditionReturns");
    returns.setAccessible(true);
    returns.set(spawns, new ExpeditionReturns(context, spawns, living));
    // As returnToSmp left it, after which the player walked from x=8 to x=500.
    JsonObject state =
        CoreClient.object("cell", 0, "phase", "needs_return", "reason", "adventure_closed");
    state.add(
        "expedition_return",
        CoreClient.object(
            "phase", "returned", "origin", SpawnPolicy.location(new Location(living, 8.5, 64.5, 0))));
    spawns.save(id, state);
    spawns.remember(id, new Location(living, 500.5, 64.5, 0));

    // They reconnect while the land there is still being saved, which takes a moment longer.
    var profile = stub(com.destroystokyo.paper.profile.PlayerProfile.class, (m, a) -> id);
    var connection = stub(PlayerConfigurationConnection.class, (m, a) -> profile);
    var event = new AsyncPlayerSpawnLocationEvent(connection, new Location(living, 0, 65, 0), false);
    spawns.firstAppearance(event);
    check(event.getSpawnLocation().getWorld() == holding, "They did not wait in the holding cell");
    locked[0] = false;
    List<Location> arrivals = new ArrayList<>();
    Player player = player(id, event.getSpawnLocation(), false, arrivals);
    online.add(player);
    spawns.joined(new PlayerJoinEvent(player, (net.kyori.adventure.text.Component) null));
    check(
        arrivals.size() == 1 && arrivals.getFirst().getX() == 500.5,
        "A finished expedition moved the player: " + arrivals);
    check(x(spawns.state(id)) == 500.5, "A finished expedition replaced the last position");

    // One that closed while they were away still brings them back to where they entered it.
    state.getAsJsonObject("expedition_return").addProperty("phase", "return_pending");
    spawns.save(id, state);
    arrivals.clear();
    spawns.joined(new PlayerJoinEvent(player, (net.kyori.adventure.text.Component) null));
    check(
        arrivals.size() == 1 && arrivals.getFirst().getX() == 8.5,
        "A closed expedition lost its return: " + arrivals);
    online.clear();
  }

  public static void main(String[] args) throws Exception {
    stopSavesWhereTheyStand();
    finishedExpeditionStaysFinished();
    World living = world("living"), holding = world("holding");
    UUID id = UUID.randomUUID(), other = UUID.randomUUID();
    JsonObject start = CoreClient.object("cell", 0, "phase", "needs_random", "reason", "first_join");

    // The periodic position during a stall: the game goes on and sees its newest values.
    Disk disk = new Disk();
    PlayerRecords records = new PlayerRecords(disk);
    SpawnPolicy spawns = policy(records, holding);
    records.save(id, start);
    records.save(other, start);
    disk.started.drainPermits();
    disk.stall = new CountDownLatch(1);
    for (int tick = 1; tick <= 5; tick++) {
      int at = tick;
      promptly(
          "The periodic position",
          () -> {
            spawns.rememberSoon(id, new Location(living, at, 64, 0));
            spawns.rememberSoon(other, new Location(living, 10 + at, 64, 0));
            check(x(spawns.state(id)) == at, "The game reads an old position");
            return null;
          });
      if (tick == 1) started(disk); // The first write is now stuck in the disk.
    }
    disk.stall.countDown();
    records.settle(id);
    records.settle(other);
    check(x(disk.read(id).orElseThrow()) == 5, "The newest position was not written");
    check(x(disk.read(other).orElseThrow()) == 15, "Another player's position was not written");
    check(disk.written.size() <= 6, "A stall queued every tick: " + disk.written);
    check(disk.read(id).orElseThrow().get("phase").getAsString().equals("known"), "phase");

    // A transition is on disk when it returns, and an older position cannot follow it.
    disk.started.drainPermits();
    disk.stall = new CountDownLatch(1);
    spawns.rememberSoon(id, new Location(living, 20, 64, 0));
    started(disk);
    spawns.rememberSoon(id, new Location(living, 21, 64, 0));
    var transition = new FutureTask<>(() -> { spawns.remember(id, new Location(living, 30, 64, 0)); return null; });
    waiting(transition, "A transition returned before it was on disk");
    disk.stall.countDown();
    transition.get(60, TimeUnit.SECONDS);
    check(x(disk.read(id).orElseThrow()) == 30, "A transition is not on disk");
    drain(records);
    // 21 may still get to the disk first, but never last.
    check(disk.written.getLast() == 30, "An older position was written after a transition");
    check(x(spawns.state(id)) == 30, "The game reads the position before the transition");

    // A slow caller changes the newest record, not the copy it once read.
    records.save(id, start);
    spawns.remember(id, new Location(living, 30, 64, 0));
    records.update(id, newest -> newest.addProperty("reason", "changed"));
    check(x(disk.read(id).orElseThrow()) == 30, "An update lost the newest position");

    // A position that arrives while an update is being written is not lost.
    disk.started.drainPermits();
    disk.stall = new CountDownLatch(1);
    var update =
        new FutureTask<>(() -> records.update(id, newest -> newest.addProperty("reason", "slow")));
    Thread.ofPlatform().daemon().start(update);
    started(disk);
    spawns.rememberSoon(id, new Location(living, 31, 64, 0));
    disk.stall.countDown();
    update.get(60, TimeUnit.SECONDS);
    drain(records);
    check(x(spawns.state(id)) == 31, "An update put the game back to an older position");
    check(x(disk.read(id).orElseThrow()) == 31, "An update dropped a newer position");
    check(
        disk.read(id).orElseThrow().get("reason").getAsString().equals("slow"),
        "A position undid an update");

    // A search that took long must not replace the place the player got meanwhile.
    JsonObject found = SpawnPolicy.location(new Location(living, 70, 64, 0));
    records.save(id, start);
    JsonObject read = spawns.state(id);
    spawns.remember(id, new Location(living, 30, 64, 0));
    boolean refused = false;
    try {
      spawns.arrive(id, read, found, "spawn");
    } catch (IllegalStateException e) {
      refused = true;
    }
    check(refused, "A slow search replaced a newer place");
    check(x(disk.read(id).orElseThrow()) == 30, "A slow search wrote over a newer place");
    records.save(id, start);
    spawns.arrive(id, spawns.state(id), found, "spawn");
    check(x(disk.read(id).orElseThrow()) == 70, "A search did not save the place it found");
    records.save(id, start);
    spawns.remember(id, new Location(living, 30, 64, 0));

    // Holding cells are never a last position.
    spawns.rememberSoon(id, new Location(holding, 99, 64, 0));
    check(x(spawns.state(id)) == 30, "A holding cell became the last position");

    // A file replaced for an absent player wins over what was waiting.
    disk.started.drainPermits();
    disk.stall = new CountDownLatch(1);
    spawns.rememberSoon(other, new Location(living, 40, 64, 0));
    started(disk);
    spawns.rememberSoon(id, new Location(living, 41, 64, 0));
    disk.stall.countDown();
    records.settle(id);
    JsonObject replaced = start.deepCopy();
    replaced.addProperty("cell", 7);
    disk.journal.write(id, replaced);
    records.reload(id);
    records.settle(id);
    check(disk.read(id).orElseThrow().equals(replaced), "An old position replaced a new file");
    check(records.get(id).equals(replaced), "The game kept the replaced record");

    // Stopping writes what still waits.
    disk.started.drainPermits();
    disk.stall = new CountDownLatch(1);
    spawns.rememberSoon(other, new Location(living, 50, 64, 0));
    started(disk);
    spawns.rememberSoon(id, new Location(living, 51, 64, 0));
    var stop = new FutureTask<>(() -> { spawns.close(); return null; });
    waiting(stop, "Stopping did not wait for the disk");
    disk.stall.countDown();
    stop.get(60, TimeUnit.SECONDS);
    check(x(disk.read(other).orElseThrow()) == 50, "Stopping lost the write in progress");
    check(x(disk.read(id).orElseThrow()) == 51, "Stopping lost a waiting position");

    // A write that fails is noticed even when quitting ran into it, and stopping tries it again.
    Disk bad = new Disk();
    PlayerRecords failing = new PlayerRecords(bad);
    SpawnPolicy unlucky = policy(failing, holding);
    failing.save(id, start);
    failing.save(other, start);
    unlucky.checkWrites();
    bad.started.drainPermits();
    bad.stall = new CountDownLatch(1);
    unlucky.rememberSoon(other, new Location(living, 60, 64, 0));
    started(bad);
    unlucky.rememberSoon(id, new Location(living, 61, 64, 0));
    bad.broken = true;
    bad.stall.countDown();
    check(fails(() -> { failing.settle(id); return null; }), "Quitting hid a failed write");
    check(fails(() -> { unlucky.checkWrites(); return null; }), "A failed write went unnoticed");
    bad.broken = false;
    unlucky.close();
    check(x(bad.read(id).orElseThrow()) == 61, "Stopping did not retry a failed write");
    check(x(bad.read(other).orElseThrow()) == 60, "Stopping did not retry the write in progress");
    Disk dead = new Disk();
    PlayerRecords lost = new PlayerRecords(dead);
    lost.save(id, start);
    dead.broken = true;
    lost.saveSoon(id, start);
    check(fails(() -> { lost.close(); return null; }), "Stopping hid a lost position");
    System.out.println("Player records verified");
  }
}
