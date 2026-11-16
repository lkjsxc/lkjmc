#!/usr/bin/env python3
"""Rebuild historical commits only in new worktrees; read the finished trial checkout."""
import argparse,json,shutil,subprocess,sys
from pathlib import Path
p=argparse.ArgumentParser();p.add_argument('--trials',type=Path,required=True);p.add_argument('--output',type=Path,required=True);a=p.parse_args()
repo=Path(__file__).resolve().parents[2];a.output=a.output.resolve();a.output.mkdir(parents=True,exist_ok=True);a.trials=a.trials.resolve()
spec={}
for key,commit in [('pass31','d68cbfd'),('pass59','0986a56')]:
 src=a.output/('src-'+key)
 if not src.exists():subprocess.run(['git','-C',str(repo),'worktree','add','--detach',str(src),commit],check=True)
 assert subprocess.check_output(['git','-C',str(src),'rev-parse','HEAD']).decode().startswith(commit)
 local=src/'.local'; (local/'landscape/private-tmp').mkdir(parents=True,exist_ok=True)
 shutil.copytree(a.trials/'.local/landscape/worldpainter',local/'landscape/worldpainter',dirs_exist_ok=True)
 if key=='pass59':
  shutil.copytree(a.trials/'.local/landscape-trials/minecraft-citygen/src',local/'landscape-trials/minecraft-citygen/src',dirs_exist_ok=True)
  shutil.copytree(a.trials/'.local/landscape/trials/citygen-schems',local/'landscape/trials/citygen-schems',dirs_exist_ok=True)
 subprocess.run([sys.executable,str(src/'worlds/lobby/landscape/build.py')],check=True)
 spec[key]={'world':str(local/'landscape/world'),'shots':str(src/'worlds/lobby/landscape/shots.json'),'shot':'arrival'}
trial=a.trials/'.local/landscape/trials'
for key,stem,shot in [('mesh','mesh','mesh-eye'),('sdf','sdf','sdf-eye'),('cliff','tectonic','tectonic-eye'),('trees','human','human-eye'),('oak','eztree','eztree-eye')]:
 spec[key]={'world':str(trial/(stem+'-world')),'shots':str(trial/(stem+'-shots.json')),'shot':shot}
(a.output/'sources.json').write_text(json.dumps(spec,indent=2)+'\n')
print(a.output/'sources.json')
