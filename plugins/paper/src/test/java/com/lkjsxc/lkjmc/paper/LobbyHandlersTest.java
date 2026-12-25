package com.lkjsxc.lkjmc.paper;

import java.lang.reflect.*;
import java.nio.file.*;
import java.util.*;
import org.bukkit.*;
import org.bukkit.block.*;
import org.bukkit.entity.*;
import org.bukkit.event.block.*;
import org.bukkit.event.entity.*;
import org.bukkit.event.player.*;
import org.bukkit.event.weather.*;
import org.bukkit.inventory.EquipmentSlot;

/** Invoke the real handlers with Bukkit event objects; policy-only tests cannot catch wiring errors. */
public final class LobbyHandlersTest {
  static void check(boolean b) { if (!b) throw new AssertionError(); }
  @SuppressWarnings("unchecked")
  static <T> T stub(Class<T> type, java.util.function.BiFunction<String,Object[],Object> f) {
    return (T) Proxy.newProxyInstance(type.getClassLoader(),new Class<?>[]{type},(o,m,a)-> {
      if(m.getName().equals("equals")) return o==a[0];
      if(m.getName().equals("hashCode")) return System.identityHashCode(o);
      if(m.getName().equals("toString")) return type.getSimpleName();
      return f.apply(m.getName(),a);
    });
  }
  static Location position;
  static float fall;
  static boolean flight;
  static int food;
  static GameMode gameMode;
  /** Every call a lobby handler makes that would put something on the player's screen. */
  static final List<String> shown = new ArrayList<>();
  static World world;
  static Block block(int x,int y,int z) {
    return stub(Block.class,(m,a)->switch(m) {
      case "getX" -> x; case "getY" -> y; case "getZ" -> z;
      case "getWorld" -> world; case "getLocation" -> new Location(world,x,y,z);
      case "getType" -> Material.LECTERN;
      default -> null;
    });
  }
  static void arrival(Location p) {
    check(p.getWorld()==world && p.getX()==.5 && p.getY()==71 && p.getZ()==.5 && p.getYaw()==180 && p.getPitch()==0);
  }
  public static void main(String[] args) throws Exception {
    world=stub(World.class,(m,a)-> m.equals("setSpawnLocation") ? true : null);
    World other=stub(World.class,(m,a)->null);
    UUID id=UUID.randomUUID(); position=new Location(world,20,75,20);
    Player player=stub(Player.class,(m,a)->switch(m) {
      case "getUniqueId" -> id; case "getWorld" -> position.getWorld(); case "getLocation" -> position;
      case "teleport" -> { position=((Location)a[0]).clone(); yield true; }
      case "setFoodLevel" -> { food=(Integer)a[0]; yield null; }
      case "setFallDistance" -> { fall=(Float)a[0]; yield null; }
      case "setAllowFlight", "setFlying" -> { flight=(Boolean)a[0]; yield null; }
      case "setGameMode" -> { gameMode=(GameMode)a[0]; yield null; }
      case "openInventory", "openBook", "sendActionBar", "showTitle", "sendMessage" -> { shown.add(m); yield null; }
      default -> null;
    });
    LobbyManifest manifest;
    try(var reader=Files.newBufferedReader(Path.of("worlds/lobby/manifest.json"))) { manifest=LobbyManifest.read(reader); }
    List<String> opened=new ArrayList<>();
    LobbyHooks hooks=new LobbyHooks(null,(p,d)->opened.add(d),manifest,world);
    fall=30;flight=true; hooks.arrive(new PlayerJoinEvent(player,(String)null));arrival(position);check(fall==0&&!flight&&food==20);
    var respawn=new PlayerRespawnEvent(player,new Location(world,1,90,1),false);
    hooks.respawn(respawn);arrival(respawn.getRespawnLocation());
    for(Location to:List.of(new Location(world,0,44.99,0),new Location(world,72.01,71,0),new Location(world,0,71,-72.01))) {
      fall=50;var move=new PlayerMoveEvent(player,position,to);hooks.move(move);arrival(move.getTo());check(fall==0);
    }
    for(var entry:manifest.hooks.entrySet()) {
      var p=entry.getValue(); var e=new PlayerInteractEvent(player,Action.RIGHT_CLICK_BLOCK,null,block((int)p.x(),(int)p.y(),(int)p.z()),BlockFace.UP,EquipmentSlot.HAND);
      hooks.directory(e);check(e.isCancelled());check(opened.getLast().equals(entry.getKey()));
    }
    // Natural gateways open nothing on entry, while lingering, or on re-entry.
    LobbyManifest wild;
    var region=com.google.gson.JsonParser.parseString(Files.readString(Path.of("worlds/lobby/manifest.json"))).getAsJsonObject();
    region.addProperty("gateway_mode","region");
    wild=LobbyManifest.read(new java.io.StringReader(region.toString()));
    List<String> regionOpened=new ArrayList<>();
    LobbyHooks wildHooks=new LobbyHooks(null,(p,d)->regionOpened.add(d),wild,world);
    var approach=wild.approaches.get("survival");
    Location inside=new Location(world,approach.x(),approach.y(),approach.z());
    Location outside=new Location(world,wild.spawn.x(),wild.spawn.y(),wild.spawn.z());
    shown.clear();
    wildHooks.move(new PlayerMoveEvent(player,outside,inside));
    for(int step=0;step<20;step++) wildHooks.move(new PlayerMoveEvent(player,inside,inside.clone().add(step*.01,0,0)));
    check(regionOpened.isEmpty() && shown.isEmpty());
    var naturalBlock=wild.hooks.get("survival");
    var naturalClick=new PlayerInteractEvent(player,Action.RIGHT_CLICK_BLOCK,null,block((int)naturalBlock.x(),(int)naturalBlock.y(),(int)naturalBlock.z()),BlockFace.UP,EquipmentSlot.HAND);
    wildHooks.directory(naturalClick);check(regionOpened.isEmpty() && !naturalClick.isCancelled());
    wildHooks.move(new PlayerMoveEvent(player,inside,outside));
    wildHooks.move(new PlayerMoveEvent(player,outside,inside));
    check(regionOpened.isEmpty());
    wildHooks.move(new PlayerMoveEvent(player,inside,outside));
    for (var entry : wild.approaches.entrySet()) {
      var point=entry.getValue();
      var place=new Location(world,point.x(),point.y(),point.z());
      var enter=new PlayerMoveEvent(player,outside,place);wildHooks.move(enter);
      check(regionOpened.isEmpty() && shown.isEmpty() && !enter.isCancelled() && enter.getTo().equals(place));
      wildHooks.move(new PlayerMoveEvent(player,place,outside));
    }
    wildHooks.returnToArrival(player);
    check(gameMode==GameMode.ADVENTURE && position.getX()==wild.spawn.x() && position.getY()==wild.spawn.y() && position.getZ()==wild.spawn.z());
    var offhand=new PlayerInteractEvent(player,Action.RIGHT_CLICK_BLOCK,null,block(-3,70,-29),BlockFace.UP,EquipmentSlot.OFF_HAND);
    int count=opened.size();hooks.directory(offhand);check(opened.size()==count);
    position=new Location(world,30,80,30);hooks.returnToArrival(player);arrival(position);
    // A cancelled outbound move may still have a departure freeze on Paper.
    UUID sessionId=UUID.randomUUID();int[] returns={0};
    PaperContext context=stub(PaperContext.class,(m,a)->switch(m) {
      case "session" -> com.lkjsxc.lkjmc.common.CoreClient.object("session_id",sessionId);
      case "official" -> false;
      case "returnToLobby" -> { returns[0]++; hooks.returnToArrival((Player)a[0]); yield null; }
      default -> throw new AssertionError("Unexpected lobby context call: "+m);
    });
    Path key=Files.createTempFile("lobby-bridge-test", ".key");byte[] keyBytes=new byte[32];
    new java.security.SecureRandom().nextBytes(keyBytes);Files.writeString(key,HexFormat.of().formatHex(keyBytes));
    var bridge=new com.lkjsxc.lkjmc.common.SignedBridge(key);Files.delete(key);
    DepartureGate gate=new DepartureGate(context,bridge);
    var field=DepartureGate.class.getDeclaredField("leaving");field.setAccessible(true);
    @SuppressWarnings("unchecked") var frozen=(Map<UUID,com.google.gson.JsonObject>)field.get(gate);
    frozen.put(id,com.lkjsxc.lkjmc.common.CoreClient.object("expires_at",System.currentTimeMillis()+15000));
    byte[] frame=bridge.encode(com.lkjsxc.lkjmc.common.CoreClient.object("op","lobby-arrival","nonce",UUID.randomUUID(),
        "native_uuid",id,"session_id",sessionId,"expires_at",System.currentTimeMillis()+15000));
    gate.onPluginMessageReceived(com.lkjsxc.lkjmc.common.SignedBridge.CHANNEL,player,frame);
    check(!gate.leaving(id) && returns[0]==1);arrival(position);
    gate.onPluginMessageReceived(com.lkjsxc.lkjmc.common.SignedBridge.CHANNEL,player,frame);check(returns[0]==1);
    LobbySafety safety=new LobbySafety(world);
    var damage = new EntityDamageEvent(player,EntityDamageEvent.DamageCause.FALL,(org.bukkit.damage.DamageSource)null,20);
    hooks.damage(damage);check(damage.isCancelled());
    var hit = new EntityDamageEvent(player,EntityDamageEvent.DamageCause.ENTITY_ATTACK,(org.bukkit.damage.DamageSource)null,5);
    safety.entityDamage(hit);check(hit.isCancelled());
    Zombie zombie=stub(Zombie.class,(m,a)->m.equals("getWorld")?world:null);
    var hostile=new CreatureSpawnEvent(zombie,CreatureSpawnEvent.SpawnReason.CUSTOM);safety.spawn(hostile);check(hostile.isCancelled());
    Cow cow=stub(Cow.class,(m,a)->m.equals("getWorld")?world:null);
    var natural=new CreatureSpawnEvent(cow,CreatureSpawnEvent.SpawnReason.NATURAL);safety.spawn(natural);check(natural.isCancelled());
    var custom=new CreatureSpawnEvent(cow,CreatureSpawnEvent.SpawnReason.CUSTOM);safety.spawn(custom);check(!custom.isCancelled());
    var summoned=new CreatureSpawnEvent(cow,CreatureSpawnEvent.SpawnReason.COMMAND);safety.spawn(summoned);check(!summoned.isCancelled());
    var entityClick=new PlayerInteractEntityEvent(player,cow,EquipmentSlot.HAND);safety.entityInteract(entityClick);check(entityClick.isCancelled());
    var thunder=new ThunderChangeEvent(world,true);safety.thunder(thunder);check(thunder.isCancelled());
    var fire=new BlockIgniteEvent(block(0,70,0),BlockIgniteEvent.IgniteCause.FLINT_AND_STEEL,player);safety.fire(fire);check(fire.isCancelled());
    var spread=new BlockSpreadEvent(block(0,70,0),block(1,70,0),null);safety.spread(spread);check(spread.isCancelled());
    var explosion=new EntityExplodeEvent(cow,position,new ArrayList<>(),1,ExplosionResult.DESTROY);safety.explosion(explosion);check(explosion.isCancelled());
    Item item=stub(Item.class,(m,a)->m.equals("getWorld")?world:null);
    var drop=new PlayerDropItemEvent(player,item);safety.drop(drop);check(drop.isCancelled());
    var pickup=new EntityPickupItemEvent(player,item,0);safety.pickup(pickup);check(pickup.isCancelled());
    var food=new FoodLevelChangeEvent(player,5);safety.hunger(food);check(food.isCancelled());
    var edit=new BlockBreakEvent(block(0,70,0),player);safety.breakBlock(edit);check(edit.isCancelled());
    var rain=new WeatherChangeEvent(world,true);safety.weather(rain);check(rain.isCancelled());
    var elsewhere=new WeatherChangeEvent(other,true);safety.weather(elsewhere);check(!elsewhere.isCancelled());
    var interact=new PlayerInteractEvent(player,Action.RIGHT_CLICK_BLOCK,null,block(1,70,1),BlockFace.UP,EquipmentSlot.HAND);
    safety.interact(interact);check(interact.useInteractedBlock()==org.bukkit.event.Event.Result.DENY);
    var pearl=new PlayerTeleportEvent(player,position,new Location(world,50,71,0),PlayerTeleportEvent.TeleportCause.ENDER_PEARL);
    safety.teleportItem(pearl);check(pearl.isCancelled());
    var flightEvent=new PlayerToggleFlightEvent(player,true);safety.flight(flightEvent);check(flightEvent.isCancelled());
    var clear=new WeatherChangeEvent(world,false);safety.weather(clear);check(!clear.isCancelled());
    // Actual bounds parser rejects attempts to clear beyond the island.
    var data=com.google.gson.JsonParser.parseString(Files.readString(Path.of("worlds/lobby/manifest.json"))).getAsJsonObject();
    int[] b=LobbyInstallation.bounds(data);check(b[0]==-67 && b[4]==102);
    data.getAsJsonObject("structure").getAsJsonArray("origin").set(0,new com.google.gson.JsonPrimitive(-73));
    try { LobbyInstallation.bounds(data);throw new AssertionError(); }catch(IllegalArgumentException expected){}
    System.out.println("Lobby handlers: exact arrival, rescue, lecterns, protection and role isolation");
  }
}
