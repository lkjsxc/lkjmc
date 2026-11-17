package com.lkjsxc.exhibits;

import java.util.*;
import org.bukkit.*;
import org.bukkit.block.*;
import org.bukkit.block.sign.Side;
import org.bukkit.command.*;
import org.bukkit.configuration.ConfigurationSection;
import org.bukkit.entity.*;
import org.bukkit.event.*;
import org.bukkit.event.block.*;
import org.bukkit.event.entity.*;
import org.bukkit.event.hanging.*;
import org.bukkit.event.inventory.*;
import org.bukkit.event.player.*;
import org.bukkit.event.vehicle.*;
import org.bukkit.event.weather.*;
import org.bukkit.generator.ChunkGenerator;
import org.bukkit.plugin.java.JavaPlugin;
import net.kyori.adventure.text.Component;

/** Dedicated, silent, immutable walking gallery. MIT; source ships with assembly scripts. */
public final class FailedAttempts extends JavaPlugin implements Listener, CommandExecutor {
    final Map<String, Location> arrivals = new LinkedHashMap<>();
    final Map<String, Location> destinations = new HashMap<>();
    final Map<UUID, Long> cooldown = new HashMap<>();
    final List<String> order = List.of("pass31", "pass59", "mesh", "sdf", "cliff", "trees");
    List<String> south=List.of();
    int southWall=9;
    Location hall;
    int half;
    boolean ready;

