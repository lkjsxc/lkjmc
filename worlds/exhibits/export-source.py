#!/usr/bin/env python3
"""Export a clean stopped native Paper gallery for an overlay import, excluding client state."""
import argparse, hashlib, json, shutil, re
from pathlib import Path
p=argparse.ArgumentParser();p.add_argument('--rig',type=Path,required=True);p.add_argument('--output',type=Path,required=True);p.add_argument('--legacy-base',type=Path);a=p.parse_args()
assert not a.output.exists();log=(a.rig/'console.log').read_text()
c=json.loads((a.rig/'plugins/FailedAttempts/config.yml').read_text())
visible=6+len(c['hall'].get('south',[]));audits=re.findall(r'AUDIT worlds=(\d+) plates=(\d+) unsafe=(\d+) hall_min_block_light=(\d+)',log)
assert 'All dimensions are saved' in log and 'Gallery failed closed' not in log and audits
worlds,plates,unsafe,light=map(int,audits[-1]);assert worlds==len(c['exhibits']) and plates==visible+worlds+1 and unsafe==0 and light>=8
# A running rig's session lock must not be held. Checking it does not change world data.
import fcntl
with (a.rig/'world/session.lock').open('r+b') as lock:
    fcntl.lockf(lock,fcntl.LOCK_EX|fcntl.LOCK_NB)
    if a.legacy_base:
        shutil.copytree(a.legacy_base,a.output)
        from assemble import crop
        import json
        c=json.loads((a.rig/'plugins/FailedAttempts/config.yml').read_text())
        # Only the new isles need the native feature bake; every historical world stays byte-identical.
        target=a.output/'exhibit_isles'
        from anvil import region_dir
        destination=region_dir(target);shutil.rmtree(destination)
        arrival=c['exhibits']['isles']['arrival']
        crop(a.rig/'world/dimensions/minecraft/exhibit_isles/region',destination,{'x':arrival[0],'z':arrival[2]})
    else:
        a.output.mkdir(parents=True)
    ignore=shutil.ignore_patterns('session.lock','uid.dat','playerdata','players','advancements','stats','old_worlds','*.dat_old','paper-world.yml')
    if not a.legacy_base:shutil.copytree(a.rig/'world',a.output/'world',ignore=ignore)
for name in ('server.properties','bukkit.yml','user_jvm_args.txt'):shutil.copy2((a.legacy_base or a.rig)/name,a.output/name)
(a.output/'plugins/FailedAttempts').mkdir(parents=True,exist_ok=True)
c=json.loads((a.rig/'plugins/FailedAttempts/config.yml').read_text());c.pop('generation',None)
(a.output/'plugins/FailedAttempts/config.yml').write_text(json.dumps(c,ensure_ascii=False,indent=2)+'\n')
shutil.copy2(a.rig/'plugins/FailedAttempts.jar',a.output/'plugins/FailedAttempts.jar')
# Do not ship the loopback rig's networking; source properties retain only assembly policy.
from assemble import COPY
properties=(a.output/'server.properties').read_text().splitlines();rigkeys=('server-ip=','server-port=','online-mode=','enable-rcon=','rcon.')
(a.output/'server.properties').write_text('\n'.join(x for x in properties if not x.startswith(rigkeys))+'\n')
files={str(p.relative_to(a.output)):hashlib.sha256(p.read_bytes()).hexdigest() for p in sorted(a.output.rglob('*')) if p.is_file()}
receipt={'layout':'legacy never-started overlay' if a.legacy_base else 'Paper26.2 native consolidated dimensions','exhibits':len(COPY)+len(c['hall'].get('south',[])),'dimensions':len(c['exhibits']),'hall':c['hall'],'generation_removed':True,'files':files,'bytes':sum(p.stat().st_size for p in a.output.rglob('*') if p.is_file())}
(a.output.parent/(a.output.name+'-export.json')).write_text(json.dumps(receipt,ensure_ascii=False,indent=2)+'\n');print(json.dumps({k:v for k,v in receipt.items() if k!='files'},ensure_ascii=False))
