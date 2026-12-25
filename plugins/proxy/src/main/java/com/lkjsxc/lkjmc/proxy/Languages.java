package com.lkjsxc.lkjmc.proxy;

import java.util.Set;
import java.util.UUID;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.ConcurrentMap;
import java.util.concurrent.atomic.AtomicLong;

/**
 * The account language of each player, as last told by Core. Several requests to Core can be under
 * way at once, so every answer carries the turn in which it was asked: a slow old answer never
 * replaces a newer one.
 */
final class Languages {
  private record Known(String code, long asked) {}

  private final AtomicLong turns = new AtomicLong();
  private final ConcurrentMap<UUID, Known> known = new ConcurrentHashMap<>();

  /** Take a turn before sending the request whose answer goes to {@link #learn}. */
  long ask() {
    return turns.incrementAndGet();
  }

  void learn(UUID player, String code, long asked) {
    known.merge(player, new Known(code, asked), (old, next) -> old.asked > next.asked ? old : next);
  }

  /** The language, or null before the first successful login. */
  String get(UUID player) {
    Known value = known.get(player);
    return value == null ? null : value.code;
  }

  void retain(Set<UUID> players) {
    known.keySet().retainAll(players);
  }
}