    public static final class VoidGenerator extends ChunkGenerator {
        @Override public boolean shouldGenerateNoise() { return false; }
        @Override public boolean shouldGenerateSurface() { return false; }
        @Override public boolean shouldGenerateBedrock() { return false; }
        @Override public boolean shouldGenerateCaves() { return false; }
        @Override public boolean shouldGenerateDecorations() { return false; }
        @Override public boolean shouldGenerateMobs() { return false; }
        @Override public boolean shouldGenerateStructures() { return false; }
    }
    @Override public ChunkGenerator getDefaultWorldGenerator(String name, String id) { return new VoidGenerator(); }
    Location location(World w, List<?> a) {
        return new Location(w, ((Number)a.get(0)).doubleValue(), ((Number)a.get(1)).doubleValue(), ((Number)a.get(2)).doubleValue(),
            a.size()>3?((Number)a.get(3)).floatValue():0, a.size()>4?((Number)a.get(4)).floatValue():0);
    }
    void protect(World w, long time) {
        w.setPVP(false); w.setDifficulty(Difficulty.PEACEFUL); w.setStorm(false); w.setThundering(false);
        w.setTime(time); w.setViewDistance(12); w.setSimulationDistance(3);
        w.setGameRule(GameRule.DO_DAYLIGHT_CYCLE,false); w.setGameRule(GameRule.DO_WEATHER_CYCLE,false);
        w.setGameRule(GameRule.DO_MOB_SPAWNING,false); w.setGameRule(GameRule.SPAWN_MONSTERS,false);
        w.setGameRule(GameRule.DO_FIRE_TICK,false); w.setGameRule(GameRule.MOB_GRIEFING,false);
        w.setGameRule(GameRule.DO_ENTITY_DROPS,false); w.setGameRule(GameRule.DO_TILE_DROPS,false);
        w.setGameRule(GameRule.DO_INSOMNIA,false); w.setGameRule(GameRule.DISABLE_RAIDS,true);
        w.setGameRule(GameRule.DO_PATROL_SPAWNING,false); w.setGameRule(GameRule.DO_TRADER_SPAWNING,false);
        w.setGameRule(GameRule.DO_WARDEN_SPAWNING,false); w.setGameRule(GameRule.RANDOM_TICK_SPEED,0);
        w.setGameRule(GameRule.FALL_DAMAGE,false); w.setGameRule(GameRule.DROWNING_DAMAGE,false);
        w.setGameRule(GameRule.FIRE_DAMAGE,false); w.setGameRule(GameRule.FREEZE_DAMAGE,false);
        w.setGameRule(GameRule.KEEP_INVENTORY,true); w.setGameRule(GameRule.SHOW_DEATH_MESSAGES,false);
        w.setGameRule(GameRule.ANNOUNCE_ADVANCEMENTS,false); w.setGameRule(GameRule.LOCATOR_BAR,false);
        w.setGameRule(GameRule.COMMAND_BLOCKS_ENABLED,false); w.setGameRule(GameRule.SPAWNER_BLOCKS_ENABLED,false);
        w.setGameRule(GameRule.TNT_EXPLODES,false); w.setGameRule(GameRule.SPAWN_RADIUS,0);
        for (Entity e : w.getEntities()) if (e instanceof Monster) e.remove();
    }
    void set(World w,int x,int y,int z,String state) { w.getBlockAt(x,y,z).setBlockData(Bukkit.createBlockData("minecraft:"+state),false); }
    void sign(World w,int x,int y,int z,String data,List<String> lines) {
        set(w,x,y,z,data); Sign s=(Sign)w.getBlockAt(x,y,z).getState();
        s.setWaxed(true);
        for (Side side:Side.values()) {
            var face=s.getSide(side); face.setColor(DyeColor.WHITE); face.setGlowingText(true);
            for(int i=0;i<4;i++) face.line(i,Component.text(i<lines.size()?lines.get(i):""));
        }
        s.update(true,false);
    }
    List<String> wrap(String text) { return wrap(text,18); }
    List<String> wrap(String text,int limit) {
        List<String> lines=new ArrayList<>(); StringBuilder b=new StringBuilder(); int width=0;
        for(int c:text.codePoints().toArray()) {
            int cw=c<128?1:2;
            if(width+cw>limit) { lines.add(b.toString()); b.setLength(0); width=0; }
            b.appendCodePoint(c); width+=cw;
        }
        if(!b.isEmpty())lines.add(b.toString());
        if(lines.size()>4)throw new IllegalStateException("Sign copy exceeds four lines: "+text);
        return lines;
    }
    String blockKey(Block b) { return b.getWorld().getName()+":"+b.getX()+":"+b.getY()+":"+b.getZ(); }
    void plate(World w,int x,int y,int z,Location destination) {
        set(w,x,y-1,z,"polished_deepslate"); set(w,x,y,z,"light_weighted_pressure_plate[power=0]");
        destinations.put(blockKey(w.getBlockAt(x,y,z)),destination);
    }
    @Override public void onEnable() { Bukkit.getScheduler().runTask(this,this::initialize); }
    void initialize() {
        try {
            half=getConfig().getInt("hall.half");
            south=getConfig().getStringList("hall.south");
            if(south.size()>6 || new HashSet<>(south).size()!=south.size())throw new IllegalStateException("Invalid south bays");
            southWall=south.isEmpty()?9:11;
            World main=Bukkit.getWorlds().getFirst();
            hall=location(main,getConfig().getList("hall.arrival"));
            protect(main,6000); main.setSpawnLocation(hall);
            for(String key:new ArrayList<>(getConfig().getConfigurationSection("exhibits").getKeys(false))) {
                var c=getConfig().getConfigurationSection("exhibits."+key);
                World w=new WorldCreator("exhibit_"+key).generator(new VoidGenerator()).generateStructures(false).createWorld();
                if(w==null)throw new IllegalStateException("World load failed: "+key);
                // Original new-world build step only. Export strips this private bake plan.
                if(key.equals("isles") && getConfig().getBoolean("generation.enabled",false)) {
                    int grown=0;
                    for(Object row:getConfig().getList("generation.native_oaks",List.of())) {
                        List<?> t=(List<?>)row;
                        if(w.generateTree(location(w,t),new Random(((Number)t.get(3)).longValue()),TreeType.TREE))grown++;
                    }
                    if(grown<3)throw new IllegalStateException("Native oak generation failed");
                    getLogger().info("Native oak build: "+grown);
                }
                protect(w,c.getLong("time"));
                Location a=location(w,c.getList("arrival")); arrivals.put(w.getName(),a); w.setSpawnLocation(a);
            }
            // Deterministic hall. Six 3-wide bays cannot fit on a 9-wide north wall;
            // the 9-block interior depth is kept, and the north wall is lengthened.
            for(int x=-half-1;x<=half+1;x++)for(int z=-3;z<=southWall;z++)for(int y=64;y<=70;y++) {
                String b=y==64?"polished_deepslate":y==70?"dark_oak_planks":
                    x==-half-1||x==half+1||z==-3||z==southWall?"deepslate_bricks":"air";
                set(main,x,y,z,b);
            }
            for(int x=-half;x<=half;x++)for(int y=65;y<=69;y++)for(int z=-2;z<=-1;z++)set(main,x,y,z,"deepslate_bricks");
            for(int i=0;i<order.size();i++) {
                String key=order.get(i); int x=-15+i*6;
                for(int dx=-1;dx<=1;dx++)for(int z=-2;z<=-1;z++)for(int y=65;y<=67;y++)set(main,x+dx,y,z,"air");
                plate(main,x,65,-2,arrivals.get("exhibit_"+key));
                var c=getConfig().getConfigurationSection("exhibits."+key);
                sign(main,x-1,68,0,"dark_oak_wall_sign[facing=south,waterlogged=false]",wrap(c.getString("title")));
                sign(main,x,68,0,"dark_oak_wall_sign[facing=south,waterlogged=false]",wrap(c.getString("line")));
                set(main,x,68,2,"iron_chain[axis=y,waterlogged=false]"); set(main,x,69,2,"iron_chain[axis=y,waterlogged=false]");
                set(main,x,67,2,"lantern[hanging=true,waterlogged=false]");
                set(main,x,68,south.isEmpty()?7:6,"iron_chain[axis=y,waterlogged=false]"); set(main,x,69,south.isEmpty()?7:6,"iron_chain[axis=y,waterlogged=false]");
                set(main,x,67,south.isEmpty()?7:6,"lantern[hanging=true,waterlogged=false]");
            }
            if(!south.isEmpty()) {
                for(int x=-half;x<=half;x++)for(int z=9;z<=10;z++)for(int y=65;y<=69;y++)set(main,x,y,z,"deepslate_bricks");
                for(int i=0;i<south.size();i++) {
                    String key=south.get(i); int x=-15+i*6;
                    if(!arrivals.containsKey("exhibit_"+key))throw new IllegalStateException("Unknown south exhibit");
                    for(int dx=-1;dx<=1;dx++)for(int z=9;z<=10;z++)for(int y=65;y<=67;y++)set(main,x+dx,y,z,"air");
                    plate(main,x,65,10,arrivals.get("exhibit_"+key));
                    var c=getConfig().getConfigurationSection("exhibits."+key);
                    sign(main,x+1,68,8,"dark_oak_wall_sign[facing=north,waterlogged=false]",wrap(c.getString("title")));
                    sign(main,x,68,8,"dark_oak_wall_sign[facing=north,waterlogged=false]",wrap(c.getString("line"),20));
                }
            }
            // End lights cover the five clear blocks beyond the last bay on each end.
            for(int x:new int[]{-21,21})for(int z:new int[]{1,6}) {
                set(main,x,68,z,"iron_chain[axis=y,waterlogged=false]"); set(main,x,69,z,"iron_chain[axis=y,waterlogged=false]");
                set(main,x,67,z,"lantern[hanging=true,waterlogged=false]");
            }
            for(String name:arrivals.keySet()) {
                String key=name.substring(8); var c=getConfig().getConfigurationSection("exhibits."+key);
                List<?> a=c.getList("return"); World w=Bukkit.getWorld(name);
                int x=((Number)a.get(0)).intValue(),y=((Number)a.get(1)).intValue(),z=((Number)a.get(2)).intValue();
                plate(w,x,y,z,hall);
                List<?> rs=c.getList("return_sign");
                sign(w,((Number)rs.get(0)).intValue(),((Number)rs.get(1)).intValue(),((Number)rs.get(2)).intValue(),"dark_oak_sign[rotation=8,waterlogged=false]",List.of("展示室に戻る"));
                if(key.equals("trees")) {
                    // Assembly validates the extra plate/sign surface separately.
                    List<?> o=getConfig().getList("exhibits.trees.oak_plate");
                    int ox=((Number)o.get(0)).intValue(),oy=((Number)o.get(1)).intValue(),oz=((Number)o.get(2)).intValue();
                    plate(w,ox,oy,oz,arrivals.get("exhibit_oak"));
                    sign(w,ox+1,oy,oz,"dark_oak_sign[rotation=0,waterlogged=false]",List.of("樫を見る"));
                }
            }
            Bukkit.getPluginManager().registerEvents(this,this); ready=true;
            getCommand("exhibits-audit").setExecutor(this);
            Bukkit.getScheduler().runTaskTimer(this,()-> {
                for(Player p:Bukkit.getOnlinePlayers()) {
                    p.setFoodLevel(20); p.setSaturation(20); p.setFireTicks(0); p.setFallDistance(0);
                    Location a=arrivals.get(p.getWorld().getName());
                    if(a!=null) { Location l=p.getLocation(); if(l.getY() < getConfig().getDouble("exhibits."+p.getWorld().getName().substring(8)+".minimum_y",-63) || Bounds.lost(a.getX(),a.getZ(),l.getX(),l.getZ()))travel(p,a); }
                }
            },1,10);
            getLogger().info("Exhibits ready: "+arrivals.size()+" dimensions, "+destinations.size()+" plates");
        } catch(Exception e) { getLogger().log(java.util.logging.Level.SEVERE,"Gallery failed closed",e); Bukkit.shutdown(); }
    }
    void mode(Player p) { p.setGameMode(GameMode.ADVENTURE); p.setInvulnerable(true); p.setAllowFlight(arrivals.containsKey(p.getWorld().getName())); if(!p.getAllowFlight())p.setFlying(false); }
    void travel(Player p,Location to) { cooldown.put(p.getUniqueId(),System.currentTimeMillis()+1000); p.teleport(to); mode(p); }
    @EventHandler(priority=EventPriority.HIGHEST) public void join(PlayerJoinEvent e) { e.joinMessage(null); if(ready)travel(e.getPlayer(),hall); }
    @EventHandler public void quit(PlayerQuitEvent e) { e.quitMessage(null); cooldown.remove(e.getPlayer().getUniqueId()); }
    @EventHandler public void changed(PlayerChangedWorldEvent e) { mode(e.getPlayer()); }
    @EventHandler public void respawn(PlayerRespawnEvent e) { e.setRespawnLocation(hall); }
    @EventHandler(ignoreCancelled=true) public void move(PlayerMoveEvent e) {
        Player p=e.getPlayer(); Location l=e.getTo();
        if(l.getWorld().equals(hall.getWorld()) && (l.getY()<65 || l.getY()>69 || l.getX()<-half || l.getX()>half+1 || l.getZ()<-2.7 || l.getZ()>southWall)) { e.setTo(hall); return; }
        // The edge of an exhibit holds the visitor where they stand; it never sends them back to the arrival.
        Location a=arrivals.get(l.getWorld().getName()), f=e.getFrom();
        if(a!=null && Bounds.refuses(a.getX(),a.getZ(),f.getX(),f.getZ(),l.getX(),l.getZ())) {
            Location back=f.clone(); back.setYaw(l.getYaw()); back.setPitch(l.getPitch()); e.setTo(back); return;
        }
        if(cooldown.getOrDefault(p.getUniqueId(),0L)>System.currentTimeMillis())return;
        Location d=destinations.get(blockKey(l.getBlock())); if(d==null)d=destinations.get(blockKey(l.clone().subtract(0,.05,0).getBlock()));
        if(d!=null)travel(p,d);
    }
    @EventHandler(priority=EventPriority.HIGHEST) public void interact(PlayerInteractEvent e) { e.setCancelled(true); }
    @EventHandler(priority=EventPriority.HIGHEST) public void entityUse(PlayerInteractEntityEvent e) { e.setCancelled(true); }
    @EventHandler public void armor(PlayerArmorStandManipulateEvent e) { e.setCancelled(true); }
    @EventHandler public void breakBlock(BlockBreakEvent e) { e.setCancelled(true); }
    @EventHandler public void placeBlock(BlockPlaceEvent e) { e.setCancelled(true); }
    @EventHandler public void damage(EntityDamageEvent e) { e.setCancelled(true); }
    @EventHandler public void hunger(FoodLevelChangeEvent e) { e.setCancelled(true); }
    @EventHandler public void spawn(CreatureSpawnEvent e) { e.setCancelled(true); }
    @EventHandler public void explode(EntityExplodeEvent e) { e.setCancelled(true); }
    @EventHandler public void explodeBlock(BlockExplodeEvent e) { e.setCancelled(true); }
    @EventHandler public void change(EntityChangeBlockEvent e) { e.setCancelled(true); }
    @EventHandler public void fluid(BlockFromToEvent e) { e.setCancelled(true); }
    @EventHandler public void spread(BlockSpreadEvent e) { e.setCancelled(true); }
    @EventHandler public void fade(BlockFadeEvent e) { e.setCancelled(true); }
    @EventHandler public void burn(BlockBurnEvent e) { e.setCancelled(true); }
    @EventHandler public void ignite(BlockIgniteEvent e) { e.setCancelled(true); }
    @EventHandler public void leaves(LeavesDecayEvent e) { e.setCancelled(true); }
    @EventHandler public void grow(BlockGrowEvent e) { e.setCancelled(true); }
    @EventHandler public void hanging(HangingBreakEvent e) { e.setCancelled(true); }
    @EventHandler public void bucket(PlayerBucketEmptyEvent e) { e.setCancelled(true); }
    @EventHandler public void bucketFill(PlayerBucketFillEvent e) { e.setCancelled(true); }
    @EventHandler public void drop(PlayerDropItemEvent e) { e.setCancelled(true); }
    @EventHandler public void pickup(EntityPickupItemEvent e) { if(e.getEntity() instanceof Player)e.setCancelled(true); }
    @EventHandler public void inventory(InventoryClickEvent e) { e.setCancelled(true); }
    @EventHandler public void drag(InventoryDragEvent e) { e.setCancelled(true); }
    @EventHandler public void portal(PlayerPortalEvent e) { e.setCancelled(true); }
    @EventHandler public void weather(WeatherChangeEvent e) { if(e.toWeatherState())e.setCancelled(true); }
    @EventHandler public void thunder(ThunderChangeEvent e) { if(e.toThunderState())e.setCancelled(true); }
    @Override public boolean onCommand(CommandSender sender,Command cmd,String label,String[] args) {
        if(!(sender instanceof ConsoleCommandSender))return true;
        int min=15; int bad=0; World w=hall.getWorld();
        for(int x=-half;x<=half;x++)for(int z=0;z<=8;z++) min=Math.min(min,w.getBlockAt(x,65,z).getLightFromBlocks());
        for(int i=0;i<order.size();i++)for(int dx=-1;dx<=1;dx++)for(int z=-2;z<=-1;z++)
            min=Math.min(min,w.getBlockAt(-15+i*6+dx,65,z).getLightFromBlocks());
        for(int i=0;i<south.size();i++)for(int dx=-1;dx<=1;dx++)for(int z=9;z<=10;z++)
            min=Math.min(min,w.getBlockAt(-15+i*6+dx,65,z).getLightFromBlocks());
        for(Location a:arrivals.values()) { a.getChunk().load(); if(!standable(a)) { bad++; getLogger().warning("UNSAFE "+a); } }
        for(var e:destinations.entrySet()) { Location a=e.getValue(); a.getChunk().load(); if(!standable(a)) { bad++; getLogger().warning("UNSAFE "+a); } }
        getLogger().info("AUDIT worlds="+arrivals.size()+" plates="+destinations.size()+" unsafe="+bad+" hall_min_block_light="+min);
        return true;
    }
    boolean standable(Location a) {
        boolean support=false;
        for(double dx:new double[]{-.29,.29})for(double dz:new double[]{-.29,.29}) {
            Location p=a.clone().add(dx,0,dz);
            if(!p.getBlock().isPassable() || !p.clone().add(0,1,0).getBlock().isPassable())return false;
            support |= p.clone().subtract(0,.05,0).getBlock().getType().isSolid();
        }
        return support;
    }
}
