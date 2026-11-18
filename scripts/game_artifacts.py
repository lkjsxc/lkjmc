#!/usr/bin/env python3
"""Fetch pinned, hash-checked compatibility candidates into the local-only test rig."""
import argparse,hashlib,json,urllib.request
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
TARGET=ROOT/'.local'/'artifacts'
EXTRA={
 'worldedit':('https://cdn.modrinth.com/data/1u6JkXh5/versions/F5ea2ov3/worldedit-bukkit-7.4.5.jar','sha512','a383492fac6bfb4d43a257dfa7b5fc076aae503a71151b463de4fe80e6f3d5fc11209eaf4097baa115f3febf0adc40ca0a1ecda227b8439b429d0a4ba3a63a4f'),
 'worldguard':('https://cdn.modrinth.com/data/DKY9btbd/versions/TtfwTyi6/worldguard-bukkit-7.0.19.jar','sha512','e9ad7ad53c93a07a7d5c3af3d844a677abbe894de4d7ff69fc03397daae5e8532217d57de23a3cddbe0d94ae81ee7acde6c78384b9596aa1eb3001bb37087d41')
}
def main():
 parser=argparse.ArgumentParser();parser.add_argument('--offline',action='store_true');parser.add_argument('--ambassador',action='store_true',help='Include the pinned optional Forge 1.13–1.20.1 proxy plugin');args=parser.parse_args()
 TARGET.mkdir(parents=True,exist_ok=True)
 versions=json.loads((ROOT/'ops/component-candidates.json').read_text())
 artifacts={key:(versions[key]['url'],'sha256',versions[key]['sha256']) for key in ['paper','velocity','floodgate','geyser','viaversion','viabackwards']}
 if args.ambassador:
  pin=versions['ambassador'];artifacts['ambassador']=(pin['url'],'sha256',pin['sha256'])
 artifacts.update(EXTRA)
 for name,(url,algorithm,expected) in artifacts.items():
  file=TARGET/(name+'.jar')
  if file.exists() and hashlib.new(algorithm,file.read_bytes()).hexdigest()==expected:continue
  if args.offline:raise RuntimeError('Pinned artifact is absent or differs: '+name)
  request=urllib.request.Request(url,headers={'User-Agent':'lkjmc/0.1 (https://lkjmc.lkjsxc.com)'})
  with urllib.request.urlopen(request,timeout=90) as response:data=response.read()
  if hashlib.new(algorithm,data).hexdigest()!=expected:raise RuntimeError('Artifact checksum mismatch: '+name)
  temporary=file.with_suffix('.part');temporary.write_bytes(data);temporary.replace(file)
  print(name+': verified '+str(len(data))+' bytes')
if __name__=='__main__':main()
