"""Finishing details for the Crossing. Coordinates share the original layout."""
import math


def terrain(c, radius, height):
    # Long, irregular fins descend from the underside into the void.
    for cx,cz,angle in ((-28,-24,.3),(25,-18,1.1),(-20,28,2.3),(24,25,-.5)):
        for along in range(-12,13):
            x=cx+round(along*math.cos(angle)); z=cz+round(along*math.sin(angle))
            bottom=height(x,z)-int(11+29*max(0,1-math.hypot(x,z)/radius(x,z))**1.15)
            length=max(0,14-abs(along))
            for j in range(length):
                for w in range(-max(0,(length-j)//6),max(0,(length-j)//6)+1):
                    c.set(x+round(w*math.sin(angle)),bottom-j,z+round(w*math.cos(angle)), 'tuff' if j%4<2 else 'deepslate')
    for x in range(-5,6):
        for z in range(-5,6):
            d=math.hypot(x,z)
            if d>5: continue
            bottom=height(x,z)-int(11+29*max(0,1-math.hypot(x,z)/radius(x,z))**1.15)
            for j in range(max(0,int(16-2*d))):
                c.set(x,bottom-j,z,'deepslate' if j%3 else 'tuff')
    # Ledges, greenery and small illuminated recesses on exposed cliff faces.
    for angle in range(0,360,16):
        a=math.radians(angle); rr=radius(math.cos(a),math.sin(a))
        x,z=round((rr-1)*math.cos(a)),round((rr-1)*math.sin(a)); h=height(x,z)
        for side in range(-3,4):
            xx=x+round(-side*math.sin(a)); zz=z+round(side*math.cos(a))
            for out in (0,1,2):
                px=xx+round(out*math.cos(a)); pz=zz+round(out*math.sin(a))
                if c.get(px,h-6,pz): c.set(px,h-6,pz,'mossy_cobblestone' if (side+out)%3==0 else 'tuff')
            if side in (-2,2) and c.get(xx,h-6,zz): c.set(xx,h-5,zz,'azalea')
        for j in range(3,9):
            px=x+round(math.cos(a)); pz=z+round(math.sin(a))
            if not c.get(px,h-j,pz): c.set(px,h-j,pz,'hanging_roots')
    # Warm and cool light makes the underside legible after dark.
    for x in range(-36,37,12):
        for z in range(-36,37,12):
            r=math.hypot(x,z)
            if r>42: continue
            bottom=height(x,z)-int(11+29*max(0,1-r/radius(x,z))**1.15)
            c.set(x,bottom-1,z,'sea_lantern' if (x+z)%24 else 'shroomlight')


def architecture(c, height):
    # Replace the solid mill paddles with connected fence grids, edged with cloth.
    for x in range(-12,13):
        for y in range(70,95):
            for z in (-40,-39):
                if c.get(x,y,z) in ('white_wool','spruce_fence','spruce_log[axis=x]','spruce_log'):
                    c.set(x,y,z,None)
    for d in range(2,13):
        for w in range(0,5):
            for x,y in ((d,82+w),(-d,82-w),(-w,82+d),(w,82-d)):
                c.set(x,y,-38,'white_wool' if w==4 else 'spruce_fence')
    c.fill(0,82,-41,0,82,-37,'stripped_oak_log[axis=z]')
    # Contrasting fascia and a ridge on the foundry; small roof details on outbuildings.
    for x in range(33,52):
        for z in (-17,7): c.set(x,79,z,'cut_copper')
    for z in range(-17,8):
        for x in (33,51): c.set(x,79,z,'cut_copper')
    for x in range(34,51): c.set(x,82,-5,'cut_copper_slab[type=top]')
    for x,z in ((11,-43),(-49,18)):
        c.fill(x,74,z,x,79,z,'stone_bricks')
        c.set(x,80,z,'campfire[lit=true,signal_fire=false]')
    # A clear, coloured glass canopy between two thick arched ribs.
    colours=('red','orange','yellow','lime','cyan','blue','purple')
    for z in range(-9,10):
        y=69+int(22*math.sqrt(max(0,1-(z/10)**2)))
        for x in (-42,-41,-40,-39):
            for dy in (0,1): c.set(x,y+dy,z,'white_concrete')
        for x in range(-40,-34):
            c.set(x,y-1,z,colours[(z+9)*7//19]+'_stained_glass')
    # Hall eaves thicken towards the corner and sweep up across four blocks.
    for hi,base in ((13,82),(9,89),(5,96)):
        for signx in (-1,1):
            for signz in (-1,1):
                for k in range(5):
                    for across in (0,1):
                        y=base + (4-k)//2
                        c.set(signx*(hi+1-k),y,signz*(hi+across),'spruce_planks')
                        c.set(signx*(hi+across),y,signz*(hi+1-k),'spruce_planks')
        for i in range(-hi+2,hi-1,4):
            for x,z in ((i,-hi),(i,hi),(-hi,i),(hi,i)):
                c.set(x,base-1,z,'lantern[hanging=true]')
    # Small yard objects and edge lights supplement the existing beds and paths.
    for x,z in ((18,-34),(20,-34),(33,9),(35,9),(-50,25),(-48,25)):
        h=height(x,z); c.set(x,h+1,z,'barrel' if x%2 else 'composter')
    for x,z in ((21,-35),(34,10),(-49,26)):
        h=height(x,z); c.set(x,h+1,z,'flower_pot'); c.set(x,h+2,z,'lantern')
    for x,z in ((-59,-36),(58,-32),(-62,31),(58,37),(18,62)):
        for dx,dz in ((2,0),(-2,0),(0,2),(0,-2)):
            for y in range(55,65):
                if c.get(x+dx,y,z+dz) in ('grass_block','dirt') and not c.get(x+dx,y+1,z+dz):
                    c.set(x+dx,y+1,z+dz,'lantern'); break
    for x in range(-49,50,7):
        for z in range(-49,50,7):
            if math.hypot(x,z)>54: continue
            h=height(x,z)
            if c.get(x,h,z) in ('grass_block','moss_block','podzol','coarse_dirt','rooted_dirt') and c.get(x,h+1,z) is None:
                c.set(x,h,z,'shroomlight'); c.set(x,h+1,z,'moss_carpet')


def falls(c):
    for fx,fz in ((52,24),(44,36)):
        # Clear old vertical curtains, retaining the surrounding rock.
        for y in range(40,67):
            for dz in range(-2,3):
                if c.get(fx,y,fz+dz) in ('light_blue_stained_glass','white_stained_glass'):
                    c.set(fx,y,fz+dz,None)
        for dz in range(-2,3):
            c.set(fx-1,65,fz+dz,'mossy_stone_bricks' if abs(dz)==2 else 'light_blue_stained_glass')
            c.set(fx,64,fz+dz,'stone_bricks' if abs(dz)==2 else 'light_blue_stained_glass')
        for dz in range(-2,3):
            for dx in range(-2,2):
                if c.get(fx+dx,53,fz+dz): c.set(fx+dx,53,fz+dz,'mossy_cobblestone' if abs(dz)==2 or dx==-2 else 'light_blue_stained_glass')
        for dz in (-1,0,1):
            for y in range(54,65): c.set(fx,y,fz+dz,'white_stained_glass' if (y+dz)%5==0 else 'light_blue_stained_glass')
            for y in range(43+abs(dz)*4,54):
                c.set(fx,y,fz+dz,'white_stained_glass' if (y+dz)%4==0 else 'light_blue_stained_glass')


def terraces(c, radius, height):
    # Two small stepped overlooks are continuous with the rim for a return route.
    for angle in (140, 230):
        a=math.radians(angle); ux,uz=math.cos(a),math.sin(a)
        rr=radius(ux,uz)
        h=height(round((rr-5)*ux),round((rr-5)*uz))
        for along in range(-5,7):
            top=h-max(0,(along+1)//2)
            for side in range(-3,4):
                x=round((rr+along)*ux-side*uz); z=round((rr+along)*uz+side*ux)
                for y in range(top+1,h+4): c.set(x,y,z,None)
                for y in range(top-3,top+1):
                    c.set(x,y,z, 'grass_block' if y==top else 'dirt' if y==top-1 else 'stone')


def caves(c, radius, height):
    # Recesses remain below the rim's overhang and contain their own light.
    for angle in (35, 110, 275):
        a=math.radians(angle); ux,uz=math.cos(a),math.sin(a)
        rr=radius(ux,uz); h=height(round((rr-2)*ux),round((rr-2)*uz))
        for inward in range(1,5):
            for side in range(-2,3):
                for dy in range(7,11):
                    if abs(side)==2 and dy in (7,10): continue
                    x=round((rr-inward)*ux-side*uz); z=round((rr-inward)*uz+side*ux)
                    c.set(x,h-dy,z,None)
        x=round((rr-5)*ux); z=round((rr-5)*uz)
        c.set(x,h-9,z,'shroomlight')
