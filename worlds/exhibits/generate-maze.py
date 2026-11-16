#!/usr/bin/env python3
"""A seeded recursive-backtracker hedge maze; no downloaded pieces."""
import argparse, importlib.util, json, random
from collections import deque
from pathlib import Path
import numpy as np
p=argparse.ArgumentParser();p.add_argument('--template',type=Path,required=True);p.add_argument('--output',type=Path,required=True);a=p.parse_args()
assert not a.output.exists()
spec=importlib.util.spec_from_file_location('isles',Path(__file__).with_name('generate-isles.py'));m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)
SEED=202611160818;r=random.Random(SEED)
wall=np.ones((61,61),dtype=bool);wall[1,1]=False;stack=[(1,1)]
while stack:
 x,z=stack[-1];neighbors=[(x+dx,z+dz) for dx,dz in ((2,0),(-2,0),(0,2),(0,-2)) if 1<=x+dx<60 and 1<=z+dz<60 and wall[z+dz,x+dx]]
 if not neighbors:stack.pop();continue
 nx,nz=r.choice(neighbors);wall[(z+nz)//2,(x+nx)//2]=False;wall[nz,nx]=False;stack.append((nx,nz))
wall[0,1]=False
seen={(1,0)};q=deque(seen)
while q:
 x,z=q.popleft()
 for nx,nz in ((x+1,z),(x-1,z),(x,z+1),(x,z-1)):
  if 0<=nx<61 and 0<=nz<61 and not wall[nz,nx] and (nx,nz) not in seen:seen.add((nx,nz));q.append((nx,nz))
assert (31,31) in seen
blocks=np.zeros((16,96,96),dtype=np.uint8);blocks[0:4]=1;blocks[4]=3
for z,x in np.argwhere(wall):blocks[5:8,z+18,x+18]=5
m.PALETTE+=['minecraft:oak_fence[east=false,north=false,south=false,west=false,waterlogged=false]','minecraft:lantern[hanging=false,waterlogged=false]']
blocks[5:8,49,49]=6;blocks[8,49,49]=7
m.write_world(a.output,a.template,blocks,(-48,60,-48))
shot={'name':'maze-eye','x':-28.5,'y':65.,'z':-33.5,'yaw':0,'pitch':0,'time':6000,'wait':25}
(a.output.parent/'maze-shots.json').write_text(json.dumps([shot],indent=2)+'\n')
(a.output.parent/'maze-generation.json').write_text(json.dumps({'seed':SEED,'cells':900,'reachable_blocks':len(seen),'center_reachable':True,'minimum_y':60,'arrival':shot},indent=2)+'\n')
print(json.dumps({'world':str(a.output),'seed':SEED,'center_reachable':True}))
