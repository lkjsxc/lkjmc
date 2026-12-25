package com.lkjsxc.lkjmc.paper;

import com.google.gson.*;
import java.io.Reader;
import java.util.*;

/** Coordinate and district policy, independent of Bukkit and generated terrain. */
final class LobbyManifest {
  record Point(double x, double y, double z) {
    static Point array(JsonArray a) {
      if (a.size() != 3) throw new IllegalArgumentException("Expected three coordinates");
      return new Point(number(a.get(0)), number(a.get(1)), number(a.get(2)));
    }
  }
  final Point spawn, min, max;
  final float yaw, pitch;
  final double rescueBelow;
  final String world;
  /**
   * True for a natural lobby (manifest {@code gateway_mode} "region"): its directory hooks mark
   * places in the world, not lectern blocks, and none of them opens a menu.
   */
  final boolean naturalGateways;
  final Map<String, Point> hooks, approaches;

  private LobbyManifest(JsonObject data) {
    if (data.get("schema").getAsInt() != 1) throw new IllegalArgumentException("Unknown lobby schema");
    JsonObject s = data.getAsJsonObject("spawn");
    spawn = new Point(number(s.get("x")), number(s.get("y")), number(s.get("z")));
    yaw = (float) number(s.get("yaw"));
    pitch = (float) number(s.get("pitch"));
    JsonObject region = data.getAsJsonObject("protected_region");
    min = Point.array(region.getAsJsonArray("min"));
    max = Point.array(region.getAsJsonArray("max"));
    JsonObject fall = data.getAsJsonObject("fall_protection");
    rescueBelow = number(fall.get("rescue_below_y"));
    if (!fall.get("required").getAsBoolean() || !fall.get("destination").getAsString().equals("spawn")
        || min.x >= max.x || min.y >= max.y || min.z >= max.z || rescueBelow < min.y || rescueBelow >= max.y)
      throw new IllegalArgumentException("Invalid lobby rescue contract");
    world = data.getAsJsonObject("world").get("name").getAsString();
    String mode = data.has("gateway_mode") ? data.get("gateway_mode").getAsString() : "block";
    if (!mode.equals("block") && !mode.equals("region")) throw new IllegalArgumentException("Invalid gateway mode");
    naturalGateways = mode.equals("region");
    if (!world.matches("[a-z0-9_-]{1,80}") || rescue(spawn.x, spawn.y, spawn.z))
      throw new IllegalArgumentException("Unsafe lobby spawn");
    Map<String, Point> positions = new LinkedHashMap<>();
    Map<String, Point> standing = new LinkedHashMap<>();
    Set<Point> seen = new HashSet<>();
    JsonObject directories = data.getAsJsonObject("directory_hooks");
    for (String district : List.of("survival", "modded", "creative")) {
      Point point = Point.array(directories.getAsJsonObject(district).getAsJsonArray("block"));
      if (point.x != Math.floor(point.x) || point.y != Math.floor(point.y) || point.z != Math.floor(point.z)
          || rescue(point.x, point.y, point.z) || !seen.add(point))
        throw new IllegalArgumentException("Invalid lobby directory marker");
      Point approach = Point.array(directories.getAsJsonObject(district).getAsJsonArray("standing"));
      if (rescue(approach.x, approach.y, approach.z)) throw new IllegalArgumentException("Unsafe directory approach");
      positions.put(district, point);
      standing.put(district, approach);
    }
    hooks = Collections.unmodifiableMap(positions);
    approaches = Collections.unmodifiableMap(standing);
  }
  static LobbyManifest read(Reader reader) { return new LobbyManifest(JsonParser.parseReader(reader).getAsJsonObject()); }
  private static double number(JsonElement value) {
    double n = value.getAsDouble();
    if (!Double.isFinite(n) || Math.abs(n) > 30000000) throw new IllegalArgumentException("Invalid lobby coordinate");
    return n;
  }
  boolean rescue(double x, double y, double z) {
    return !Double.isFinite(x) || !Double.isFinite(y) || !Double.isFinite(z)
        || y < rescueBelow || x < min.x || x > max.x || y < min.y || y > max.y || z < min.z || z > max.z;
  }
  /** True when the rescue is for falling off the island rather than leaving the region. */
  boolean fell(double y) {
    return y < rescueBelow;
  }
  /** The district whose lectern the position is standing in front of (within three blocks). */
  String near(double x, double y, double z) {
    for (var approach : approaches.entrySet()) {
      Point point = approach.getValue();
      double dx = x - point.x(), dy = y - point.y(), dz = z - point.z();
      if (dx * dx + dy * dy + dz * dz <= 9) return approach.getKey();
    }
    return null;
  }
  String district(int x, int y, int z) {
    return hooks.entrySet().stream().filter(e -> e.getValue().equals(new Point(x,y,z)))
        .map(Map.Entry::getKey).findFirst().orElse(null);
  }
  static boolean includes(String district, String category, boolean modded) {
    return com.lkjsxc.lkjmc.common.Directory.inDistrict(district, category, modded);
  }
}
