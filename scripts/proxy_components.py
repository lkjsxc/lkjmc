#!/usr/bin/env python3
"""Resolve, verify and pin the third-party components that run on the Velocity proxy.

The application pins live in ``ops/component-candidates.json``. This command queries
the publisher APIs, downloads the selected artifacts, checks their SHA-256 and
rewrites the pin file in one pass.  ``--check`` performs the same resolution
without writing anything and exits 1 when a pin is behind.
"""
import argparse
import datetime
import hashlib
import json
from pathlib import Path
import re
import sys
import urllib.request

ROOT = Path(__file__).resolve().parent.parent
PINS = ROOT / 'ops/component-candidates.json'
ARTIFACTS = ROOT / '.local/artifacts'
UA = 'lkjmc/0.1 (https://lkjmc.lkjsxc.com)'
PAPER_API = 'https://fill.papermc.io/v3/projects/velocity'
GEYSER_API = 'https://download.geysermc.org/v2/projects'
GITHUB_API = 'https://api.github.com/repos'
GITHUB_PLUGINS = {
    'viaversion': ('ViaVersion/ViaVersion', r'ViaVersion-[0-9.]+\.jar'),
    'viabackwards': ('ViaVersion/ViaBackwards', r'ViaBackwards-[0-9.]+\.jar'),
    'ambassador': ('adde0109/Ambassador', r'Ambassador-Velocity-[0-9.]+-all\.jar'),
}


def fetch(url):
    request = urllib.request.Request(url, headers={'User-Agent': UA})
    with urllib.request.urlopen(request, timeout=120) as response:
        return response.read()


def document(url):
    return json.loads(fetch(url))


class Client:
    """Small seam so tests can replay recorded API answers and artifact bytes."""

    def __init__(self):
        self._documents = {}
        self._bytes = {}

    def json(self, url):
        if url not in self._documents:
            self._documents[url] = document(url)
        return self._documents[url]

    def bytes(self, url):
        if url not in self._bytes:
            self._bytes[url] = fetch(url)
        return self._bytes[url]


def release_versions(versions):
    return sorted({v for v in versions if re.fullmatch(r'\d+(?:\.\d+)+', v)},
                  key=lambda v: tuple(map(int, v.split('.'))), reverse=True)


def _stable_builds(builds, channel='STABLE'):
    return [build for build in builds if build.get('channel') == channel]


def resolve_velocity(client):
    data = client.json(PAPER_API)
    versions = (version for group in data['versions'].values() for version in group)
    for version in release_versions(versions):
        builds = client.json(f'{PAPER_API}/versions/{version}/builds')
        stable = _stable_builds(builds)
        if not stable:
            continue
        build = max(stable, key=lambda item: item['id'])
        download = build['downloads']['server:default']
        return {
            'version': version,
            'build': build['id'],
            'channel': build['channel'],
            'sha256': download['checksums']['sha256'],
            'url': download['url'],
        }
    raise ValueError('No STABLE Velocity build was published')


def geyser_versions(client, project):
    data = client.json(f'{GEYSER_API}/{project}')
    return release_versions(data['versions'])


def geyser_builds(client, project, version):
    data = client.json(f'{GEYSER_API}/{project}/versions/{version}/builds')
    return data['builds']


def geyser_pin(project, version, build):
    download = build['downloads']['velocity']
    return {
        'version': version,
        'build': build['build'],
        'sha256': download['sha256'],
        'url': (f'{GEYSER_API}/{project}/versions/{version}/builds/'
                f'{build["build"]}/downloads/velocity'),
    }


def resolve_geysermc(client, project):
    """Newest published default-channel build for a GeyserMC project."""
    for version in geyser_versions(client, project):
        stable = _stable_builds(geyser_builds(client, project, version), channel='default')
        if stable:
            return geyser_pin(project, version, max(stable, key=lambda item: item['build']))
    raise ValueError(f'No default-channel {project} build was published')


