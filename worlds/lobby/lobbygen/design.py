"""The Crossing: a deterministic floating island with three distinct routes."""
import math
from . import finish


def build(c):
    def radius(x, z):
        a = math.atan2(z, x)
        return 55 + 5 * math.sin(3*a + .7) + 3 * math.sin(7*a) + 1.5 * math.sin(11*a + 1)
    def height(x, z):
        r = math.hypot(x, z)
        base = 70 if r <= 14 else 69 if r <= 17 else 68 if r <= 34 else 67 if r <= 37 else 66
        # Preserve approaches and existing plaza foundations while raising garden mounds.
        garden = r > 19 and abs(x)>9 and abs(z)>9 and not (r>34 and (abs(x)<22 and z<0 or abs(z)<17))
        return base + (max(0, round(1.3*math.sin(x*.16)*math.cos(z*.13)+.5*math.sin((x+z)*.23))) if garden else 0)
    # Terrain pass: layered surface and tapering, irregular stone underside.
    for x in range(-65, 66):
        for z in range(-65, 66):
            r = math.hypot(x, z)
            if r > radius(x,z): continue
            h = height(x,z)
            depth = max(6, int(11 + 5*math.sin(math.atan2(z,x)*5+.4) + 29 * max(0, 1-r/radius(x,z))**1.15))
            for y in range(h-depth, h+1):
                noise = (x*19+y*31+z*43)%101
                # Alternating horizontal shelves cut back into the rim.
                inset = (0, 2, 1, 3)[((h-y)//3)%4] if h-y > 2 else 0
                if r > radius(x,z)-inset: continue
                layer = ('stone','andesite','tuff','stone','deepslate')[((h-y)//3)%5] if noise%11 else ('mossy_cobblestone' if y>h-12 else 'cobbled_deepslate')
                material = (('grass_block','moss_block','coarse_dirt','podzol','rooted_dirt')[noise%5] if (math.sin(x*.23)+math.cos(z*.19)+math.sin((x+z)*.12)>1.5 and noise%5<2) else 'grass_block') if y == h else ('dirt' if (x*7+z*11)%5<3 else 'rooted_dirt') if y >= h-1 else ('coal_ore' if noise == 0 and y > 43 else 'iron_ore' if noise == 1 and y > 43 else layer)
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
    # Detached fragments and tapered stone drips break up the mountain profile.
    for x,z,top,rad in ((-59,-36,60,6),(58,-32,63,5),(-62,31,61,5),(58,37,58,6),(18,62,60,4)):
        for dx in range(-rad,rad+1):
            for dz in range(-rad,rad+1):
                d=math.hypot(dx,dz)
                if d>rad: continue
                deep=max(4,int((rad-d)*1.6)+4)
                for y in range(top-deep,top+1):
                    c.set(x+dx,y,z+dz, 'grass_block' if y==top else 'tuff' if (dx+dz+y)%4==0 else 'stone')
        c.fill(x,top+1,z,x,top+4,z,'spruce_log')
        for dx in range(-2,3):
            for dz in range(-2,3):
                if abs(dx)+abs(dz)<4: c.set(x+dx,top+5,z+dz,'spruce_leaves[persistent=true]')
    for x in range(-44,45,5):
        for z in range(-44,45,5):
            r=math.hypot(x,z)
            if r>46 or (x*17+z*13)%7>2: continue
            bottom=height(x,z)-max(11,int(11+29*max(0,1-r/radius(x,z))**1.15+1.5*math.sin(x*.24)*math.cos(z*.19)))
            length=2+abs((x*7+z*11)%8)
            for j in range(length):
                c.set(x,bottom-j-1,z,'cobbled_deepslate' if j<length-2 else 'pointed_dripstone[vertical_direction=down,thickness=tip]')
            if (x+z)%3==0: c.set(x+1,bottom-1,z,'hanging_roots')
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
    # Stone terrace faces, interrupted by broad axial flights.
    for x in range(-39,40):
        for z in range(-39,40):
            r=math.hypot(x,z)
            if (14<r<16 or 34<r<36) and abs(x)>5 and abs(z)>5:
                h=height(x,z)
                c.set(x,h,z,'mossy_stone_bricks' if (x+z)%4==0 else 'stone_bricks')
    for route in ('n','e','w'):
        for v in (15,16,35,36):
            for u in range(-3,4):
                x,z=(u,-v) if route=='n' else (v,u) if route=='e' else (-v,u)
                c.set(x,height(x,z),z,'stone_brick_stairs[facing=' + ('south' if route=='n' else 'west' if route=='e' else 'east') + ']')
    # Gravel shoulders and garden planting follow the ground rather than a grid.
    for x in range(-55,56):
        for z in range(-55,56):
            r=math.hypot(x,z); h=height(x,z)
            if r>radius(x,z)-2: continue
            n=(x*97+z*193+x*z*11)%137
            if r>18 and (5<=abs(x)<=6 and z<0 or 5<=abs(z)<=6 and abs(x)>18):
                c.set(x,h,z,'gravel' if n%3 else 'coarse_dirt')
            elif r>19 and abs(x)>8 and abs(z)>8 and c.get(x,h+1,z) is None:
                if n<3: c.set(x,h+1,z,('short_grass','fern','dandelion')[n])
                elif n==4: c.set(x,h+1,z,'poppy')
                elif n==5: c.set(x,h+1,z,'cornflower')
                elif n==6: c.set(x,h+1,z,'flowering_azalea')
                elif n==7: c.plant2(x,h+1,z,'tall_grass')
                elif n==8: c.set(x,h+1,z,'mossy_cobblestone')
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
    for lo,hi,base in ((0,13,82),(0,9,89),(0,5,96)):
        for x in range(-hi,hi+1):
            for z in range(-hi,hi+1):
                r=max(abs(x),abs(z))
                y=base+(hi-r)//2 + (1 if abs(x)>=hi-1 and abs(z)>=hi-1 else 0)
                c.set(x,y,z,'dark_oak_planks' if r<hi else 'spruce_slab[type=bottom]')
    for i in range(-8,9):
        c.set(i,82,0,'spruce_log[axis=x]'); c.set(0,82,i,'spruce_log[axis=z]')
    for x in (-6,6):
        for z in (-6,6):
            c.fill(x,75,z,x,81,z,'iron_chain[axis=y]')
            c.set(x,74,z,'lantern[hanging=true]')
    # Exposed diagonal brackets and bright inset ceiling keep the open hall legible.
    for x in (-10,10):
        for z in (-10,10):
            for k in range(1,4):
                c.set(x+(k if x<0 else -k),81-k//2,z,'stripped_spruce_log[axis=x]')
                c.set(x,81-k//2,z+(k if z<0 else -k),'stripped_spruce_log[axis=z]')
            c.set(x,78,z,'lantern[hanging=true]')
    for x in range(-9,10):
        for z in range(-9,10):
            if (abs(x)+abs(z))%6==0: c.set(x,70,z,'smooth_quartz')
            elif max(abs(x),abs(z))%4==0: c.set(x,70,z,'spruce_planks')
    for x in (-8,0,8):
        for z in (-8,0,8):
            if x or z: c.set(x,81,z,'shroomlight')
    c.fill(0,98,0,0,101,0,'stripped_spruce_log')
    c.set(0,102,0,'lantern')
    # Upper tier posts visually carry the roofs rather than leaving floating caps.
    for x in (-5,5):
        for z in (-5,5): c.fill(x,85,z,x,96,z,'stripped_spruce_log')
    for x in range(-5,6):
        for z in (-5,5): c.set(x,89,z,'spruce_log[axis=x]')
    for z in range(-5,6):
        for x in (-5,5): c.set(x,89,z,'spruce_log[axis=z]')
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
    # Survival windmill, with crossed cloth sails on its plaza-facing facade.
    for x in range(-5,6):
        for z in range(-51,-40):
            c.set(x,66,z,'cobblestone')
            for y in range(67,87):
                if x in (-5,5) or z in (-51,-41):
                    c.set(x,y,z, 'spruce_log' if x in (-5,5) or y%5==0 else 'stripped_birch_log')
    for y in range(87,92):
        r=max(0,6-(y-87))
        for x in range(-r,r+1):
            for z in range(-46-r,-45+r): c.set(x,y,z,'dark_oak_planks')
    for d in range(-11,12):
        for w in (-1,0,1):
            c.set(d,82+w,-40,'white_wool' if w else 'spruce_log[axis=x]')
            c.set(w,82+d,-40,'white_wool' if w else 'spruce_log')
    # Four broad cloth paddles trail each spar in the same rotational direction.
    for d in range(4,12):
        for w in range(1,5):
            c.set(d,82+w,-40,'white_wool')
            c.set(-d,82-w,-40,'white_wool')
            c.set(-w,82+d,-40,'white_wool')
            c.set(w,82-d,-40,'white_wool')
    c.set(0,82,-39,'stripped_oak_log[axis=z]')
    # Market awnings, farm boundary, storage, and seating.
    for x0 in (-19,12):
        for x in (x0,x0+5):
            for z in (-25,-21): c.fill(x,67,z,x,70,z,'spruce_fence')
        for x in range(x0-1,x0+7):
            for z in range(-26,-20): c.set(x,71,z,'red_wool' if x%2 else 'white_wool')
        for x in range(x0+1,x0+5): c.set(x,67,-24,'barrel')
        c.set(x0+2,70,-23,'lantern[hanging=true]')
    for x in range(-20,-8):
        for z in (-48,-37): c.set(x,67,z,'spruce_fence')
    for z in range(-48,-36):
        for x in (-20,-8): c.set(x,67,z,'spruce_fence')
    # Workshop yard: copper vessel, gantry crane, pipework and rail siding.
    for x in range(36,43):
        for z in range(12,19):
            if (x-39)**2+(z-15)**2<=10:
                for y in range(67,75): c.set(x,y,z,('copper_block','exposed_copper','weathered_copper')[y%3])
                c.set(x,75,z,'cut_copper_slab[type=bottom]')
    c.fill(47,67,16,47,83,16,'deepslate_brick_wall')
    c.fill(38,83,16,47,83,16,'copper_block')
    c.fill(39,78,16,39,82,16,'iron_chain[axis=y]')
    c.set(39,77,16,'lantern[hanging=true]')
    for x in range(31,50):
        c.set(x,67,10,'rail[shape=east_west]')
        if x%4==0: c.set(x,68,12,'redstone_lamp[lit=true]')
    c.entities.append((44.5,67.1,10.5,'minecraft:minecart'))
    for x in range(34,49): c.set(x,73,8,'exposed_cut_copper')
    for x in (39,46):
        c.set(x,92,-11 if x==39 else -10,'campfire[lit=true,signal_fire=true]')
    c.set(48,84,16,'lightning_rod[facing=up]')
    # Creative art walk: curved ribs, small gallery and a rainbow colonnade.
    colours=('red','orange','yellow','lime','cyan','blue','purple')
    for z in range(-9,10):
        y=69+int(22*math.sqrt(max(0,1-(z/10)**2)))
        for dy in range(2): c.set(-41,y+dy,z,'white_concrete')
        c.set(-40,y,z,colours[(z+9)*7//19]+'_stained_glass')
    for x in range(-52,-45):
        for z in range(14,23):
            c.set(x,66,z,'smooth_quartz')
            if x in (-52,-46) and z in (14,22): c.fill(x,67,z,x,73,z,'quartz_pillar')
            if x in (-52,-46) or z in (14,22): c.set(x,74,z,'smooth_quartz')
    for z in range(-24,-16):
        col=colours[(z+24)%7]
        for x in (-45,-36): c.fill(x,67,z,x,71,z,col+'_stained_glass')
        for x in range(-45,-35): c.set(x,72,z,col+'_stained_glass')
    for x,z,col in ((-34,15,'magenta'),(-31,20,'cyan'),(-45,27,'yellow')):
        c.set(x,67,z,'quartz_pillar'); c.set(x,68,z,col+'_glazed_terracotta[facing=north]')
        c.set(x,69,z,'end_rod[facing=up]')
    # Distinct paved aprons surrounding, but not covering, directory dais.
    for x in range(-52,53):
        for z in range(-52,53):
            route = 'survival' if -49<z<-25 and abs(x)<22 else 'modded' if 25<x<50 and abs(z)<20 else 'creative' if -50<x<-25 and abs(z)<25 else None
            if not route: continue
            h=height(x,z)
            if c.get(x,h+1,z) is not None: continue
            if route=='survival': mat='andesite' if (x*7+z*11)%9==0 else 'cobblestone'
            elif route=='modded': mat='cut_copper' if (x*7+z*11)%11==0 else 'deepslate_tiles' if (x+z)%4==0 else 'polished_deepslate'
            else: mat=(colours[(z+25)*7//50]+'_terracotta' if abs(z)<3 else 'smooth_quartz')
            c.set(x,h,z,mat)
    # Furnish the landmark interiors and articulate their street-facing elevations.
    for x in (-3,3):
        for y in range(75,78): c.set(x,y,-41,'glass_pane')
    for x in (-1,0,1):
        for y in range(67,71): c.set(x,y,-41,None)
    for x in (38,40,42,44,46):
        c.set(x,68,-10,'blast_furnace[facing=south]')
        c.set(x,69,-10,'smoker[facing=south]')
    for x,z in ((39,-4),(43,-4),(46,-4)):
        c.set(x,68,z,'anvil[facing=north]'); c.set(x,69,z,'lantern')
    for y in range(68,95):
        for dx,dz in ((-1,-1),(-1,1),(1,-1),(1,1)):
            c.set(-41+dx,y,dz,'quartz_pillar' if y%5 else 'smooth_quartz')
    for x in range(-48,-33):
        for z in range(-9,10):
            h=height(x,z)
            if c.get(x,h+1,z) is None:
                c.set(x,h,z, 'cyan_glazed_terracotta[facing=north]' if (x+z)%7==0 else 'smooth_quartz')
    for x,z,col in ((-46,-6,'magenta'),(-36,-6,'yellow'),(-46,6,'cyan'),(-36,6,'orange')):
        c.set(x,67,z,'quartz_pillar'); c.set(x,68,z,col+'_glazed_terracotta[facing=north]'); c.set(x,69,z,'end_rod[facing=up]')
    # Trees are bespoke crowns, spaced away from the three sightlines.
    def tree(x,z,wood,leaves,size):
        h=height(x,z); c.fill(x,h+1,z,x,h+size,z,wood)
        for y in range(h+size-4,h+size+2):
            rad=(max(1, (h+size+2-y)//2) if 'spruce' in wood else (3 if y<h+size else 2))
            for dx in range(-rad,rad+1):
                for dz in range(-rad,rad+1):
                    if abs(dx)+abs(dz)<=rad+1 and not (dx==0 and dz==0 and y<=h+size): c.set(x+dx,y,z+dz,leaves+'[persistent=true]')
    for x,z,wood,leaf,size in [(-25,-24,'oak_log','oak_leaves',7),(25,-24,'spruce_log','spruce_leaves',9),(-25,22,'birch_log','birch_leaves',7),(25,24,'oak_log','oak_leaves',8),(-45,21,'birch_log','birch_leaves',6),(40,25,'spruce_log','spruce_leaves',8),(3,45,'oak_log','oak_leaves',7),(-11,-50,'spruce_log','spruce_leaves',8),(-31,-25,'oak_log','oak_leaves',8),(-34,-20,'birch_log','birch_leaves',6),(31,-23,'spruce_log','spruce_leaves',10),(24,-31,'spruce_log','spruce_leaves',8),(35,-26,'spruce_log','spruce_leaves',7),(-31,25,'birch_log','birch_leaves',8),(-20,28,'oak_log','oak_leaves',7),(-27,32,'birch_log','birch_leaves',6),(30,25,'oak_log','oak_leaves',9),(21,31,'birch_log','birch_leaves',7),(35,30,'oak_log','oak_leaves',7),(-42,26,'birch_log','birch_leaves',7),(-47,28,'oak_log','oak_leaves',8),(43,30,'spruce_log','spruce_leaves',9),(38,35,'spruce_log','spruce_leaves',7),(-12,39,'oak_log','oak_leaves',8),(13,43,'birch_log','birch_leaves',7),(-20,45,'spruce_log','spruce_leaves',8),(-18,-49,'spruce_log','spruce_leaves',9),(-35,38,'oak_log','oak_leaves',8),(-23,36,'birch_log','birch_leaves',7),(-42,32,'oak_log','oak_leaves',7),(18,38,'birch_log','birch_leaves',8),(32,38,'spruce_log','spruce_leaves',9),(-16,23,'oak_log','oak_leaves',7),(15,27,'birch_log','birch_leaves',7)]: tree(x,z,wood,leaf,size)
    # A stone-lined spring flows downhill into one pond and over the eastern rim.
    for x in range(6,11):
        for z in range(6,11):
            c.set(x,69,z,'stone_bricks')
            c.set(x,70,z,'water[level=0]' if 7<=x<=9 and 7<=z<=9 else 'stone_bricks')
    c.set(8,72,8,'chiseled_stone_bricks'); c.set(8,73,8,'sea_lantern')
    channel=[(8,z) for z in range(10,26)] + [(x,25) for x in range(8,54)]
    for x,z in channel:
        h=height(x,z)
        for dx,dz in ((0,0),(-1,0),(1,0),(0,-1),(0,1)):
            c.set(x+dx,h-2,z+dz,'stone_bricks')
            c.set(x+dx,h-1,z+dz,'water[level=0]')
            c.set(x+dx,h,z+dz,None)
        # Low banks run parallel to the current.
        for dx,dz in (((-2,0),(2,0)) if x==8 else ((0,-2),(0,2))):
            c.set(x+dx,h,z+dz,'mossy_stone_bricks')
    for x in range(37,49):
        for z in range(20,31):
            if ((x-43)/6)**2+((z-25)/5)**2 <= 1:
                h=height(x,z); c.set(x,h-2,z,'clay'); c.set(x,h-1,z,'water[level=0]'); c.set(x,h,z,None)
    for x,z in ((40,24),(44,27),(46,23)): c.set(x,height(x,z),z,'lily_pad')
    for x,z in ((42,23),(45,26)): c.set(x,height(x,z)-1,z,'sea_pickle[pickles=3,waterlogged=true]')
    # Two broad falls retain an irregular rock lip and are fed at the pond outlet.
    for z in (23,24,25):
        for y in range(42,66): c.set(52,y,z,'light_blue_stained_glass' if (y+z)%4 else 'white_stained_glass')
        for x in range(47,52): c.set(x,65,z,'water[level=0]')
        c.set(52,65,z,'light_blue_stained_glass')
    for z in range(26,38):
        for x in range(42,45):
            h=height(x,z); c.set(x,h-2,z,'stone_bricks'); c.set(x,h-1,z,'water[level=0]'); c.set(x,h,z,None)
    for z in (35,36,37):
        for y in range(42,66): c.set(44,y,z,'light_blue_stained_glass' if (y+z)%4 else 'white_stained_glass')
    # Close the water channel at its brink; glass suggests a bounded cascade
    # without source blocks flowing indefinitely into the void.
    for x0,x1,z0,z1 in ((48,54,21,27),(40,46,33,39)):
        for x in range(x0,x1+1):
            for z in range(z0,z1+1):
                for y in range(62,68):
                    if c.get(x,y,z) == 'water[level=0]': c.set(x,y,z,'light_blue_stained_glass')
    for fx,fz in ((52,24),(44,36)):
        for dz in range(-2,3):
            c.set(fx,66,fz+dz,'mossy_cobblestone' if abs(dz)==2 else 'light_blue_stained_glass')
        for y in range(42,66):
            for dz in (-1,0,1): c.set(fx,y,fz+dz,'light_blue_stained_glass' if (y+dz)%4 else 'white_stained_glass')
        for dz in (-1,0,1): c.set(fx,41,fz+dz,'white_stained_glass')
    # Arched footbridge over the first reach.
    for x in range(5,12):
        y=height(8,19)+1+(1 if 7<=x<=9 else 0)
        for z in range(18,21): c.set(x,y,z,'spruce_planks')
        for z in (18,20): c.set(x,y+1,z,'spruce_fence')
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
    # Curving garden walk links the water, outer terraces and fourth-route lookout.
    for z in range(15,52):
        cx=round(3*math.sin((z-15)/9))
        for dx in range(-3,4):
            x=cx+dx; h=height(x,z)
            if c.get(x,h+1,z) is None:
                c.set(x,h,z,('stone_bricks' if abs(dx)==3 else 'gravel' if (x*3+z)%7==0 else 'dirt_path'))
    for z in (19,26,33,40,47):
        cx=round(3*math.sin((z-15)/9))
        for x in (cx-4,cx+4):
            h=height(x,z)
            c.set(x,h+1,z,'stone_brick_wall'); c.set(x,h+2,z,'spruce_fence'); c.set(x,h+3,z,'lantern')
    # Light beneath roofs and around the planted quarters.
    for x,z in ((38,-12),(46,-12),(38,2),(46,2),(-48,-10),(-34,-10),(-48,10),(-34,10)):
        c.set(x,76 if x<0 else 77,z,'lantern[hanging=true]')
    for x,z in ((-24,-19),(-32,-29),(-40,18),(-26,31),(24,-22),(32,-28),(28,30),(39,33),(-15,40),(15,43)):
        h=height(x,z)
        c.set(x,h+1,z,'cobblestone_wall'); c.set(x,h+2,z,'lantern')
    # Suspended chain links toward two satellite fragments.
    for x,z,dx,dz in ((-53,-33,-1,-1),(52,32,1,1)):
        for i in range(8): c.set(x+dx*i,64-i//3,z+dz*i,'iron_chain[axis=x]')
    # Low hedges mark the most exposed path edges without enclosing the horizon.
    for z in range(48,52):
        for x in (-5,5):
            h=height(x,z); c.set(x,h+1,z,'oak_leaves[persistent=true]')
    # Covered lights give the gardens a continuous warm wash after dark.
    for x in range(-52,53,7):
        for z in range(-52,53,7):
            xx=x+(3 if (z//7)%2 else 0)
            if math.hypot(xx,z)>radius(xx,z)-3 or math.hypot(xx,z)<14: continue
            h=height(xx,z); ground=c.get(xx,h,z)
            if ground in ('grass_block','moss_block','podzol','coarse_dirt','rooted_dirt') and c.get(xx,h+1,z) is None:
                c.set(xx,h,z,'shroomlight'); c.set(xx,h+1,z,'moss_carpet')
    # Small roof lanterns highlight the upper hall silhouette.
    for x in (-5,5):
        for z in (-5,5): c.set(x,94,z,'lantern[hanging=true]')
    # Raised, irregular garden beds give the outer terraces depth and seasonal colour.
    for gx,gz,rad in ((-39,34,5),(-27,39,5),(-17,28,4),(18,32,4),(30,40,5),(-42,7,4),(47,-22,4),(22,-36,4),(-34,45,4),(-24,23,4),(-14,44,4),(24,44,4),(35,18,4),(-49,-20,4)):
        for dx in range(-rad,rad+1):
            for dz in range(-rad,rad+1):
                d=math.hypot(dx,dz); x,z=gx+dx,gz+dz
                if d>rad + .6*math.sin(dx*2+dz): continue
                h=height(x,z); old=c.get(x,h,z)
                if old not in ('grass_block','moss_block','podzol','coarse_dirt','rooted_dirt') or c.get(x,h+1,z) is not None: continue
                raised = d<rad-1.5
                if raised:
                    c.set(x,h+1,z,'moss_block' if (dx+dz)%3 else 'rooted_dirt'); h+=1
                n=(dx*23+dz*41+gx*7)%13
                if n<3: c.set(x,h+1,z,('fern','short_grass','allium')[n])
                elif n==3: c.set(x,h+1,z,'poppy')
                elif n==4: c.set(x,h+1,z,'cornflower')
                elif n==5: c.set(x,h+1,z,'flowering_azalea')
                elif n==6: c.plant2(x,h+1,z,'tall_grass')
                elif n==7: c.set(x,h+1,z,'mossy_cobblestone')
    # Fourth route: level plot and a short bridge stub overlooking the horizon.
    for x in range(-8,9):
        for z in range(40,52): c.set(x,66,z,'coarse_dirt')
    for x in range(-3,4):
        for z in range(51,62): c.set(x,66,z,'spruce_planks')
    for z in range(52,62):
        for x in (-3,3): c.set(x,67,z,'spruce_fence')
    # Deep masonry and carved timber give the arrival hall a grounded frame.
    for x in (-10,10):
        for z in (-10,10):
            for dx in (0,1 if x<0 else -1):
                for dz in (0,1 if z<0 else -1):
                    c.fill(x+dx,71,z+dz,x+dx,72,z+dz,'stone_bricks')
                    c.fill(x+dx,73,z+dz,x+dx,80,z+dz,'stripped_spruce_log')
                    c.set(x+dx,81,z+dz,'chiseled_stone_bricks')
    for i in range(-9,10):
        if abs(i)<4: continue
        for v in (-10,10):
            c.set(i,71,v,'spruce_fence'); c.set(v,71,i,'spruce_fence')
    # Filled tier drums, fascia and curved raised corners.
    for hi,base in ((9,89),(5,96)):
        for x in range(-hi+2,hi-1):
            for z in range(-hi+2,hi-1):
                for y in range(base-3,base):
                    if max(abs(x),abs(z)) in (hi-2,hi-3):
                        c.set(x,y,z,'stripped_spruce_log' if (x+z)%5==0 else 'spruce_planks')
        for signx in (-1,1):
            for signz in (-1,1):
                c.set(signx*(hi+1),base+1,signz*(hi+1),'spruce_stairs[facing=north]')
                c.set(signx*hi,base+1,signz*hi,'dark_oak_planks')
    for x in range(-9,10):
        for z in range(-9,10):
            if x%4==0 or z%4==0: c.set(x,81,z,'spruce_log[axis=x]' if z%4==0 else 'spruce_log[axis=z]')
            elif (x%4==2 and z%4==2): c.set(x,81,z,'smooth_sandstone')
    for x in range(-9,10):
        for z in range(-9,10):
            d=math.hypot(x,z)
            c.set(x,70,z, 'chiseled_stone_bricks' if 3.5<d<4.5 else 'polished_andesite' if d<4 else 'stone_bricks' if (x//3+z//3)%7==0 else 'andesite')
    for i in range(5,10):
        for x,z in ((0,-i),(i,0),(-i,0),(0,i)): c.set(x,70,z,'polished_andesite')
    # Watchtower: masonry foot and enclosed timber ground floor, with openings.
    for x in range(8,17):
        for z in range(-45,-36):
            if x in (8,16) or z in (-45,-37):
                for y in range(67,77):
                    b='cobblestone' if y<70 else 'spruce_planks'
                    if (x in (8,16) and z in (-43,-40) or z in (-45,-37) and x in (10,14)) and 72<=y<=74: b='glass_pane'
                    if z==-37 and x in (11,12) and 70<=y<=72: b=None
                    c.set(x,y,z,b)
    for x,z,b in ((10,-43,'bookshelf'),(14,-43,'barrel'),(10,-40,'crafting_table'),(14,-40,'lantern')): c.set(x,71,z,b)
    # Foundry side walls and high, recessed arched glazing.
    for x in (36,48):
        for z in range(-13,4):
            for y in range(68,79):
                window = z in (-11,-10,-6,-5,-1,0) and 70<=y<=75 or z in (-10,-5,0) and y==76
                c.set(x,y,z,'tinted_glass' if window else 'deepslate_bricks')
    for x in range(37,48):
        for z in (-14,4):
            for y in range(69,77):
                window=(x in (38,39,41,42,44,45) and 70<=y<=75) or (x in (39,42,45) and y==76)
                c.set(x,y,z,'tinted_glass' if window else 'deepslate_bricks')
    for z in (-11,-6,-1):
        for y in range(70,76): c.set(37,y,z,'orange_stained_glass' if y%2 else 'magma_block')
    for x in range(37,48):
        if x%3==0: c.set(x,78,5,'deepslate_brick_stairs[facing=south]')
    for z in range(5,16): c.set(39,74,z,'exposed_cut_copper')
    # Windmill stone base, recessed windows and framing, with a furnished interior.
    for x in range(-5,6):
        for z in range(-51,-40):
            if x in (-5,5) or z in (-51,-41):
                for y in range(67,71): c.set(x,y,z,'cobblestone' if (x+y+z)%4 else 'mossy_cobblestone')
    for x in (-1,0,1):
        for y in range(67,71): c.set(x,y,-41,None)
    for x,z,b in ((-3,-48,'barrel'),(3,-48,'bookshelf'),(-3,-44,'crafting_table'),(3,-44,'lantern')): c.set(x,67,z,b)
    for d in range(4,12):
        for w in range(1,5):
            if d%3==0 or w==4:
                for x,y in ((d,82+w),(-d,82-w),(-w,82+d),(w,82-d)): c.set(x,y,-39,'spruce_fence')
    # The gallery has a masonry plinth, thicker arches and furnished display bays.
    for x in range(-49,-33):
        for z in range(-11,12):
            if x in (-49,-34) or z in (-11,11): c.set(x,66,z,'polished_andesite')
    for z in range(-9,10):
        y=69+int(22*math.sqrt(max(0,1-(z/10)**2)))
        for dx in (-1,0,1):
            for dy in range(3): c.set(-41+dx,y+dy,z,'white_concrete')
    for x,z,b in ((-47,-8,'bookshelf'),(-35,-8,'bookshelf'),(-47,8,'barrel'),(-35,8,'crafting_table')): c.set(x,67,z,b)
    for x in range(-51,-46):
        for z in (14,22):
            for y in range(67,74): c.set(x,y,z,'white_stained_glass' if x in (-50,-48) and 69<=y<=72 else 'smooth_quartz')
    for x in (-52,-46):
        for z in range(15,22):
            for y in range(67,74): c.set(x,y,z,'white_stained_glass' if z in (16,18,20) and 69<=y<=72 else 'smooth_quartz')
    for y in range(67,70): c.set(-46,y,18,None)
    c.set(-50,67,16,'bookshelf'); c.set(-49,67,20,'lantern')
    # Irregular cliff ribs, embedded mineral seams, and lit underside contours.
    for angle in range(0,360,13):
        a=math.radians(angle); rr=radius(math.cos(a)*55,math.sin(a)*55)-1
        x,z=round(rr*math.cos(a)),round(rr*math.sin(a))
        for dy in range(3,11):
            y=height(x,z)-dy
            for dx,dz in ((0,0),(1,0),(-1,0),(0,1),(0,-1)):
                if c.get(x+dx,y,z+dz) in ('stone','andesite','tuff','mossy_cobblestone'):
                    c.set(x+dx,y,z+dz,('tuff','andesite','mossy_cobblestone')[(angle//13+dy//3)%3])
        # Roots hang under the rim rather than over the walking surface.
        bottom=height(x,z)-max(11,int(11+29*max(0,1-math.hypot(x,z)/radius(x,z))**1.15+1.5*math.sin(x*.24)*math.cos(z*.19)))
        if angle%2==0:
            c.set(x,bottom-1,z,'hanging_roots')
    for x in range(-48,49,8):
        for z in range(-48,49,8):
            r=math.hypot(x,z)
            if r>52: continue
            bottom=height(x,z)-max(11,int(11+29*max(0,1-r/radius(x,z))**1.15+1.5*math.sin(x*.24)*math.cos(z*.19)))
            if c.get(x,bottom,z):
                c.set(x,bottom,z,'shroomlight')
                c.set(x,bottom-1,z,'lantern[hanging=true]')
    # Lanterns in tree crowns and at outer viewpoints illuminate the garden.
    for x,z in ((-25,-24),(25,-24),(-25,22),(25,24),(-45,21),(40,25),(3,45),(-31,-25),(31,-23),(-31,25),(30,25),(-42,32),(32,38),(-20,45)):
        h=height(x,z)
        c.set(x+2,h+4,z,'lantern[hanging=true]')
    for x,z in ((-53,-36),(55,-32),(-59,31),(57,37),(18,62)):
        for y in range(55,67):
            if c.get(x,y,z) and c.get(x,y+1,z) is None:
                c.set(x,y+1,z,'lantern'); break
    # A few timber shutters, flower boxes and cornice details relieve the tower.
    for x in (10,14):
        for z in (-46,-36):
            c.set(x,71,z,'spruce_trapdoor[facing=north,half=top,open=true]')
            c.set(x,72,z,'flower_pot')
    for z in (-43,-40):
        for x in (7,17): c.set(x,72,z,'spruce_trapdoor[facing=east,half=top,open=true]')
    for x in range(-5,6):
        for z in (-51,-41):
            if x not in (-5,5) and x%3==0:
                for y in (75,76,80,81): c.set(x,y,z,'glass_pane')
    # Subtle apron bands and planted islands break the broad paving.
    for x in range(-13,14):
        for z in range(-13,14):
            if max(abs(x),abs(z))>9 and c.get(x,70,z) in ('polished_andesite','chiseled_stone_bricks'):
                c.set(x,70,z,'stone_bricks' if max(abs(x),abs(z))%5==0 else 'andesite' if (x*7+z*3)%9==0 else 'polished_andesite')
    # Wider stone shoulders at the fall mouths, with a recessed catch shelf.
    for fx,fz in ((52,24),(44,36)):
        for dz in (-2,2):
            c.set(fx-1,65,fz+dz,'mossy_cobblestone')
            c.set(fx,64,fz+dz,'andesite')
        # Shelves are set into the cliff face; the front remains a free fall.
        for dz in (-2,-1,0,1,2):
            if c.get(fx-2,53,fz+dz): c.set(fx-2,53,fz+dz,'mossy_cobblestone')
        for y in range(43,65):
            for dz in (-1,0,1): c.set(fx,y,fz+dz,'light_blue_stained_glass')
        for dz in (-1,1): c.set(fx,42,fz+dz,'white_stained_glass')
        # A notched stone catch within the cascade interrupts the long drop.
        for dz in (-1,0,1): c.set(fx,53,fz+dz,'mossy_cobblestone' if dz else 'tuff')
    # A stepped upper mill body gives the silhouette a gentle taper.
    for y in range(77,87):
        for x in range(-5,6):
            for z in range(-51,-40):
                if x in (-5,5) or z in (-51,-41): c.set(x,y,z,None)
        half=4 if y<83 else 3
        for x in range(-half,half+1):
            for z in range(-46-half,-45+half):
                if abs(x)==half or z in (-46-half,-46+half):
                    b='spruce_log' if abs(x)==half and z in (-46-half,-46+half) or y in (77,82) else 'stripped_birch_log'
                    if (x==0 or z==-46) and y in (79,80,84,85): b='glass_pane'
                    c.set(x,y,z,b)
    # Perimeter lanterns follow the irregular shore, leaving the path edges free.
    for angle in range(8,360,18):
        a=math.radians(angle); rr=radius(math.cos(a)*55,math.sin(a)*55)-4
        x,z=round(rr*math.cos(a)),round(rr*math.sin(a)); h=height(x,z)
        if c.get(x,h+1,z) is None and c.get(x,h,z) in ('grass_block','moss_block','podzol','coarse_dirt','rooted_dirt'):
            c.set(x,h+1,z,'cobblestone_wall'); c.set(x,h+2,z,'lantern')
    finish.terrain(c, radius, height)
    finish.architecture(c, height)
    finish.falls(c)
    finish.terraces(c, radius, height)
    finish.caves(c, radius, height)
    return {
        'spawn': {'x':0.5,'y':71.0,'z':0.5,'yaw':180.0,'pitch':0.0},
        'directory_hooks': {
            'survival': {'block':[-3,70,-29], 'standing':[-3.5,69,-26.5]},
            'modded': {'block':[29,70,-3], 'standing':[26.5,69,-3.5]},
            'creative': {'block':[-29,70,3], 'standing':[-26.5,69,3.5]},
        },
        'fall_protection': {'required':True,'rescue_below_y':45,'destination':'spawn'},
        'region': {'min':[-72,10,-72],'max':[72,110,72]},
        'world': {'name':'lobby','biome':'minecraft:plains','gamerules':{'minecraft:advance_weather':'false'}},
    }
