package com.lkjsxc.lkjmc.common;

/** Minecraft version comparison for "this world needs 1.21.4 or newer". */
public final class VersionGate {
  private VersionGate() {}

  /** "1.21.4" to {1, 21, 4}; null when the text is not a plain release version. */
  public static int[] parse(String version) {
    if (version == null) return null;
    String[] parts = version.strip().split("\\.");
    if (parts.length < 2 || parts.length > 3) return null;
    int[] out = new int[3];
    try {
      for (int i = 0; i < parts.length; i++) out[i] = Integer.parseInt(parts[i]);
    } catch (NumberFormatException e) {
      return null;
    }
    return out;
  }

  /**
   * True when the client is at least the minimum. Unknown or unparsable versions never block a
   * player: the backend still refuses a really incompatible client.
   */
  public static boolean atLeast(String client, String minimum) {
    int[] have = parse(client);
    int[] need = parse(minimum);
    if (have == null || need == null) return true;
    for (int i = 0; i < 3; i++) if (have[i] != need[i]) return have[i] > need[i];
    return true;
  }
}
