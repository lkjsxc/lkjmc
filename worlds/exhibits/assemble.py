#!/usr/bin/env python3
"""Crop existing Anvil payloads without decoding/re-encoding any retained chunk."""
import argparse, gzip, hashlib, io, json, math, shutil, struct
from pathlib import Path

COPY = [
 ('pass31','三十一回目の地形','道具を替える前。ここで一度作り直しました。'),
 ('pass59','滝・塔・崖・夜','五十九回目。この四つを直すよう言われた版です。'),
 ('mesh','3Dモデルの城','配布されている城の3Dモデルをブロックに変換。細部が平たいままです。'),
 ('sdf','数式の塔','形を数式で組んだ塔。窓も内装もありません。'),
 ('cliff','借りてきた崖','Tectonic が作った崖を切り取って貼ったもの。継ぎ目が見えます。'),
 ('trees','巨木の試作','人が作ったバオバブと、計算で生やした82ブロックの樫。')]


def crop(src, dst, arrival):
    """Retain 150 walking blocks + 12 render chunks; preserve payload and timestamps."""
    dst.mkdir(parents=True, exist_ok=True)
    lo_x, hi_x = math.floor((arrival['x']-342)/16), math.floor((arrival['x']+342)/16)
    lo_z, hi_z = math.floor((arrival['z']-342)/16), math.floor((arrival['z']+342)/16)
    count = 0
    digest = hashlib.sha256()
    for path in sorted(src.glob('r.*.*.mca')):
        _, rx, rz, _ = path.name.split('.')
        rx, rz = int(rx), int(rz)
        raw = path.read_bytes(); header = bytearray(8192); payload = bytearray()
        for i in range(1024):
            cx, cz = rx*32+i%32, rz*32+i//32
            offset = int.from_bytes(raw[i*4:i*4+3], 'big')*4096
            if not offset or not (lo_x <= cx <= hi_x and lo_z <= cz <= hi_z): continue
            length = int.from_bytes(raw[offset:offset+4], 'big')+4
            sectors = (length+4095)//4096
            data = raw[offset:offset+sectors*4096]
            assert len(data) == sectors*4096 and sectors <= 255
            header[i*4:i*4+4] = (2+len(payload)//4096).to_bytes(3,'big')+bytes([sectors])
            header[4096+i*4:4100+i*4] = raw[4096+i*4:4100+i*4]
            payload.extend(data); count += 1
            digest.update(struct.pack('>ii',cx,cz)+raw[offset:offset+length])
        if payload: (dst/path.name).write_bytes(header+payload)
    return {'chunks':count, 'payload_sha256':digest.hexdigest(), 'chunk_bounds':[lo_x,hi_x,lo_z,hi_z]}


def save_level(level,path):
    raw=io.BytesIO();level.write(raw)
    path.write_bytes(gzip.compress(raw.getvalue(),mtime=0))

def prepare_exhibit(key,title,line,s,out):
    from anvil import Reader, region_dir
    import nbtlib as n
    world=Path(s['world']).resolve(); shots=json.loads(Path(s['shots']).read_text())
    shot=next(x for x in shots if x['name']==s['shot']); reader=Reader(world)
    x,z=math.floor(shot['x']),math.floor(shot['z'])
    # Ground the camera on the existing standable surface nearest its recorded altitude.
    def ground_at(x,z,near):
        candidates=[]
        for y in range(max(-63,math.floor(near)-12), min(318,math.ceil(near)+6)):
            base=reader.block(x,y,z).split('[',1)[0]
            if base in ('minecraft:air','minecraft:cave_air','minecraft:void_air','minecraft:water','minecraft:lava','minecraft:grass') or any(t in base for t in ('leaves','vine','short_grass','tall_grass','fern','flower','lantern','chain')): continue
            if all(reader.block(x,yy,z).split('[',1)[0] in ('minecraft:air','minecraft:cave_air','minecraft:void_air','minecraft:grass','minecraft:short_grass','minecraft:tall_grass','minecraft:fern','minecraft:large_fern') for yy in (y+1,y+2)):
                candidates.append(y)
        return min(candidates,key=lambda y:abs(y+1-near)) if candidates else None
    floors=[ground_at(xx,zz,shot['y']) for xx in {math.floor(shot['x']-.3),math.floor(shot['x']+.3)} for zz in {math.floor(shot['z']-.3),math.floor(shot['z']+.3)}]
    floor=max((y for y in floors if y is not None),default=None)
    assert floor is not None,(key,'arrival is not standable')
    arrival=[shot['x'],float(floor+1),shot['z'],shot['yaw'],shot['pitch']]
    yaw=math.radians(shot['yaw']); bx=round(shot['x']+3*math.sin(yaw)-.5); bz=round(shot['z']-3*math.cos(yaw)-.5)
    candidates=[]
    for dx in range(-6,7):
        for dz in range(-6,7):
            px,pz=bx+dx,bz+dz
            if (px+.5-shot['x'])**2+(pz+.5-shot['z'])**2>36: continue
            if (px==x and pz==z) or abs(px-x)+abs(pz-z)<2: continue
            py=ground_at(px,pz,arrival[1])
            if py is None or abs(py-floor)>6: continue
            # Choose a clear neighboring supported sign, preserving arrival ground.
            for sx,sz in ((px+1,pz),(px-1,pz),(px,pz+1),(px,pz-1)):
                if sx==x and sz==z:continue
                if reader.block(sx,py,sz).split('[',1)[0] in ('minecraft:air','minecraft:water','minecraft:lava'):continue
                if not reader.block(sx,py+1,sz).endswith(':air'):continue
                candidates.append(((px-bx)**2+(pz-bz)**2,abs(py-floor),px,py,pz,sx,sz));break
    assert candidates,(key,'no return position within six')
    _,_,px,py,pz,sx,sz=min(candidates)
    dest=out/('exhibit_'+key); dest.mkdir()
    shutil.copy2(world/'level.dat',dest/'level.dat')
    if (world/'data/minecraft/world_gen_settings.dat').exists():
        (dest/'data/minecraft').mkdir(parents=True)
        shutil.copy2(world/'data/minecraft/world_gen_settings.dat',dest/'data/minecraft/world_gen_settings.dat')
    relative=region_dir(world).relative_to(world)
    receipt=crop(region_dir(world),dest/relative,shot)
    level=n.load(dest/'level.dat'); data=level.get('Data',level)
    data.pop('Player',None); data['LevelName']=n.String('exhibit_'+key)
    # New native world UUID will be allocated by Paper; no source player/session data.
    save_level(level,dest/'level.dat')
    extra={}
    if key=='trees':
        for ox,oz in ((px-2,pz),(px,pz+2),(px,pz-2)):
            oy=ground_at(ox,oz,py+1)
            if oy is not None and abs(oy-py)<=1 and reader.block(ox+1,oy+1,oz).endswith(':air') and reader.block(ox+1,oy,oz).split('[',1)[0] not in ('minecraft:air','minecraft:water','minecraft:lava'):
                extra['oak_plate']=[ox,oy+1,oz];break
        assert extra,(key,'no oak plate surface')
    config={'title':title,'line':line,'arrival':arrival,'return':[px,py+1,pz], 'return_sign':[sx,py+1,sz], 'time':shot.get('time',6000),'minimum_y':-63,**extra}
    receipt={'source':str(world),'shot':shot,'grounded_arrival':arrival,'return':[px,py+1,pz],**receipt}
    return config,receipt

def main():
    ap=argparse.ArgumentParser(); ap.add_argument('--sources',type=Path,required=True)
    ap.add_argument('--output',type=Path,required=True); a=ap.parse_args()
    from anvil import Reader, region_dir
    import nbtlib as n
    specs=json.loads(a.sources.read_text()); out=a.output.resolve()
    assert not out.exists(), 'Use a new output directory'
    out.mkdir(parents=True)
    config={'exhibits':{},'hall':{'half':21,'arrival':[0.5,65.0,7.5,180.0,0.0]}}
    receipts={}
    for key,title,line in COPY+[('oak','','')]:
        config['exhibits'][key],receipts[key]=prepare_exhibit(key,title,line,specs[key],out)
    # Empty default world; the pinned plugin's void generator builds its enclosed hall.
    (out/'world').mkdir()
    level=n.load(out/'exhibit_pass31/level.dat');data=level.get('Data',level)
    data['LevelName']=n.String('world');data['SpawnX']=n.Int(0);data['SpawnY']=n.Int(65);data['SpawnZ']=n.Int(7)
    save_level(level,out/'world/level.dat')
    if (out/'exhibit_pass31/data/minecraft/world_gen_settings.dat').exists():
        (out/'world/dimensions/minecraft/overworld/data/minecraft').mkdir(parents=True)
        shutil.copy2(out/'exhibit_pass31/data/minecraft/world_gen_settings.dat',out/'world/dimensions/minecraft/overworld/data/minecraft/world_gen_settings.dat')
    (out/'plugins/FailedAttempts').mkdir(parents=True)
    (out/'plugins/FailedAttempts/config.yml').write_text(json.dumps(config,ensure_ascii=False,indent=2)+'\n')
    (out/'server.properties').write_text('level-name=world\nlevel-type=minecraft\\:flat\ngenerator-settings={"layers":[{"block":"minecraft:air","height":1}],"biome":"minecraft:plains","features":false,"lakes":false,"structure_overrides":[]}\ngenerate-structures=false\ngamemode=adventure\nforce-gamemode=true\ndifficulty=peaceful\npvp=false\nallow-flight=true\nallow-nether=false\nwhite-list=false\nspawn-protection=0\nview-distance=12\nsimulation-distance=3\nmax-players=20\n')
    (out/'bukkit.yml').write_text('settings:\n  allow-end: false\nworlds:\n  world:\n    generator: FailedAttempts\n')
    (out/'user_jvm_args.txt').write_text('-Xms512M\n-Xmx2G\n-XX:+UseG1GC\n-XX:ActiveProcessorCount=2\n')
    (out.parent/(out.name+'-receipt.json')).write_text(json.dumps(receipts,ensure_ascii=False,indent=2)+'\n')
    print(json.dumps({'output':str(out),'exhibits':len(COPY),'chunks':sum(v['chunks'] for v in receipts.values()),'bytes':sum(p.stat().st_size for p in out.rglob('*') if p.is_file())}))

if __name__=='__main__':main()
