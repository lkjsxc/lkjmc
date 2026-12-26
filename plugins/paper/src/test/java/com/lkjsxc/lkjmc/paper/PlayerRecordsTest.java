package com.lkjsxc.lkjmc.paper;

import static com.lkjsxc.lkjmc.paper.PlayerStateTest.*;

import com.google.gson.JsonObject;
import com.lkjsxc.lkjmc.common.*;
import java.io.IOException;
import java.nio.file.*;
import java.util.*;
import java.util.concurrent.*;
import org.bukkit.*;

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

  public static void main(String[] args) throws Exception {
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
