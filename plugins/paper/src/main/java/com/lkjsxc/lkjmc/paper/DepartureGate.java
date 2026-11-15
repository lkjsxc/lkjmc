package com.lkjsxc.lkjmc.paper;

import com.google.gson.JsonObject;
import com.lkjsxc.lkjmc.common.*;
import java.nio.file.Path;
import java.util.*;
import org.bukkit.entity.*;
import org.bukkit.event.*;
import org.bukkit.event.block.*;
import org.bukkit.event.entity.*;
import org.bukkit.event.inventory.*;
import org.bukkit.event.player.*;
import org.bukkit.plugin.messaging.PluginMessageListener;

/** The last combat check runs on the same native tick thread as PvP damage. */
public final class DepartureGate implements Listener, PluginMessageListener {
  private final PaperContext ctx;
  private final SignedBridge bridge;
  private final Map<UUID, JsonObject> leaving = new HashMap<>();
  private final Map<UUID, Long> seen = new HashMap<>();

  public DepartureGate(PaperContext ctx, Path key) throws Exception {
    this(ctx, new SignedBridge(key));
    var messenger = ctx.plugin().getServer().getMessenger();
    messenger.registerIncomingPluginChannel(ctx.plugin(), SignedBridge.CHANNEL, this);
    messenger.registerOutgoingPluginChannel(ctx.plugin(), SignedBridge.CHANNEL);
  }

  DepartureGate(PaperContext ctx, SignedBridge bridge) {
    this.ctx = ctx;
    this.bridge = bridge;
  }

  public boolean leaving(UUID player) {
    JsonObject request = leaving.get(player);
    if (request == null) return false;
    if (request.get("expires_at").getAsLong() < System.currentTimeMillis()) {
      leaving.remove(player);
      return false;
    }
    return true;
  }

  /**
   * Hands "open the server directory" to the proxy, which owns the Bedrock form. Signed like every
   * frame on this channel; the proxy checks that it is about the player whose connection sent it.
   */
  public boolean directory(Player player, String district) {
    try {
      JsonObject session = ctx.session(player.getUniqueId());
      JsonObject request =
          CoreClient.object(
              "op",
              "directory",
              "district",
              district == null ? "" : district,
              "native_uuid",
              player.getUniqueId(),
              "session_id",
              session.get("session_id").getAsString(),
              "expires_at",
              System.currentTimeMillis() + 15_000);
      byte[] frame = bridge.encode(request);
      // A Bedrock client drops a form that arrives while a chest is still on screen, so the menu
      // is closed first and the request follows a moment later.
      player.closeInventory();
      org.bukkit.Bukkit.getScheduler()
          .runTaskLater(
              ctx.plugin(),
              () -> {
                if (player.isOnline())
                  player.sendPluginMessage(ctx.plugin(), SignedBridge.CHANNEL, frame);
              },
              4L);
      return true;
    } catch (Exception e) {
      return false;
    }
  }

  @Override
  public void onPluginMessageReceived(String channel, Player player, byte[] bytes) {
    try {
      JsonObject request = bridge.decode(bytes);
      if (!request.has("nonce")) return;
      UUID nonce = CoreClient.uuid(request, "nonce");
      if (!CoreClient.uuid(request, "native_uuid").equals(player.getUniqueId())
          || !CoreClient.uuid(ctx.session(player.getUniqueId()), "session_id")
              .equals(CoreClient.uuid(request, "session_id"))) return;
      if (request.get("op").getAsString().equals("release")) {
        JsonObject old = leaving.get(player.getUniqueId());
        if (old != null && CoreClient.uuid(old, "nonce").equals(nonce))
          leaving.remove(player.getUniqueId());
        return;
      }
      if (request.get("op").getAsString().equals("lobby-arrival")) {
        seen.values().removeIf(expiry -> expiry < System.currentTimeMillis());
        if (seen.putIfAbsent(nonce, request.get("expires_at").getAsLong()) == null && !ctx.official()) {
          // The proxy sends this only after Core committed cancellation. Release the old
          // departure freeze before teleporting, otherwise it would cancel the arrival.
          leaving.remove(player.getUniqueId());
          ctx.returnToLobby(player);
        }
        return;
      }
      if (!request.get("op").getAsString().equals("prepare")) return;
      seen.values().removeIf(expiry -> expiry < System.currentTimeMillis());
      if (seen.putIfAbsent(nonce, request.get("expires_at").getAsLong()) != null) return;
      SystemMessage error = null;
      if (player.isDead()) error = SystemMessage.of("text.respawn_before_travelling");
      else if (ctx.inCombat(player.getUniqueId()))
        error = SystemMessage.of("text.you_cannot_transfer_servers_for_30_seconds_after_pvp");
      else if (ctx.mustIsolate(player.getUniqueId()) || ctx.quarantined(player.getLocation()))
        error =
            SystemMessage.of(
                "text.wait_for_inventory_and_building_saves_to_finish_before_travelling");
      else if (leaving(player.getUniqueId()))
        error = SystemMessage.of("text.a_transfer_is_already_being_prepared");
      if (error == null) {
        leaving.put(player.getUniqueId(), request);
        player.closeInventory();
        try {
          WorldDurability.flush(List.of(), List.of(player));
        } catch (Exception e) {
          leaving.remove(player.getUniqueId());
          throw e;
        }
      }
      JsonObject response = request.deepCopy();
      response.addProperty("op", "result");
      response.addProperty("allowed", error == null);
      if (error != null) response.add("reason", error.json());
      player.sendPluginMessage(ctx.plugin(), SignedBridge.CHANNEL, bridge.encode(response));
    } catch (Exception e) {
      ctx.plugin()
          .getLogger()
          .warning("Rejected departure frame or failed save: " + e.getMessage());
    }
  }

