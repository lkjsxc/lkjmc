package com.lkjsxc.lkjmc.paper;

import org.bukkit.*;
import org.bukkit.entity.*;
import org.bukkit.event.*;
import org.bukkit.event.block.*;
import org.bukkit.event.entity.*;
import org.bukkit.event.hanging.*;
import org.bukkit.event.player.*;
import org.bukkit.event.vehicle.*;
import org.bukkit.event.weather.*;

/** Registered only by the lobby adapter, never by an SMP or tenant adapter. */
final class LobbySafety implements Listener {
  private final World world;
  LobbySafety(World world) { this.world = world; }
  void configure() {
    world.setStorm(false);
    world.setThundering(false);
    world.setGameRule(GameRule.DO_WEATHER_CYCLE, false);
    world.setGameRule(GameRule.DO_DAYLIGHT_CYCLE, true);
    world.setGameRule(GameRule.DO_MOB_SPAWNING, false);
    world.setGameRule(GameRule.DO_FIRE_TICK, false);
    world.setPVP(false);
  }
  private boolean here(World other) { return world.equals(other); }
  @EventHandler(priority = EventPriority.HIGHEST)
  public void hunger(FoodLevelChangeEvent e) {
    if (here(e.getEntity().getWorld())) { e.setCancelled(true); e.getEntity().setFoodLevel(20); }
  }
  @EventHandler(priority = EventPriority.HIGHEST)
  public void breakBlock(BlockBreakEvent e) { if (here(e.getBlock().getWorld())) e.setCancelled(true); }
  @EventHandler(priority = EventPriority.HIGHEST)
  public void place(BlockPlaceEvent e) { if (here(e.getBlock().getWorld())) e.setCancelled(true); }
  @EventHandler(priority = EventPriority.HIGHEST)
  public void interact(PlayerInteractEvent e) {
    if (here(e.getPlayer().getWorld())) { e.setUseInteractedBlock(Event.Result.DENY); e.setUseItemInHand(Event.Result.DENY); }
  }
  @EventHandler(priority = EventPriority.HIGHEST)
  public void entityInteract(PlayerInteractEntityEvent e) { if (here(e.getRightClicked().getWorld())) e.setCancelled(true); }
  @EventHandler(priority = EventPriority.HIGHEST)
  public void entityInteractAt(PlayerInteractAtEntityEvent e) { if (here(e.getRightClicked().getWorld())) e.setCancelled(true); }
  @EventHandler(priority = EventPriority.HIGHEST)
  public void armorStand(PlayerArmorStandManipulateEvent e) { if (here(e.getRightClicked().getWorld())) e.setCancelled(true); }
  @EventHandler(priority = EventPriority.HIGHEST)
  public void entityDamage(EntityDamageEvent e) { if (here(e.getEntity().getWorld()) && (e.getEntity() instanceof Player || e.getCause() != EntityDamageEvent.DamageCause.KILL)) e.setCancelled(true); }
  @EventHandler(priority = EventPriority.HIGHEST)
  public void entityBlock(EntityChangeBlockEvent e) { if (here(e.getBlock().getWorld())) e.setCancelled(true); }
  @EventHandler(priority = EventPriority.HIGHEST)
  public void hangingBreak(HangingBreakEvent e) { if (here(e.getEntity().getWorld())) e.setCancelled(true); }
  @EventHandler(priority = EventPriority.HIGHEST)
  public void hangingPlace(HangingPlaceEvent e) { if (here(e.getEntity().getWorld())) e.setCancelled(true); }
  @EventHandler(priority = EventPriority.HIGHEST)
  public void vehicleDamage(VehicleDamageEvent e) { if (here(e.getVehicle().getWorld())) e.setCancelled(true); }
  @EventHandler(priority = EventPriority.HIGHEST)
  public void vehicleDestroy(VehicleDestroyEvent e) { if (here(e.getVehicle().getWorld())) e.setCancelled(true); }
  @EventHandler(priority = EventPriority.HIGHEST)
  public void bucketEmpty(PlayerBucketEmptyEvent e) { if (here(e.getPlayer().getWorld())) e.setCancelled(true); }
  @EventHandler(priority = EventPriority.HIGHEST)
  public void bucketFill(PlayerBucketFillEvent e) { if (here(e.getPlayer().getWorld())) e.setCancelled(true); }
  @EventHandler(priority = EventPriority.HIGHEST)
  public void spawn(CreatureSpawnEvent e) {
    if (here(e.getEntity().getWorld()) && (e.getEntity() instanceof Enemy
        || (e.getSpawnReason() != CreatureSpawnEvent.SpawnReason.CUSTOM
            && e.getSpawnReason() != CreatureSpawnEvent.SpawnReason.COMMAND))) e.setCancelled(true);
  }
  @EventHandler(priority = EventPriority.HIGHEST)
  public void weather(WeatherChangeEvent e) { if (here(e.getWorld()) && e.toWeatherState()) e.setCancelled(true); }
  @EventHandler(priority = EventPriority.HIGHEST)
  public void thunder(ThunderChangeEvent e) { if (here(e.getWorld()) && e.toThunderState()) e.setCancelled(true); }
  @EventHandler(priority = EventPriority.HIGHEST)
  public void fire(BlockIgniteEvent e) { if (here(e.getBlock().getWorld())) e.setCancelled(true); }
  @EventHandler(priority = EventPriority.HIGHEST)
  public void spread(BlockSpreadEvent e) { if (here(e.getBlock().getWorld())) e.setCancelled(true); }
  @EventHandler(priority = EventPriority.HIGHEST)
  public void burn(BlockBurnEvent e) { if (here(e.getBlock().getWorld())) e.setCancelled(true); }
  @EventHandler(priority = EventPriority.HIGHEST)
  public void explosion(EntityExplodeEvent e) { if (here(e.getLocation().getWorld())) e.setCancelled(true); }
  @EventHandler(priority = EventPriority.HIGHEST)
  public void blockExplosion(BlockExplodeEvent e) { if (here(e.getBlock().getWorld())) e.setCancelled(true); }
  @EventHandler(priority = EventPriority.HIGHEST)
  public void teleportItem(PlayerTeleportEvent e) {
    if (here(e.getFrom().getWorld()) && (e.getCause() == PlayerTeleportEvent.TeleportCause.ENDER_PEARL
        || e.getCause() == PlayerTeleportEvent.TeleportCause.CHORUS_FRUIT)) e.setCancelled(true);
  }
  @EventHandler(priority = EventPriority.HIGHEST)
  public void drop(PlayerDropItemEvent e) { if (here(e.getPlayer().getWorld())) e.setCancelled(true); }
  @EventHandler(priority = EventPriority.HIGHEST)
  public void pickup(EntityPickupItemEvent e) {
    if (e.getEntity() instanceof Player && here(e.getEntity().getWorld())) e.setCancelled(true);
  }
  @EventHandler(priority = EventPriority.HIGHEST)
  public void flight(PlayerToggleFlightEvent e) { if (here(e.getPlayer().getWorld()) && e.isFlying()) e.setCancelled(true); }
}
