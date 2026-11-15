#!/usr/bin/env python3
"""Prepare a private, resumable host-agent bundle from a READ-ONLY server snapshot.

No network access. Copy the bundle to <agent state>/imports/<bundle UUID> using
an administrator's approved transport, then submit server_import to Core.
Re-running with the same source reuses chunks; a changed snapshot needs a new bundle.
"""
import argparse
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import stat
import shlex

SPEC = importlib.util.spec_from_file_location('guest', Path(__file__).parent / 'guest/guest.py')
guest = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(guest)


def pack(source, destination, storage_mib, runtime_ref, jvm_args=None):
    source, destination = source.resolve(strict=True), destination.resolve()
    if source == destination or source in destination.parents or destination in source.parents:
        raise ValueError('Source and bundle must be separate trees')
    destination.mkdir(mode=0o700, parents=True, exist_ok=True)
    (destination / 'chunks').mkdir(mode=0o700, exist_ok=True)
    for path in (destination, destination / 'chunks'):
        if path.is_symlink() or path.stat().st_mode & 0o077:
            raise ValueError('Bundle directories must be private real directories')
    files, directories, excluded = [], [], []
    total = 0
    source_jvm_args = None
    root = os.open(source, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        def walk(relative=''):
            nonlocal total, source_jvm_args
            with guest.opened(root, relative, os.O_RDONLY | os.O_DIRECTORY) as directory:
                names = sorted(os.listdir(directory))
            for name in names:
                path = '/'.join(filter(None, (relative, name)))
                if len(files)+len(directories)+len(excluded)>=guest.IMPORT_FILES_MAX:
                    raise ValueError('Source inventory exceeds import metadata bound')
                # Exclusions are explicit report entries; no credentials or managed
                # runtime/control files may override the destination's trust boundary.
                if guest.import_excluded(path):
                    excluded.append(path)
                    continue
                guest.validate_path(path, internal=True)
                with guest.opened(root, path) as fd:
                    info = os.fstat(fd)
                    if stat.S_ISDIR(info.st_mode):
                        directories.append(path)
                        walk(path)
                        continue
                    guest.regular(fd, storage_mib * 1024 * 1024)
                    total += info.st_size
                    if total > storage_mib * 1024 * 1024:
                        raise ValueError('Source exceeds server storage allowance')
                    jvm_data=bytearray() if path=='user_jvm_args.txt' else None
                    if jvm_data is not None and info.st_size>guest.MAX_TEXT:raise ValueError('JVM argument file exceeds limit')
                    digest, chunks = hashlib.sha256(), []
                    while True:
                        data = os.read(fd, guest.IMPORT_CHUNK)
                        if not data:
                            break
                        if jvm_data is not None:jvm_data.extend(data)
                        digest.update(data)
                        checksum = hashlib.sha256(data).hexdigest()
                        chunk = destination / 'chunks' / checksum
                        if not chunk.exists() or guest.import_hash(chunk) != checksum:
                            temporary = chunk.with_name('.partial-' + guest.uuid.uuid4().hex)
                            with open(temporary, 'xb') as stream:
                                os.fchmod(stream.fileno(), 0o600)
                                stream.write(data); stream.flush(); os.fsync(stream.fileno())
                            os.replace(temporary, chunk)
                        chunks.append({'sha256': checksum, 'bytes': len(data)})
                    after = os.fstat(fd)
                    if (info.st_size, info.st_mtime_ns, info.st_ctime_ns) != (after.st_size, after.st_mtime_ns, after.st_ctime_ns):
                        raise ValueError('Source changed while reading; use a stopped read-only snapshot')
                    if jvm_data is not None:source_jvm_args=shlex.split(jvm_data.decode(),comments=True)
                    files.append({'path': path, 'bytes': info.st_size, 'sha256': digest.hexdigest(), 'chunks': chunks})
        walk()
    finally:
        os.close(root)
    if jvm_args is None:jvm_args=source_jvm_args
    if jvm_args is None:raise ValueError('Supply --jvm-args-json or user_jvm_args.txt; source launch settings must be explicit')
    guest.validate_jvm_args(jvm_args,2**31-1)
    manifest = {'schema': 2, 'runtime_ref': runtime_ref, 'bytes': total,
                'directories': directories, 'files': files, 'excluded': excluded, 'jvm_args':jvm_args}
    guest.import_manifest(manifest, storage_mib, runtime_ref)
    target = destination / 'manifest.json'
    if target.exists() and json.loads(target.read_bytes()) != manifest:
        raise ValueError('Manifest changed: use a new bundle UUID for this snapshot')
    if len(json.dumps(manifest).encode())>guest.IMPORT_MANIFEST_MAX:
        raise ValueError('Source manifest exceeds import metadata bound')
    guest.atomic(target, manifest)
    return hashlib.sha256(target.read_bytes()).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('source', type=Path)
    parser.add_argument('bundle', type=Path)
    parser.add_argument('--storage-mib', required=True, type=int)
    parser.add_argument('--runtime-ref', required=True)
    parser.add_argument('--jvm-args-json', type=Path, help='JSON array of exact source JVM flags including -Xms and -Xmx')
    args = parser.parse_args()
    if not os.statvfs(args.source).f_flag & os.ST_RDONLY:
        parser.error('Source must be a read-only snapshot mount')
    os.umask(0o077)
    digest = pack(args.source, args.bundle, args.storage_mib, args.runtime_ref, json.loads(args.jvm_args_json.read_text()) if args.jvm_args_json else None)
    print(json.dumps({'manifest_sha256': digest, 'bundle': str(args.bundle), 'source_modified': False}))


if __name__ == '__main__':
    main()
