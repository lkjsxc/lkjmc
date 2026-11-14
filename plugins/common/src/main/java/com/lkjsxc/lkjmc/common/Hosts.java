package com.lkjsxc.lkjmc.common;

import java.util.*;

/** Forced hosts: the address a player typed decides where they are taken after the lobby. */
public final class Hosts {
  private Hosts() {}

  /** Lower-case host without port, trailing dot, or the NUL-separated markers some clients add. */
  public static String normalize(String raw) {
    if (raw == null) return "";
    String host = raw;
    int nul = host.indexOf('\0');
    if (nul >= 0) host = host.substring(0, nul);
    int colon = host.lastIndexOf(':');
    if (colon > 0 && host.indexOf(':') == colon) host = host.substring(0, colon);
    host = host.strip().toLowerCase(Locale.ROOT);
    while (host.endsWith(".")) host = host.substring(0, host.length() - 1);
    return host;
  }

  /** The configured target for the typed address, or empty. Matching is exact on the host name. */
  public static Optional<String> resolve(String typed, Map<String, String> hosts) {
    String host = normalize(typed);
    if (host.isEmpty()) return Optional.empty();
    for (var entry : hosts.entrySet())
      if (normalize(entry.getKey()).equals(host)) return Optional.of(entry.getValue());
    return Optional.empty();
  }
}
