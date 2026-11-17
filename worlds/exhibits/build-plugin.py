#!/usr/bin/env python3
"""Compile against the pinned Paper API; deterministic JAR, no server implementation bundled."""
import argparse, hashlib, json, subprocess, tempfile, zipfile
from pathlib import Path
p=argparse.ArgumentParser(); p.add_argument('--jdk',type=Path,required=True); p.add_argument('--libraries',type=Path,required=True); p.add_argument('--output',type=Path,required=True); a=p.parse_args()
here=Path(__file__).resolve().parent
lock={r['file']:r['sha256'] for r in json.loads((here/'compile-sha256.json').read_text())}
for name,digest in lock.items():
 assert hashlib.sha256((a.libraries/name).read_bytes()).hexdigest()==digest,name
with tempfile.TemporaryDirectory() as tmp:
 subprocess.run([str(a.jdk/'bin/javac'),'-encoding','UTF-8','--release','25','-cp',':'.join(str(a.libraries/x) for x in lock),'-d',tmp,*[str(f) for f in sorted(here.glob('*.java'))]],check=True)
 a.output.parent.mkdir(parents=True,exist_ok=True)
 with zipfile.ZipFile(a.output,'w',zipfile.ZIP_DEFLATED) as z:
  for path,name in [(here/'plugin.yml','plugin.yml')]+[(f,str(f.relative_to(tmp))) for f in sorted(Path(tmp).rglob('*.class'))]:
   info=zipfile.ZipInfo(name,(2026,11,16,0,0,0)); info.compress_type=zipfile.ZIP_DEFLATED; info.external_attr=0o644<<16; z.writestr(info,path.read_bytes())
print(hashlib.sha256(a.output.read_bytes()).hexdigest(),a.output)
