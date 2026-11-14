#!/usr/bin/env python3
"""Generate the lkjmc lobby as a vanilla structure template plus its manifest.

    python3 worlds/lobby/generate.py            # writes .local/lobby/lobby.nbt and manifest.json
    python3 worlds/lobby/generate.py --check    # fails if the committed manifest is stale

The output is deterministic: the same source always yields the same bytes, and
the manifest records their SHA-256 so the adapter can refuse a mismatched file.
"""
import argparse
import hashlib
import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

from lobbygen import design, safety  # noqa: E402
from lobbygen.canvas import Canvas, parse  # noqa: E402

ROOT = HERE.parent.parent
MANIFEST = HERE / 'manifest.json'
DEFAULT_OUT = ROOT / '.local' / 'lobby'
MINECRAFT = {'java': '26.2', 'data_version': 4903, 'data_pack_format': 107}


def build():
    canvas = Canvas()
    hooks = design.build(canvas)
    canvas.resolve()
    data, origin, size, palette = canvas.to_structure(MINECRAFT['data_version'])
    report = safety.check(canvas, hooks['spawn'], hooks['region'], hooks.get('fall_protection'), hooks.get('directory_hooks'))
    if not report.get('ok'):
        raise RuntimeError('lobby safety check failed: ' + json.dumps(report))
    counts = {}
    for state in canvas.blocks.values():
        name = parse(state)[0]
        counts[name] = counts.get(name, 0) + 1
    manifest = {
        'schema': 1,
        'name': 'lkjmc lobby',
        'generator': 'worlds/lobby/generate.py',
        'minecraft': MINECRAFT,
        'structure': {
            'file': 'lobby.nbt', 'format': 'minecraft:structure_template (gzip NBT)', 'id': 'lkjmc:lobby',
            'sha256': hashlib.sha256(data).hexdigest(), 'bytes': len(data),
            'origin': list(origin), 'size': list(size), 'blocks': len(canvas.blocks), 'palette': palette,
            'block_entities': sum(v for k, v in counts.items() if k.endswith(('_sign', '_banner', 'lectern'))),
            'entities': len(canvas.entities),
        },
        **{k: v for k, v in hooks.items() if k not in ('region',)},
        'protected_region': hooks['region'],
        'safety': report,
    }
    return data, manifest, canvas


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument('--out', default=str(DEFAULT_OUT))
    parser.add_argument('--check', action='store_true', help='verify manifest.json matches the generator')
    parser.add_argument('--blocks-report', help='26.2 data-generator blocks.json to validate every state against')
    args = parser.parse_args()
    data, manifest, canvas = build()
    if args.blocks_report:
        registry = json.loads(Path(args.blocks_report).read_text())
        bad = set()
        for state in set(canvas.blocks.values()):
            name, props = parse(state)
            entry = registry.get('minecraft:' + name)
            if entry is None: bad.add('unknown block ' + name); continue
            for key, value in props.items():
                if value not in entry.get('properties', {}).get(key, []): bad.add(f'{state}: {key}={value}')
        if bad: sys.exit('invalid states:\n  ' + '\n  '.join(sorted(bad)))
        print('all', len(set(canvas.blocks.values())), 'states valid for', MINECRAFT['java'])
    text = json.dumps(manifest, indent=1, sort_keys=False) + '\n'
    if args.check:
        if not MANIFEST.exists() or MANIFEST.read_text() != text: sys.exit('worlds/lobby/manifest.json is stale; run generate.py')
        print('manifest current:', manifest['structure']['sha256'])
        return
    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    (out / 'lobby.nbt').write_bytes(data)
    MANIFEST.write_text(text)
    s = manifest['structure']
    print(f"lobby.nbt {s['bytes']} bytes, {s['blocks']} blocks, palette {s['palette']}, size {s['size']}, origin {s['origin']}")
    print('safety:', json.dumps(manifest['safety']))


if __name__ == '__main__':
    main()
