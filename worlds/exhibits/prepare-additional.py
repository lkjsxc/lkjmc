#!/usr/bin/env python3
"""Rebuild extra historical worlds in our worktrees; all source checkouts are read only."""
import argparse, json, shutil, subprocess, sys, time
from pathlib import Path
p=argparse.ArgumentParser();p.add_argument('--landscape',type=Path,required=True);p.add_argument('--trials',type=Path,required=True);p.add_argument('--output',type=Path,required=True);p.add_argument('--template',type=Path,required=True);a=p.parse_args()
repo=Path(__file__).resolve().parents[2];out=a.output.resolve();out.mkdir(parents=True,exist_ok=True);specs={};measurements={}
for key,requested,fallback in [('proto','136c967','fa8a1e9'),('last','595ea6a',None)]:
    commit=requested
    if subprocess.run(['git','-C',str(repo),'cat-file','-e',commit+':worlds/lobby/landscape/build.py'],capture_output=True).returncode:
        assert fallback is not None;commit=fallback
    src=out/('src-'+key)
    if not src.exists():subprocess.run(['git','-C',str(repo),'worktree','add','--detach',str(src),commit],check=True)
    exact=subprocess.check_output(['git','-C',str(src),'rev-parse','HEAD']).decode().strip();assert exact.startswith(commit)
    local=src/'.local';(local/'landscape/private-tmp').mkdir(parents=True,exist_ok=True)
    shutil.copytree(a.trials/'.local/landscape/worldpainter',local/'landscape/worldpainter',dirs_exist_ok=True)
    if key=='last':
        shutil.copytree(a.trials/'.local/landscape-trials/minecraft-citygen/src',local/'landscape-trials/minecraft-citygen/src',dirs_exist_ok=True)
        shutil.copytree(a.trials/'.local/landscape/trials/citygen-schems',local/'landscape/trials/citygen-schems',dirs_exist_ok=True)
    start=time.monotonic()
    with (out/(key+'-build.log')).open('w') as f:subprocess.run([sys.executable,str(src/'worlds/lobby/landscape/build.py')],stdout=f,stderr=subprocess.STDOUT,check=True,timeout=1500)
    specs[key]={'world':str(local/'landscape/world'),'shots':str(src/'worlds/lobby/landscape/shots.json'),'shot':'arrival','commit':exact}
    measurements[key]={'seconds':round(time.monotonic()-start,1),'requested':requested,'commit':exact}
trial=a.trials.resolve()/'.local/landscape/trials';land=a.landscape.resolve()/'.local/landscape/trials'
specs['forest']={'world':str(trial/'human-world'),'shots':str(trial/'human-forest-shots.json'),'shot':'human-forest-east-eye'}
specs['town']={'world':str(land/'placement-world'),'shots':str(land/'placement-shots.json'),'shot':'citygen-terrace-arrival'}
# mill has only an airborne picture at y128.6 above ground59. No supporting blocks may be added.
for key in ('isles','maze'):
    world=out/(key+'-world');start=time.monotonic()
    subprocess.run([sys.executable,str(Path(__file__).with_name('generate-'+key+'.py')),'--template',str(a.template.resolve()),'--output',str(world)],check=True,timeout=1500)
    receipt=json.loads((out/(key+'-generation.json')).read_text())
    specs[key]={'world':str(world),'shots':str(out/(key+'-shots.json')),'shot':key+'-eye','minimum_y':receipt['minimum_y'],'seed':receipt['seed']}
    if key=='isles':specs[key]['native_trees']=receipt['native_trees']
    measurements[key]={'seconds':round(time.monotonic()-start,1),'seed':receipt['seed']}
(out/'additional-sources.json').write_text(json.dumps(specs,ensure_ascii=False,indent=2)+'\n');(out/'additional-source-receipt.json').write_text(json.dumps(measurements,indent=2)+'\n');print(out/'additional-sources.json')
