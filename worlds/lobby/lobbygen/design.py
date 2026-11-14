"""The Crossing: a deterministic floating island with three distinct routes."""
import math


def build(c):
    def radius(x, z):
        a = math.atan2(z, x)
        return 57 + 3 * math.sin(3*a + .7) + 2 * math.sin(7*a)
    def height(x, z):
        r = math.hypot(x, z)
        return 70 if r <= 14 else 69 if r <= 17 else 68 if r <= 34 else 67 if r <= 37 else 66
    # Terrain pass: layered surface and tapering, irregular stone underside.
    for x in range(-62, 63):
        for z in range(-62, 63):
            r = math.hypot(x, z)
            if r > radius(x,z): continue
            h = height(x,z)
            depth = max(2, int((radius(x,z)-r)*.32) + 3 + ((x*17+z*31)%3))
            for y in range(h-depth, h+1):
                material = 'grass_block' if y == h else 'dirt' if y >= h-2 else ('andesite' if (x*7+y*13+z*11)%13 < 3 else 'stone')
                c.set(x,y,z,material)
    # Broken stone teeth and exposed roots interrupt the underside rim.
    for x, z, depth in ((-45,-24,10),(-51,15,12),(-30,42,9),(-7,53,13),
                        (22,48,11),(47,25,14),(50,-14,10),(28,-45,12)):
        for y in range(65-depth,65):
            rad=max(0, (y-(65-depth))//4)
            for dx in range(-rad,rad+1):
                for dz in range(-rad,rad+1):
                    if abs(dx)+abs(dz)<=rad and c.get(x+dx,65,z+dz): c.set(x+dx,y,z+dz,'stone' if (dx+dz+y)%3 else 'andesite')
        if c.get(x+1,65,z):
            c.fill(x+1,65-depth,z,x+1,65-depth+4,z,'oak_log')
            c.set(x+1,64-depth,z,'hanging_roots')
    # Three paths slope with the terrain; each has an unmistakable surface.
    for x in range(-53,54):
        for z in range(-53,54):
            if math.hypot(x,z)>radius(x,z)-3: continue
            r=math.hypot(x,z); h=height(x,z)
            mat = None
            if r <= 13: mat = 'polished_andesite' if (abs(x)+abs(z))%7 else 'chiseled_stone_bricks'
            elif abs(x)<=3 and z<0: mat='cobblestone' if (x+z)%4 else 'mossy_cobblestone'
            elif abs(z)<=3 and x>0: mat='polished_deepslate' if (x+z)%4 else 'cut_copper'
            elif abs(z)<=3 and x<0: mat='smooth_quartz' if (x+z)%4 else 'orange_terracotta'
            if mat: c.set(x,h,z,mat)
    # Hall: open sides, heavy projecting piers, beams and a three-tier roof.
    for x in (-10,10):
        for z in (-10,10):
            c.fill(x,71,z,x,72,z,'stone_bricks')
            c.fill(x,73,z,x,80,z,'stripped_spruce_log')
            c.set(x,81,z,'stone_bricks')
            for dx,dz in ((1,0),(-1,0),(0,1),(0,-1)):
                c.set(x+dx,72,z+dz,'stone_brick_stairs[facing=north]')
            c.set(x,79,z+(1 if z<0 else -1),'lantern[hanging=true]')
    for i in range(-10,11):
        for v in (-10,10):
            c.set(i,81,v,'spruce_log[axis=x]'); c.set(v,81,i,'spruce_log[axis=z]')
    for lo,hi,base in ((0,12,82),(0,8,86),(0,4,90)):
        for x in range(-hi,hi+1):
            for z in range(-hi,hi+1):
                r=max(abs(x),abs(z))
                y=base+(hi-r)//3
                c.set(x,y,z,'dark_oak_planks' if r<hi else 'spruce_slab[type=bottom]')
    for i in range(-8,9):
        c.set(i,82,0,'spruce_log[axis=x]'); c.set(0,82,i,'spruce_log[axis=z]')
    for x in (-6,6):
        for z in (-6,6):
            c.fill(x,75,z,x,81,z,'iron_chain[axis=y]')
            c.set(x,74,z,'lantern[hanging=true]')
    # Luminous sculpture offset from arrival; floor spokes point toward the routes.
    c.fill(0,71,4,0,76,4,'chiseled_stone_bricks')
    c.set(0,77,4,'sea_lantern')
    for dx,dz in ((1,0),(-1,0),(0,1),(0,-1)):
        c.set(dx,74,4+dz,'amethyst_block')
    for i in range(2,10):
        for x,z in ((0,-i),(i,0),(-i,0)): c.set(x,70,z,'copper_block' if i%3==0 else 'calcite')
    # Local coordinate transform: u is transverse and v is outward along a route.
    def at(route,u,y,v,b):
        x,z = (u,-v) if route=='survival' else (v,u) if route=='modded' else (-v,-u)
        c.set(x,y,z,b)
    def directory(route, accent):
        for u in range(-5,0):
            for v in range(27,32): at(route,u,68,v,'stone_brick_slab[type=top]')
        for u in (-4,-2):
            for v in (28,30):
                for y in range(69,73): at(route,u,y,v,'spruce_fence' if route=='survival' else 'iron_bars' if route=='modded' else 'quartz_pillar')
        for u in range(-5,0):
            for v in range(27,32): at(route,u,73,v,accent)
        at(route,-3,69,29,accent); at(route,-3,70,29,'lectern[facing=south]')
        at(route,-3,72,29,'lantern[hanging=true]')
    directory('survival','spruce_slab[type=bottom]')
    directory('modded','cut_copper_slab[type=bottom]')
    directory('creative','yellow_terracotta')
    # Survival watchtower, projecting roof, field, well and seating.
    for x in (8,16):
        for z in (-45,-37):
            c.fill(x,67,z,x,82,z,'spruce_log')
            c.set(x,83,z,'lantern')
    for y in (70,77,82):
        for x in range(7,18):
            for z in range(-46,-35):
                if y==70 or x in (7,17) or z in (-46,-36): c.set(x,y,z,'spruce_planks')
    # Infilled upper storey leaves the base open while giving the tower mass.
    for y in range(78,82):
        for x in range(9,16):
            for z in (-45,-37):
                c.set(x,y,z,'spruce_planks' if x not in (11,13) or y==81 else 'glass_pane')
        for z in range(-44,-37):
            for x in (8,16):
                c.set(x,y,z,'spruce_planks' if z not in (-42,-40) or y==81 else 'glass_pane')
    for x in range(9,16): c.set(x,77,-46,'spruce_trapdoor[facing=north,half=top,open=true]')
    for y in range(83,88):
        r=6-(y-83)
        for x in range(12-r,13+r):
            for z in range(-41-r,-40+r):
                if max(abs(x-12),abs(z+41))==r: c.set(x,y,z,'dark_oak_planks')
    for x in range(-19,-8):
        for z in range(-47,-38):
            c.set(x,66,z,'farmland[moisture=7]'); c.set(x,67,z,'wheat[age=7]')
    c.fill(-19,66,-43,-9,66,-43,'water[level=0]')
    for x in range(-18,-13):
        for z in range(-35,-30):
            c.set(x,68,z,'cobblestone')
            if (x in (-18,-14) or z in (-35,-31)) and (x,z)!=(-16,-31): c.set(x,69,z,'cobblestone_wall')
            else: c.set(x,69,z,'water[level=0]')
    c.set(18,67,-29,'campfire[lit=true,signal_fire=false]')
    for x,z in ((15,-29),(21,-29),(18,-26),(18,-32)): c.set(x,67,z,'spruce_stairs[facing=north]')
    for x,z in ((-20,-36),(-21,-35),(-20,-35)): c.set(x,67,z,'hay_block')
    # Workshop with recessed glass, chimneys, catwalk, and a copper rose wheel.
    c.fill(36,67,-14,48,67,4,'polished_deepslate')
    for x in (36,48):
        for z in (-14,4): c.fill(x,68,z,x,78,z,'deepslate_bricks')
    for x in range(36,49):
        for z in (-14,4):
            for y in range(68,78):
                if x in (36,48) or y in (68,77): c.set(x,y,z,'deepslate_bricks')
                elif x%3==0: c.set(x,y,z,'tinted_glass')
    for x in range(34,51):
        for z in range(-16,7): c.set(x,79+max(0,5-abs(z+5))//2,z,'weathered_cut_copper')
    for x,z in ((39,-11),(46,-10)):
        c.fill(x,80,z,x,90,z,'deepslate_bricks')
        c.set(x,91,z,'iron_bars')
    for z in range(-12,3):
        for y in range(72,87):
            d=math.hypot(z+5,y-79)
            if 5.1<d<6.7: c.set(35,y,z,'oxidized_copper' if (y+z)%3 else 'copper_block')
            elif d<5.1 and (abs(z+5)<1 or abs(y-79)<1 or abs(abs(z+5)-abs(y-79))<1): c.set(35,y,z,'orange_stained_glass')
    for z in range(-16,7):
        c.set(33,72,z,'cut_copper_slab[type=top]'); c.set(32,73,z,'iron_bars')
    for x in range(37,49): c.set(x,76,6,'copper_block')
    for x in (38,42,46): c.set(x,75,6,'redstone_lamp[lit=true]')
    # Creative pavilion: open arches and a multicolour spire.
    for x in (-48,-34):
        for z in (-10,10):
            c.fill(x,67,z,x,76,z,'quartz_pillar')
            c.set(x,77,z,'sea_lantern')
    for x in range(-48,-33):
        for z in range(-10,11):
            if x in (-48,-34) or z in (-10,10): c.set(x,77,z,'smooth_quartz')
    for z in (-10,10):
        for x in range(-48,-33):
            y=78+int(4*math.sqrt(max(0,1-((x+41)/7)**2)))
            c.set(x,y,z,'smooth_quartz'); c.set(x,y-1,z,'cyan_stained_glass')
    for y in range(68,93):
        c.set(-41,y,0,('cyan_terracotta','yellow_terracotta','magenta_terracotta','white_concrete')[(y//3)%4])
        if y>80:
            for dx,dz in ((1,0),(-1,0),(0,1),(0,-1)): c.set(-41+dx,y,dz,'white_stained_glass')
    c.set(-41,93,0,'sea_lantern')
    # Framing ribs and roof bands give the open pavilion a sheltered silhouette.
    for x in range(-49,-32):
        for z in (-11,-10,10,11):
            y=78+int(4*math.sqrt(max(0,1-(min(7,abs(x+41))/7)**2)))
            c.set(x,y,z,'smooth_quartz')
    for z in range(-9,10):
        for x in (-48,-34): c.set(x,78,z,'cyan_stained_glass')
    for x in (-46,-36):
        for z in (-8,8): c.set(x,77,z,'lantern[hanging=true]')
    # Trees are bespoke crowns, spaced away from the three sightlines.
    def tree(x,z,wood,leaves,size):
        h=height(x,z); c.fill(x,h+1,z,x,h+size,z,wood)
        for y in range(h+size-2,h+size+2):
            rad=3 if y<h+size else 2
            for dx in range(-rad,rad+1):
                for dz in range(-rad,rad+1):
                    if abs(dx)+abs(dz)<=rad+1 and not (dx==0 and dz==0 and y<=h+size): c.set(x+dx,y,z+dz,leaves+'[persistent=true]')
    for x,z,wood,leaf,size in [(-25,-24,'oak_log','oak_leaves',7),(25,-24,'spruce_log','spruce_leaves',9),(-25,22,'birch_log','birch_leaves',7),(25,24,'oak_log','oak_leaves',8),(-45,21,'birch_log','birch_leaves',6),(40,25,'spruce_log','spruce_leaves',8),(3,45,'oak_log','oak_leaves',7),(-11,-50,'spruce_log','spruce_leaves',8)]: tree(x,z,wood,leaf,size)
    # Pond and spring, with waterfalls visible at three cliff edges.
    for x,z in ((-22,14),(21,15),(2,42)):
        for dx in range(-4,5):
            for dz in range(-3,4):
                if (dx/4)**2+(dz/3)**2<=1:
                    h=height(x+dx,z+dz); c.set(x+dx,h,z+dz,'water[level=0]'); c.set(x+dx,h-1,z+dz,'clay')
    for x,z in ((-52,16),(51,17),(5,54)):
        for y in range(49,67): c.set(x,y,z,'water[level=0]')
    for x,z in ((-20,-18),(20,-18),(-20,18),(20,18),(-34,17),(34,17),(-10,35),(12,36)):
        h=height(x,z)
        for dx,dz,plant in ((0,0,'flowering_azalea'),(1,0,'cornflower'),(0,1,'poppy'),(-1,0,'fern')): c.set(x+dx,h+1,z+dz,plant)
    # Path lamps and benches.
    for route in ('survival','modded','creative'):
        for v in (19,25,35,43,50):
            for u in (-5,5):
                x,z=(u,-v) if route=='survival' else (v,u) if route=='modded' else (-v,-u)
                h=height(x,z)
                at(route,u,h+1,v,'stone_brick_wall'); at(route,u,h+2,v,'spruce_fence'); at(route,u,h+3,v,'lantern')
        for v in (22,38):
            for u in (7,8,9):
                x,z=(u,-v) if route=='survival' else (v,u) if route=='modded' else (-v,-u)
                at(route,u,height(x,z)+1,v,'spruce_stairs[facing=north]')
    # Fourth route: level plot and a short bridge stub overlooking the horizon.
    for x in range(-8,9):
        for z in range(40,52): c.set(x,66,z,'coarse_dirt')
    for x in range(-3,4):
        for z in range(51,62): c.set(x,66,z,'spruce_planks')
    for z in range(52,62):
        for x in (-3,3): c.set(x,67,z,'spruce_fence')
    return {
        'spawn': {'x':0.5,'y':71.0,'z':0.5,'yaw':180.0,'pitch':0.0},
        'directory_hooks': {
            'survival': {'block':[-3,70,-29], 'standing':[-3.5,69,-26.5]},
            'modded': {'block':[29,70,-3], 'standing':[26.5,69,-3.5]},
            'creative': {'block':[-29,70,3], 'standing':[-26.5,69,3.5]},
        },
        'fall_protection': {'required':True,'rescue_below_y':45,'destination':'spawn'},
        'region': {'min':[-63,40,-63],'max':[63,96,63]},
        'world': {'name':'lobby','biome':'minecraft:plains','gamerules':{'minecraft:advance_weather':'false'}},
    }
