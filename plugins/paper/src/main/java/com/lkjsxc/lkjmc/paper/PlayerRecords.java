package com.lkjsxc.lkjmc.paper;

import com.google.gson.JsonObject;
import java.io.IOException;
import java.util.*;
import java.util.concurrent.*;
import java.util.function.Consumer;

/**
 * One durable record per player, read from memory. {@link #save} returns once the record is on disk:
 * every transition a crash must not lose uses it. {@link #saveSoon} is for the periodic position: the
 * main thread never waits for the disk, and a later save of the same player always wins over it.
 */
final class PlayerRecords {
  interface Store {
    Optional<JsonObject> read(UUID id) throws IOException;

    void write(UUID id, JsonObject value) throws IOException;
  }

  private final Store store;
  final ExecutorService writer =
      Executors.newSingleThreadExecutor(
          Thread.ofPlatform().daemon().name("lkjmc-player-records").factory());
  /** Held during disk access, one per player. Never taken by get or saveSoon. */
  private final Map<UUID, Object> disk = new ConcurrentHashMap<>();
  /** The three below change together under this object's monitor, never during disk access. */
  private final Map<UUID, JsonObject> current = new ConcurrentHashMap<>();
  private final Map<UUID, JsonObject> pending = new HashMap<>();
  private Exception failure;

  PlayerRecords(Store store) {
    this.store = store;
  }

  Set<UUID> ids() {
    return Set.copyOf(current.keySet());
  }

  /** A private copy, or null. */
  JsonObject get(UUID id) {
    JsonObject value = current.get(id);
    return value == null ? null : value.deepCopy();
  }

  void save(UUID id, JsonObject value) throws IOException {
    JsonObject saved = value.deepCopy();
    synchronized (disk(id)) {
      store.write(id, saved);
      synchronized (this) {
        pending.remove(id);
        current.put(id, saved);
      }
    }
  }

  /**
   * Changes the newest record, for a caller whose own copy may be old by now, and returns once that
   * is on disk. A position that arrives meanwhile is kept. Nothing changes if the change throws.
   */
  JsonObject update(UUID id, Consumer<JsonObject> change) throws IOException {
    synchronized (disk(id)) {
      JsonObject value;
      synchronized (this) {
        value = get(id);
        if (value == null) throw new IllegalStateException("The player record was removed");
        change.accept(value);
        current.put(id, value);
        pending.put(id, value);
      }
      settle(id);
      return value.deepCopy();
    }
  }

  /** Throws the failure of an earlier waiting write, whoever ran into it. */
  synchronized void check() throws IOException {
    if (failure != null) throw new IOException("A player record was not written", failure);
  }

  synchronized void saveSoon(UUID id, JsonObject value) {
    JsonObject saved = value.deepCopy();
    current.put(id, saved);
    // While a write is still queued only the newest value is kept, however long the disk stalls.
    if (pending.put(id, saved) == null)
      writer.execute(
          () -> {
            try {
              settle(id);
            } catch (Exception e) {
              // settle kept it for check and close.
            }
          });
  }

  /** Writes what saveSoon left for this player. Afterwards nothing of it can reach the disk. */
  void settle(UUID id) throws IOException {
    synchronized (disk(id)) {
      JsonObject value;
      synchronized (this) {
        value = pending.remove(id);
      }
      if (value == null) return;
      try {
        store.write(id, value);
      } catch (IOException | RuntimeException e) {
        synchronized (this) {
          failure = e;
          pending.putIfAbsent(id, value); // close tries once more.
        }
        throw e;
      }
    }
  }

  /** Replaces the memory with the file, for a file that something else has written. */
  Optional<JsonObject> reload(UUID id) throws IOException {
    synchronized (disk(id)) {
      Optional<JsonObject> value = store.read(id);
      synchronized (this) {
        pending.remove(id);
        // Replaced in one step: someone joining meanwhile must not look like a new player.
        if (value.isPresent()) current.put(id, value.get().deepCopy());
        else current.remove(id);
      }
      return value;
    }
  }

  void close() throws IOException {
    writer.shutdown();
    IOException failed = null;
    for (UUID id : ids())
      try {
        settle(id);
      } catch (IOException | RuntimeException e) {
        failed = new IOException(e);
      }
    if (failed != null) throw failed;
  }

  private Object disk(UUID id) {
    return disk.computeIfAbsent(id, unused -> new Object());
  }
}
