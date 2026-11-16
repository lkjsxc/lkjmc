#!/usr/bin/env python3
"""Seeded 3D-noise floating islands, written directly as Anvil; no external assets."""
import argparse, collections, io, json, math, shutil, struct, zlib
from pathlib import Path
import nbtlib as n
import numpy as np
from scipy.ndimage import map_coordinates
from assemble import save_level

SEED=202611160817
PALETTE=['minecraft:air','minecraft:stone','minecraft:dirt','minecraft:grass_block[snowy=false]',
         'minecraft:oak_log[axis=y]','minecraft:oak_leaves[distance=1,persistent=true,waterlogged=false]']

def entry(state):
    name,_,props=state.partition('[');v={'Name':n.String(name)}
    if props:v['Properties']=n.Compound({k:n.String(v) for k,v in (p.split('=') for p in props[:-1].split(','))})
    return n.Compound(v)

def pack(a,bits):
    per=64//bits;words=np.zeros(math.ceil(len(a)/per),dtype=np.uint64)
    for i in range(per):
        values=np.asarray(a[i::per],dtype=np.uint64)
        words[:len(values)] |= values << np.uint64(i*bits)
    return n.LongArray(words.view(np.int64))

def write_world(output,template,blocks,origin):
    output.mkdir(parents=True)
    level=n.load(template/'level.dat');data=level.get('Data',level)
    data.pop('Player',None);data['LevelName']=n.String(output.name);save_level(level,output/'level.dat')
    gen=template/'data/minecraft/world_gen_settings.dat'
    if gen.exists():
        (output/'data/minecraft').mkdir(parents=True);shutil.copy2(gen,output/'data/minecraft/world_gen_settings.dat')
    ox,oy,oz=origin;sy,szz,sxx=blocks.shape;regions=collections.defaultdict(dict)
    for cz in range(oz//16,(oz+szz-1)//16+1):
        for cx in range(ox//16,(ox+sxx-1)//16+1):
            sections=[]
            for yy in range(-4,20):
                a=np.zeros((16,16,16),dtype=np.uint8)
                for y in range(max(yy*16,oy),min(yy*16+16,oy+sy)):
                    for z in range(max(cz*16,oz),min(cz*16+16,oz+szz)):
                        lo,hi=max(cx*16,ox),min(cx*16+16,ox+sxx)
                        a[y%16,z%16,lo-cx*16:hi-cx*16]=blocks[y-oy,z-oz,lo-ox:hi-ox]
                ids=np.unique(a);palette=n.List[n.Compound]([entry(PALETTE[v]) for v in ids]);lookup=np.zeros(len(PALETTE),dtype=np.uint8);lookup[ids]=np.arange(len(ids))
                states=n.Compound({'palette':palette})
                if len(ids)>1:states['data']=pack(lookup[a.reshape(-1)],max(4,(len(ids)-1).bit_length()))
                sections.append(n.Compound({'Y':n.Byte(yy),'block_states':states,'biomes':n.Compound({'palette':n.List[n.String]([n.String('minecraft:plains')])})}))
            root=n.File({'DataVersion':n.Int(2860),'Status':n.String('full'),'isLightOn':n.Byte(0),
                         'xPos':n.Int(cx),'yPos':n.Int(-4),'zPos':n.Int(cz),'LastUpdate':n.Long(0),'InhabitedTime':n.Long(0),
                         'sections':n.List[n.Compound](sections),'block_entities':n.List[n.Compound]([]),
                         'fluid_ticks':n.List[n.Compound]([]),'block_ticks':n.List[n.Compound]([])})
            raw=io.BytesIO();root.write(raw);payload=zlib.compress(raw.getvalue(),6)
            regions[cx//32,cz//32][cx%32+cz%32*32]=struct.pack('>I',len(payload)+1)+b'\x02'+payload
    region=output/'region';region.mkdir()
    for (rx,rz),chunks in sorted(regions.items()):
        header=bytearray(8192);body=bytearray()
        for idx,data in sorted(chunks.items()):
            sectors=math.ceil(len(data)/4096);header[idx*4:idx*4+4]=(2+len(body)//4096).to_bytes(3,'big')+bytes([sectors]);body.extend(data);body.extend(b'\0'*(sectors*4096-len(data)))
        (region/f'r.{rx}.{rz}.mca').write_bytes(header+body)

def main():
    p=argparse.ArgumentParser();p.add_argument('--template',type=Path,required=True);p.add_argument('--output',type=Path,required=True);a=p.parse_args()
    assert not a.output.exists()
    rng=np.random.default_rng(SEED)
    origin=(-64,24,-112);y,z,x=np.mgrid[24:144,-112:112,-64:192].astype(np.float32)
    def noise(scale):
        grid=rng.normal(size=(math.ceil(120/scale)+4,math.ceil(224/scale)+4,math.ceil(256/scale)+4)).astype(np.float32)
        return map_coordinates(grid,[(y-24)/scale+1,(z+112)/scale+1,(x+64)/scale+1],order=3,mode='nearest')
    turbulence=3.3*noise(13)+1.3*noise(5)
    density=np.full(x.shape,-1000,dtype=np.float32)
    # The first is the arrival island; the remaining seed-jittered centers span the view.
    centers=[(-20,114,0,33,31,31),(57,80,-18,26,24,24),(115,75,26,28,34,25),(105,94,-71,22,21,21),(164,88,-22,25,29,24)]
    for i,(cx,cy,cz,rx,ry,rz) in enumerate(centers):
        if i:cx+=int(rng.integers(-4,5));cz+=int(rng.integers(-4,5))
        radius=((x-cx)/rx)**2+((z-cz)/rz)**2+((y-cy)/ry)**2
        shape=np.minimum((1-radius)*12,cy-y+1.3*noise(19))
        density=np.maximum(density,shape+turbulence)
    solid=density>0;blocks=np.where(solid,1,0).astype(np.uint8)
    # Grass and two dirt layers on exposed upward-facing surfaces; stone below.
    top=np.max(np.where(solid,np.arange(120)[:,None,None],-1),axis=0)
    for zz,xx in np.argwhere(top>=0):
        yy=int(top[zz,xx]);blocks[yy,zz,xx]=3
        for below in (yy-1,yy-2):
            if below>=0 and blocks[below,zz,xx]:blocks[below,zz,xx]=2
    # Ask the pinned Paper rig to bake Minecraft's actual oak feature with explicit seeds.
    # This plan is removed from the served bundle after baking; no trees grow on production startup.
    native_trees=[]
    for cx,cy,cz,*_ in centers:
        for _ in range(2):
            tx=cx+int(rng.integers(-8,9));tz=cz+int(rng.integers(-8,9));iy=int(top[tz+112,tx+64])+1
            if iy>0:native_trees.append([tx,iy+24,tz,int(rng.integers(0,2**31-1))])
    # Select a clear near edge on the original island, with ground behind it for the return plate.
    candidates=[]
    for xx in range(4,31):
        for zz in range(-5,6):
            iy=int(top[zz+112,xx+64]);
            if iy<0:continue
            if all(blocks[iy+dy,zz+112,xx+64]==0 for dy in (1,2,3)):
                candidates.append((-xx,abs(zz),xx,iy,zz))
    _,_,xx,iy,zz=min(candidates)
    shot={'name':'isles-eye','x':xx+.5,'y':float(iy+24+1),'z':zz+.5,'yaw':-80,'pitch':18,'time':6000,'wait':25}
    write_world(a.output,a.template,blocks,origin)
    shots=a.output.parent/'isles-shots.json';shots.write_text(json.dumps([shot],indent=2)+'\n')
    (a.output.parent/'isles-generation.json').write_text(json.dumps({'seed':SEED,'native_trees':native_trees,'centers':centers,'blocks':int(np.count_nonzero(blocks)),'minimum_y':int(np.argwhere(solid)[:,0].min()+24),'arrival':shot},indent=2)+'\n')
    print(json.dumps({'world':str(a.output),'shots':str(shots),'shot':'isles-eye','seed':SEED}))

if __name__=='__main__':main()
