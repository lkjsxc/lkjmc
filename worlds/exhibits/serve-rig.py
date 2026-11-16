#!/usr/bin/env python3
"""Disposable loopback-only Paper rig with a private local console socket."""
import argparse, os, socket, subprocess, threading
from pathlib import Path
p=argparse.ArgumentParser();p.add_argument('--jdk',type=Path,required=True);p.add_argument('--server',type=Path,required=True);a=p.parse_args()
a.server=a.server.resolve(); sock=a.server/'console.sock'
assert 'server-ip=127.0.0.1' in (a.server/'server.properties').read_text()
if sock.exists():sock.unlink()
os.umask(0o077)
with (a.server/'console.log').open('w') as log:
 proc=subprocess.Popen([str(a.jdk/'bin/java'),'-Xms512M','-Xmx2G','-XX:ActiveProcessorCount=2','-Dpaper.disableMigrationDelay=true','-jar','paper.jar','--nogui'],cwd=a.server,stdin=subprocess.PIPE,stdout=log,stderr=subprocess.STDOUT,text=True)
 (a.server/'rig.pid').write_text(str(proc.pid))
 def commands():
  with socket.socket(socket.AF_UNIX) as s:
   s.bind(str(sock));s.listen()
   while proc.poll() is None:
    c,_=s.accept()
    with c:
     data=c.recv(65536).decode();proc.stdin.write(data.rstrip()+'\n');proc.stdin.flush();c.send(b'queued\n')
 threading.Thread(target=commands,daemon=True).start()
 try:proc.wait()
 finally:sock.unlink(missing_ok=True)
 raise SystemExit(proc.returncode)
