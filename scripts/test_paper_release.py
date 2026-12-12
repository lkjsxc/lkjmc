#!/usr/bin/env python3
"""Rehearse the Paper check with a trusted local archive and fixture exports."""
import argparse
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile

import check_paper_runtimes as paper
import release


def unpack_agent(archive, sha256, directory):
    # Verify and run the same private copy, even if the build directory changes.
    payload = directory / 'release.tar.gz'
    shutil.copyfile(archive, payload)
    receipt = release.verify(payload)
    if receipt['sha256'] != sha256 or receipt['git_commit'] != release.git('rev-parse', 'HEAD'):
        raise ValueError('Release differs from the expected digest or checkout')
    print(json.dumps(receipt, sort_keys=True), flush=True)
    agent = directory / 'lkjmc-agent'
    with tarfile.open(payload, 'r:gz') as bundle:
        if bundle.extractfile('server-runtimes.lock.json').read() != paper.LOCK.read_bytes():
            raise ValueError('Packaged runtime lock differs from the checkout')
        member = bundle.getmember('bin/lkjmc-agent')
        if member.mode != 0o755:
            raise ValueError('Packaged agent lacks the release executable mode')
        agent.write_bytes(bundle.extractfile(member).read())
        agent.chmod(member.mode)
    print('Packaged agent SHA256', release.checksum(agent), flush=True)
    return agent


def rehearse(agent, core, host, directory):
    guest = directory / 'markers'
    for major in (17, 21, 25):
        marker = guest / f'opt/lkjmc/java/{major}/bin/java'
        marker.parent.mkdir(parents=True)
        marker.write_text('fixture only')
        marker.chmod(0o755)
    print('Fixture Java paths only. No guest or game JVM starts.', flush=True)
    command = [sys.executable, paper.__file__, '--agent', agent, '--guest-root', guest]
    subprocess.run([*command, '--core-presets', core, '--host-presets', host], check=True)

    # An omission on just the host must fail in the packaged agent. Removing
    # the same row on both sides passes parity and must fail in the companion.
    required = {case['runtime_ref'] for case in json.loads(paper.CASES.read_bytes())}
    for key in sorted(required):
        reduced_core, reduced_host = directory / 'core.json', directory / 'host.json'
        for source, target in ((core, reduced_core), (host, reduced_host)):
            rows = json.loads(source.read_bytes())
            target.write_text(json.dumps([row for row in rows if paper.reference(row) != key]))
        for offers, omitted, reason in ((core, 'host only', 'Host is missing '),
                                        (reduced_core, 'both exports', 'Missing Core offer ')):
            result = subprocess.run([*command, '--core-presets', offers, '--host-presets', reduced_host],
                                    capture_output=True, text=True)
            if result.returncode != 1 or reason + key not in result.stderr:
                raise AssertionError(result)
            print(f'Omitted from {omitted}, rejected as expected ({reason}{key})')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--archive', type=Path, required=True)
    parser.add_argument('--sha256', required=True)
    parser.add_argument('--core-presets', type=Path, required=True)
    parser.add_argument('--host-presets', type=Path, required=True)
    args = parser.parse_args()
    release.clean()
    with tempfile.TemporaryDirectory() as name:
        directory = Path(name)
        agent = unpack_agent(args.archive, args.sha256, directory)
        rehearse(agent, args.core_presets, args.host_presets, directory)


if __name__ == '__main__':
    main()
