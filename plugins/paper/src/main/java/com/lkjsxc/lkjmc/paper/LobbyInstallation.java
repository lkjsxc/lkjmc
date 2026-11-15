package com.lkjsxc.lkjmc.paper;

import com.google.gson.*;
import java.io.*;
import java.nio.channels.FileChannel;
import java.nio.file.*;
import java.security.MessageDigest;
import java.util.*;
import org.bukkit.*;
import org.bukkit.block.Biome;
import org.bukkit.block.structure.*;
import org.bukkit.entity.Player;
import org.bukkit.structure.Structure;

/** A reviewed release checkpoint authorizes placement; ordinary adapter starts never do. */
final class LobbyInstallation {
  static String digest(byte[] bytes) throws Exception {
    return HexFormat.of().formatHex(MessageDigest.getInstance("SHA-256").digest(bytes));
  }
  static void write(Path path, JsonObject value) throws Exception {
    Path tmp = path.resolveSibling(path.getFileName() + ".pending");
    Files.writeString(tmp, value.toString(), StandardOpenOption.CREATE, StandardOpenOption.TRUNCATE_EXISTING);
    try (FileChannel f = FileChannel.open(tmp, StandardOpenOption.WRITE)) { f.force(true); }
    Files.move(tmp, path, StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING);
    try (FileChannel f = FileChannel.open(path.getParent(), StandardOpenOption.READ)) { f.force(true); }
  }
  static int[] bounds(JsonObject manifest) {
    JsonObject s = manifest.getAsJsonObject("structure");
    int[] b = new int[6];
    for (int i=0;i<3;i++) {
      b[i] = s.getAsJsonArray("origin").get(i).getAsInt();
      int n = s.getAsJsonArray("size").get(i).getAsInt();
      b[i+3] = Math.addExact(b[i], n-1);
      if (n <= 0 || n > 160) throw new IllegalArgumentException("Invalid lobby size");
    }
    // A release may replace only the island; never clear arbitrary coordinates.
    if (b[0] < -72 || b[2] < -72 || b[3] > 72 || b[5] > 72 || b[1] < 10 || b[4] > 110)
      throw new IllegalArgumentException("Lobby structure exceeds protected island");
    return b;
  }
  static boolean inside(Location p, int[] b) {
    return p.getX() >= b[0] && p.getX() < b[3]+1 && p.getY() >= b[1] && p.getY() < b[4]+1
        && p.getZ() >= b[2] && p.getZ() < b[5]+1;
  }
  static void install(LkjmcPaper plugin, World world) throws Exception {
    String permitPath = plugin.getConfig().getString("lobby-installation-file", "");
    if (permitPath.isBlank()) return; // Private rigs explicitly place their fresh fixture.
    JsonObject permit = JsonParser.parseString(Files.readString(Path.of(permitPath))).getAsJsonObject();
    byte[] raw;
    try (InputStream in = Objects.requireNonNull(plugin.getResource("lobby-manifest.json"))) { raw=in.readAllBytes(); }
    String hash = digest(raw);
    JsonObject manifest = JsonParser.parseString(new String(raw, java.nio.charset.StandardCharsets.UTF_8)).getAsJsonObject();
    if (!hash.equals(permit.get("manifest_sha256").getAsString())
        || !world.getUID().toString().equals(permit.get("world_uuid").getAsString())
        || !permit.get("snapshot").getAsString().matches("ux-[0-9]{8}T[0-9]{6}Z-[a-f0-9]{8}")
        || !(world.getGenerator() instanceof SpawnPolicy.VoidGenerator)
        || !world.getPlayers().isEmpty())
      throw new IllegalStateException("Lobby placement requires an empty void world and matching release checkpoint");
    Path template = Path.of(plugin.getConfig().getString("lobby-template-file", ""));
    byte[] nbt = Files.readAllBytes(template);
    if (!digest(nbt).equals(manifest.getAsJsonObject("structure").get("sha256").getAsString()))
      throw new IllegalStateException("Lobby template checksum mismatch");
    Path receipt = plugin.getDataFolder().toPath().resolve("lobby-placement.json");
    JsonObject old = Files.exists(receipt) ? JsonParser.parseString(Files.readString(receipt)).getAsJsonObject() : null;
    if (old != null && !world.getUID().toString().equals(old.get("world_uuid").getAsString()))
      throw new IllegalStateException("Lobby placement world changed");
    if (old != null && hash.equals(old.get("manifest_sha256").getAsString())
        && old.get("complete").getAsBoolean()) return;
    int[] current = bounds(manifest);
    List<int[]> regions = new ArrayList<>();
    regions.add(current);
    // Keep the original replaced bounds across interrupted retries.
    if (old != null) for (JsonElement m : old.getAsJsonArray("regions")) {
      JsonObject wrapper = new JsonObject(); wrapper.add("structure", m);
      int[] previous = bounds(wrapper);
      if (regions.stream().noneMatch(b -> Arrays.equals(b, previous))) regions.add(previous);
    }
    if (regions.size() > 4) throw new IllegalStateException("Too many interrupted lobby revisions");
    Structure structure = Bukkit.getStructureManager().loadStructure(new ByteArrayInputStream(nbt));
    if (structure.getSize().getBlockX()!=current[3]-current[0]+1
        || structure.getSize().getBlockY()!=current[4]-current[1]+1
        || structure.getSize().getBlockZ()!=current[5]-current[2]+1)
      throw new IllegalStateException("Lobby structure dimensions differ");
    JsonObject next = permit.deepCopy(); next.addProperty("complete", false);
    JsonArray saved = new JsonArray();
    for (int[] b: regions) {
      JsonObject region=new JsonObject(); JsonArray origin=new JsonArray(), size=new JsonArray();
      for (int i=0;i<3;i++) { origin.add(b[i]); size.add(b[i+3]-b[i]+1); }
      region.add("origin", origin); region.add("size", size); saved.add(region);
      for (int x=Math.floorDiv(b[0],16);x<=Math.floorDiv(b[3],16);x++)
        for (int z=Math.floorDiv(b[2],16);z<=Math.floorDiv(b[5],16);z++) world.getChunkAt(x,z);
    }
    next.add("regions", saved); write(receipt,next);
    // The lobby owns no player property. Replace only template bounds, including its decorative entities.
    for (var entity : world.getEntities())
      if (!(entity instanceof Player) && regions.stream().anyMatch(b -> inside(entity.getLocation(),b))) entity.remove();
    for (int[] b : regions)
      for(int x=b[0];x<=b[3];x++) for(int z=b[2];z<=b[5];z++) for(int y=b[1];y<=b[4];y++)
        world.getBlockAt(x,y,z).setType(Material.AIR,false);
    structure.place(new Location(world,current[0],current[1],current[2]),true,StructureRotation.NONE,Mirror.NONE,0,1.0f,new Random(0));
    for (int x=-72;x<=72;x+=4) for(int z=-72;z<=72;z+=4)
      for(int y=world.getMinHeight();y<world.getMaxHeight();y+=4) world.setBiome(x,y,z,Biome.PLAINS);
    world.save();
    // save-all flush waits for native region/entity writes before committing our placement marker.
    if (!Bukkit.dispatchCommand(Bukkit.getConsoleSender(), "minecraft:save-all flush"))
      throw new IllegalStateException("Lobby placement flush failed");
    next.addProperty("complete",true); next.addProperty("template_sha256",digest(nbt));
    JsonArray one = new JsonArray(); one.add(manifest.getAsJsonObject("structure")); next.add("regions",one);
    write(receipt,next);
    plugin.getLogger().info("Lobby placement complete: " + hash);
  }
}
