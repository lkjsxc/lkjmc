package com.lkjsxc.lkjmc.paper;

import com.google.gson.*;
import com.lkjsxc.lkjmc.common.*;
import java.lang.reflect.*;
import java.nio.file.Files;
import java.util.*;
import java.util.function.BiFunction;
import org.bukkit.*;
import org.bukkit.block.Block;
import org.bukkit.entity.Player;
import org.bukkit.inventory.*;
import org.bukkit.util.*;

/** Runs the real world-job handlers on what a player holds and where they stand. */
public final class PlayerStateTest {
  static <T> T stub(Class<T> type, BiFunction<String, Object[], Object> f) {
    return type.cast(
        Proxy.newProxyInstance(
            type.getClassLoader(),
            new Class<?>[] {type},
            (o, m, a) ->
                switch (m.getName()) {
                  case "equals" -> o == a[0];
                  case "hashCode" -> System.identityHashCode(o);
                  default -> f.apply(m.getName(), a);
                }));
  }

  /** An instance without its constructor, which needs a running server. */
  static <T> T bare(Class<T> type, Object... fields) throws Exception {
    Field unsafe = sun.misc.Unsafe.class.getDeclaredField("theUnsafe");
    unsafe.setAccessible(true);
    T value = type.cast(((sun.misc.Unsafe) unsafe.get(null)).allocateInstance(type));
    for (int i = 0; i < fields.length; i += 2) {
      Field field = type.getDeclaredField((String) fields[i]);
      field.setAccessible(true);
      field.set(value, fields[i + 1]);
    }
    return value;
  }

  static final class Stack extends ItemStack {
    final Material type;
    int amount;

    Stack(Material type, int amount) {
      this.type = type;
      this.amount = amount;
    }

    @Override public Material getType() { return type; }
    @Override public int getAmount() { return amount; }
    @Override public void setAmount(int value) { amount = value; }
    @Override public boolean hasItemMeta() { return false; }
    @Override public boolean isEmpty() { return amount == 0; }
    @Override public Stack clone() { return new Stack(type, amount); }
    @Override public byte[] serializeAsBytes() { return (type + "x" + amount + ";").getBytes(); }
  }

  static Location arrived;

  public static void main(String[] args) throws Exception {
    UUID id = UUID.randomUUID(), account = UUID.randomUUID(), job = UUID.randomUUID();
    World living =
        stub(
            World.class,
            (m, a) ->
                switch (m) {
                  case "getName" -> "living";
                  case "getChunkAt" -> stub(Chunk.class, (n, b) -> true);
                  // The floor is a row of bottom slabs at y=64.
                  case "getBlockAt" -> {
                    int y = a.length == 1 ? ((Location) a[0]).getBlockY() : (int) a[1];
                    yield stub(
                        Block.class,
                        (n, b) ->
                            switch (n) {
                              case "getY" -> y;
                              case "isPassable" -> y != 64;
                              case "getCollisionShape" ->
                                  stub(
                                      VoxelShape.class,
                                      (o, c) -> List.of(new BoundingBox(0, 0, 0, 1, .5, 1)));
                              default -> null;
                            });
                  }
                  default -> null;
                });
    // 64 cobblestone in the inventory; three diamonds on the cursor while a chest is open.
    ItemStack[] slots = new ItemStack[36];
    slots[0] = new Stack(Material.COBBLESTONE, 64);
    ItemStack[] cursor = {new Stack(Material.DIAMOND, 3)};
    PlayerInventory inventory =
        stub(PlayerInventory.class, (m, a) -> m.equals("getStorageContents") ? slots.clone() : null);
    Player player =
        stub(
            Player.class,
            (m, a) ->
                switch (m) {
                  case "getUniqueId" -> id;
                  case "getWorld" -> living;
                  case "isDead" -> false;
                  case "getInventory" -> inventory;
                  case "closeInventory" -> { // Minecraft puts the cursor back in a free slot.
                    if (cursor[0] != null) slots[1] = cursor[0];
                    cursor[0] = null;
                    yield null;
                  }
                  case "teleport" -> {
                    arrived = (Location) a[0];
                    yield false; // Stop here: the rest saves native player files.
                  }
                  case "getPersistentDataContainer" -> throw new IllegalStateException("stop");
                  default -> null;
                });
    Server server =
        stub(
            Server.class,
            (m, a) ->
                switch (m) {
                  case "getOnlinePlayers" -> List.of(player);
                  case "getWorld" -> living;
                  default -> null;
                });
    Field running = Bukkit.class.getDeclaredField("server");
    running.setAccessible(true);
    running.set(null, server);
    JsonObject projection =
        CoreClient.object(
            "worlds",
            List.of(CoreClient.object("name", "living", "enabled", true, "kind", "living")));
    PaperContext context =
        stub(
            PaperContext.class,
            (m, a) ->
                switch (m) {
                  case "session" -> CoreClient.object("account_id", account);
                  case "projection" -> projection;
                  case "inCombat", "departing" -> false;
                  default -> null;
                });
    Journal journal = new Journal(Files.createTempDirectory("player-state"));
    Map<UUID, JsonObject> recovering = new HashMap<>();
    List<String> failures = new ArrayList<>();
    PaperJobs jobs =
        bare(
            PaperJobs.class,
            "ctx", context,
            "inventory",
                bare(
                    InventoryTransactions.class,
                    "ctx", context, "journal", journal, "recovering", recovering),
            "spawns",
                bare(SpawnPolicy.class, "ctx", context, "approvedTeleports", new HashSet<>()));

    run(jobs, job, account, "npc.sell", CoreClient.object("material", "COBBLESTONE", "amount", 64));
    String saved =
        new String(
            Base64.getDecoder().decode(journal.read(job).orElseThrow().get("after").getAsString()));
    if (saved.contains("COBBLESTONE") || !saved.contains("DIAMONDx3"))
      failures.add("Selling lost the three diamonds held on the cursor");
    recovering.clear();

    JsonObject home = SpawnPolicy.location(new Location(living, 8.5, 64.5, 8.5));
    Exception refused =
        run(jobs, UUID.randomUUID(), account, "home.travel", CoreClient.object("location", home));
    if (arrived == null || arrived.getY() != 64.5)
      failures.add("A home on a slab floor is unreachable: " + refused.getMessage());
    // The same slab does obstruct someone who would stand inside it.
    arrived = null;
    home.addProperty("y", 64);
    run(jobs, UUID.randomUUID(), account, "home.travel", CoreClient.object("location", home));
    if (arrived != null) failures.add("A player arrived inside a block");
    if (!failures.isEmpty()) throw new AssertionError(failures);
    System.out.println("Player state: held items survive jobs; homes on slabs are reachable");
  }

  static Exception run(PaperJobs jobs, UUID id, UUID account, String kind, JsonObject payload)
      throws Exception {
    Method execute = PaperJobs.class.getDeclaredMethod("execute", JsonObject.class);
    execute.setAccessible(true);
    try {
      execute.invoke(
          jobs, CoreClient.object("id", id, "actor", account, "kind", kind, "payload", payload));
      return null;
    } catch (InvocationTargetException e) {
      return (Exception) e.getCause();
    }
  }
}
