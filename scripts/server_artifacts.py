#!/usr/bin/env python3
"""Fetch the exact server/installer pins. Never execute an installer on the host.

Provisioning builds Fabric/Forge/NeoForge inside the isolated guest build sandbox.
This utility is also usable offline against a populated worktree artifact cache.
"""
import argparse
import hashlib
import json
from pathlib import Path
import re
import urllib.parse
import urllib.request

ROOT = Path(__file__).resolve().parents[1]
TARGET = ROOT/'.local/artifacts/runtimes'
HOSTS = {'fill-data.papermc.io','api.purpurmc.org','maven.fabricmc.net',
         'maven.minecraftforge.net','maven.neoforged.net','cdn.modrinth.com'}


def pins():
    values = json.loads((ROOT/'ops/server-runtimes.lock.json').read_text())
    result = {}
    for runtime in values:
        for pin in [runtime,*runtime['components']]:
            url = urllib.parse.urlsplit(pin['url'])
            if (url.scheme!='https' or url.hostname not in HOSTS or url.username or url.password
                    or url.query or url.fragment or any(v in url.path.lower() for v in ('latest','snapshot'))
                    or not re.fullmatch('[a-f0-9]{64}',pin['sha256'])):
                raise ValueError('Invalid immutable artifact pin')
            if pin['sha256'] in result and result[pin['sha256']]['url']!=pin['url']:
                raise ValueError('Ambiguous artifact source')
            result[pin['sha256']] = dict(url=pin['url'],sha256=pin['sha256'])
    return list(result.values())


def checksum(path):
    if path.is_symlink() or not path.is_file():return None
    with path.open('rb') as source:return hashlib.file_digest(source,'sha256').hexdigest()


def fetch(pin, target=TARGET, offline=False):
    target.mkdir(parents=True,exist_ok=True)
    path = target/(pin['sha256']+'.jar')
    if checksum(path)==pin['sha256']:return path
    if offline:raise ValueError('Pinned artifact is missing or changed: '+pin['sha256'])
    temporary = path.with_suffix('.part')
    try:
        request = urllib.request.Request(pin['url'],headers={'User-Agent':'lkjmc/0.1 (https://github.com/lkjsxc/lkjmc)'})
        with urllib.request.urlopen(request,timeout=90) as source, temporary.open('wb') as output:
            total=0
            while block:=source.read(1024*1024):
                total+=len(block)
                if total>1024**3:raise ValueError('Runtime artifact exceeds 1 GiB')
                output.write(block)
        if checksum(temporary)!=pin['sha256']:raise ValueError('Runtime artifact checksum mismatch')
        temporary.replace(path)
    finally:temporary.unlink(missing_ok=True)
    return path


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--offline',action='store_true')
    parser.add_argument('--check',action='store_true',help='Validate the catalogue without downloading')
    args=parser.parse_args()
    values=pins()
    if not args.check:
        for pin in values:fetch(pin,offline=args.offline)
    print(f'{len(values)} distinct runtime artifact pins verified'+(' (catalogue only)' if args.check else ''))


if __name__=='__main__':main()
