#!/usr/bin/env python3
"""Verify the two Paper builds exercised by the creation tests in a staged release."""
import argparse
import json
from pathlib import Path
import subprocess
import sys


ROOT = Path(__file__).resolve().parents[1]
LOCK = ROOT / 'ops/server-runtimes.lock.json'
CASES = ROOT / 'tests/fixtures/paper_starts.json'


def reference(row):
    return f"{row['software']}:{row['version']}:{row.get('loader_version') or ''}"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--agent', type=Path, required=True)
    parser.add_argument('--core-presets', type=Path, required=True)
    parser.add_argument('--host-presets', type=Path, required=True)
    parser.add_argument('--guest-root', type=Path, required=True)
    args = parser.parse_args()
    try:
        if args.core_presets.samefile(args.host_presets):
            parser.error('Supply independent Core and host exports')
        agent = args.agent.resolve(strict=True)
    except OSError as error:
        parser.error(str(error))

    # Check the complete arrays first. Keep descriptor defaults and guest path
    # resolution in the exact agent the operator intends to ship.
    result = subprocess.run([
        agent, 'check-runtimes',
        '--core-presets', args.core_presets, '--host-presets', args.host_presets,
        '--guest-root', args.guest_root,
    ])
    if result.returncode:
        return 1

    # Parity alone also succeeds if both renderers drop a build or change its pin.
    offers = {reference(row): row for row in json.loads(args.core_presets.read_bytes())}
    pins = {reference(row): row for row in json.loads(LOCK.read_bytes())}
    required = {case['runtime_ref'] for case in json.loads(CASES.read_bytes())}
    if not required:
        parser.error('Empty Paper creation fixture')
    failed = False
    for key in sorted(required):
        if key not in offers:
            print(f'Missing Core offer {key}', file=sys.stderr)
            failed = True
        elif key not in pins or any(offers[key][k] != pins[key][k] for k in ('url', 'sha256', 'java')):
            print(f'Paper artifact or Java pin differs for {key}', file=sys.stderr)
            failed = True
        else:
            print(f"{key} matched, Java {offers[key]['java']} path checked, SHA256 {offers[key]['sha256']}")
    return int(failed)


if __name__ == '__main__':
    raise SystemExit(main())