  @EventHandler
  public void quit(PlayerQuitEvent e) {
    leaving.remove(e.getPlayer().getUniqueId());
  }

  @EventHandler(priority = EventPriority.HIGHEST, ignoreCancelled = true)
  public void move(PlayerMoveEvent e) {
    if (leaving(e.getPlayer().getUniqueId()) && e.hasChangedPosition()) e.setCancelled(true);
  }

  @EventHandler(priority = EventPriority.HIGHEST, ignoreCancelled = true)
  public void teleport(PlayerTeleportEvent e) {
    if (leaving(e.getPlayer().getUniqueId())) e.setCancelled(true);
  }

  @EventHandler(priority = EventPriority.HIGHEST, ignoreCancelled = true)
  public void damage(EntityDamageEvent e) {
    if (e.getEntity() instanceof Player p && leaving(p.getUniqueId())) e.setCancelled(true);
    if (e instanceof EntityDamageByEntityEvent hit) {
      Entity source = hit.getDamager();
      if (source instanceof Projectile projectile
          && projectile.getShooter() instanceof Entity shooter) source = shooter;
      if (source instanceof Player p && leaving(p.getUniqueId())) e.setCancelled(true);
    }
  }

  @EventHandler(priority = EventPriority.HIGHEST, ignoreCancelled = true)
  public void interact(PlayerInteractEvent e) {
    if (leaving(e.getPlayer().getUniqueId())) e.setCancelled(true);
  }

  @EventHandler(priority = EventPriority.HIGHEST, ignoreCancelled = true)
  public void interactEntity(PlayerInteractEntityEvent e) {
    if (leaving(e.getPlayer().getUniqueId())) e.setCancelled(true);
  }

  @EventHandler(priority = EventPriority.HIGHEST, ignoreCancelled = true)
  public void place(BlockPlaceEvent e) {
    if (leaving(e.getPlayer().getUniqueId())) e.setCancelled(true);
  }

  @EventHandler(priority = EventPriority.HIGHEST, ignoreCancelled = true)
  public void breakBlock(BlockBreakEvent e) {
    if (leaving(e.getPlayer().getUniqueId())) e.setCancelled(true);
  }

  @EventHandler(priority = EventPriority.HIGHEST, ignoreCancelled = true)
  public void click(InventoryClickEvent e) {
    if (leaving(e.getWhoClicked().getUniqueId())) e.setCancelled(true);
  }

  @EventHandler(priority = EventPriority.HIGHEST, ignoreCancelled = true)
  public void drag(InventoryDragEvent e) {
    if (leaving(e.getWhoClicked().getUniqueId())) e.setCancelled(true);
  }

  @EventHandler(priority = EventPriority.HIGHEST, ignoreCancelled = true)
  public void pickup(EntityPickupItemEvent e) {
    if (leaving(e.getEntity().getUniqueId())) e.setCancelled(true);
  }

  @EventHandler(priority = EventPriority.HIGHEST, ignoreCancelled = true)
  public void drop(PlayerDropItemEvent e) {
    if (leaving(e.getPlayer().getUniqueId())) e.setCancelled(true);
  }

  @EventHandler(priority = EventPriority.HIGHEST, ignoreCancelled = true)
  public void swap(PlayerSwapHandItemsEvent e) {
    if (leaving(e.getPlayer().getUniqueId())) e.setCancelled(true);
  }
}