def resolve_github_plugin(client, name):
    repository, filename = GITHUB_PLUGINS[name]
    data = client.json(f'{GITHUB_API}/{repository}/releases/latest')
    version = data['tag_name'].removeprefix('v')
    if data.get('prerelease') or data.get('draft') or not release_versions([version]):
        raise ValueError(f'{name} latest release is not stable')
    assets = [asset for asset in data.get('assets', [])
              if re.fullmatch(filename, asset['name'])]
    if len(assets) != 1:
        raise ValueError(f'{name} release does not have one matching JAR')
    asset = assets[0]
    pin = {
        'version': version,
        'url': asset['browser_download_url'],
        'source': data['html_url'],
    }
    digest = asset.get('digest')
    if digest is not None:
        if not re.fullmatch(r'sha256:[0-9a-f]{64}', digest):
            raise ValueError(f'{name} release has an invalid asset digest')
        pin['sha256'] = digest.removeprefix('sha256:')
    return pin


def pin_text(pin):
    if 'build' in pin:
        return f'{pin["version"]} build {pin["build"]}'
    return str(pin.get('version'))


def pin_differs(current, latest):
    for field in ('version', 'build', 'url', 'sha256', 'channel', 'source'):
        if field in latest and current.get(field) != latest.get(field):
            return True
    return False


def download_pin(client, pin):
    data = client.bytes(pin['url'])
    digest = hashlib.sha256(data).hexdigest()
    expected = pin.get('sha256')
    if expected and expected != digest:
        raise ValueError(f'Checksum mismatch for {pin["url"]}')
    return data, digest


def write_atomic(path, data):
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_suffix(path.suffix + '.part')
    temporary.write_bytes(data)
    temporary.replace(path)


def resolve_all(client):
    # ViaVersion on Velocity translates Geyser's Java protocol to older backends.
    # Compatibility with the pinned Paper is exercised by the release gate.
    return {
        'velocity': resolve_velocity(client),
        'geyser': resolve_geysermc(client, 'geyser'),
        'floodgate': resolve_geysermc(client, 'floodgate'),
        **{name: resolve_github_plugin(client, name) for name in GITHUB_PLUGINS},
    }


def apply(client, pins_path, artifacts, selected, today):
    pins = json.loads(pins_path.read_text())
    verified = {name: download_pin(client, pin) for name, pin in selected.items()}
    moved = []
    for name, latest in selected.items():
        data, digest = verified[name]
        latest = {**latest, 'sha256': digest}
        write_atomic(artifacts / (name + '.jar'), data)
        current = pins.get(name, {})
        if pin_differs(current, latest):
            moved.append({'name': name, 'old': pin_text(current), 'new': pin_text(latest)})
            pins[name] = {**current, **latest}
    if moved:
        pins['resolved_at'] = today
        write_atomic(pins_path, (json.dumps(pins, indent=2) + '\n').encode())
    return moved


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true',
                        help='Resolve only; change nothing and exit 1 if a pin is behind')
    parser.add_argument('--pins', type=Path, default=PINS)
    parser.add_argument('--artifacts', type=Path, default=ARTIFACTS)
    args = parser.parse_args(argv)

    client = Client()
    pins = json.loads(args.pins.read_text())
    selected = resolve_all(client)
    # Check the bytes even when a publisher does not supply an asset digest.
    for pin in selected.values():
        _, pin['sha256'] = download_pin(client, pin)
    behind = [name for name, latest in selected.items()
              if pin_differs(pins.get(name, {}), latest)]

    if args.check:
        for name in behind:
            print(f'{name}: pinned {pin_text(pins.get(name, {}))} -> '
                  f'{pin_text(selected[name])}', file=sys.stderr)
        print(json.dumps({'behind': behind}, sort_keys=True))
        return 1 if behind else 0

    today = datetime.datetime.now(datetime.timezone.utc).date().isoformat()
    moved = apply(client, args.pins, args.artifacts, selected, today)
    for item in moved:
        print(f'{item["name"]}: {item["old"]} -> {item["new"]}', file=sys.stderr)
    print(json.dumps({'moved': moved, 'resolved_at': today}, sort_keys=True))
    return 0


if __name__ == '__main__':
    sys.exit(main())
