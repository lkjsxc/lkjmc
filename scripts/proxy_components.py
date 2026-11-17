#!/usr/bin/env python3
"""Resolve, verify and pin the third-party components that run on the Velocity proxy.

The runtime pins live in ``ops/component-candidates.json``.  This command queries
the publisher APIs, downloads the selected artifacts, checks their SHA-256 and
rewrites the pin file in one pass.  ``--check`` performs the same resolution
without writing anything and exits 1 when a pin is behind.

Geyser is held at the newest release whose Java server version matches the
pinned Paper version.  A newer Geyser that needs a newer Java server is
reported, but not selected.
"""
import argparse
import datetime
import hashlib
import io
import json
from pathlib import Path
import re
import sys
import urllib.request
import zipfile

ROOT = Path(__file__).resolve().parent.parent
PINS = ROOT / 'ops/component-candidates.json'
ARTIFACTS = ROOT / '.local/artifacts'
UA = 'lkjmc/0.1 (https://lkjmc.lkjsxc.com)'
PAPER_API = 'https://fill.papermc.io/v3/projects/velocity'
GEYSER_API = 'https://download.geysermc.org/v2/projects'
AMBASSADOR_API = 'https://api.github.com/repos/adde0109/Ambassador/releases/latest'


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


def version_key(value):
    """Sort dotted release numbers; a release sorts after its snapshots."""
    match = re.fullmatch(r'(\d+(?:\.\d+)*)(.*)', value)
    if not match:
        return ((0,), 1, value)
    numbers = tuple(int(part) for part in match.group(1).split('.'))
    suffix = match.group(2)
    return (numbers, 0 if not suffix else 1, suffix)


def _stable_builds(builds, channel='STABLE'):
    return [build for build in builds if build.get('channel') == channel]


def resolve_velocity(client):
    data = client.json(PAPER_API)
    versions = {version for group in data['versions'].values() for version in group}
    for version in sorted(versions, key=version_key, reverse=True):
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
    return sorted(set(data['versions']), key=version_key, reverse=True)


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


def geyser_java_version(data):
    """Read the Java server version Geyser targets from its bundled codec."""
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        raw = archive.read('org/geysermc/mcprotocollib/protocol/codec/MinecraftCodec.class')
    versions = [match.decode('ascii') for match in re.findall(rb'[ -~]{2,}', raw)
                if re.fullmatch(rb'\d+\.\d+', match)]
    if len(versions) != 1:
        raise ValueError('Geyser codec does not name exactly one Java server version')
    return versions[0]


def resolve_geyser_for_paper(client, paper_version, java_version_for):
    """Newest Geyser release whose Java server version equals the pinned Paper version."""
    newest = None
    for version in geyser_versions(client, 'geyser'):
        stable = _stable_builds(geyser_builds(client, 'geyser', version), channel='default')
        if not stable:
            continue
        pin = geyser_pin('geyser', version, max(stable, key=lambda item: item['build']))
        java = java_version_for(pin)
        if newest is None:
            newest = (pin, java)
        if java == paper_version:
            held = []
            if newest[0] != pin:
                held.append({
                    'name': 'geyser',
                    'newest': f'{newest[0]["version"]} build {newest[0]["build"]}',
                    'selected': f'{pin["version"]} build {pin["build"]}',
                    'reason': (f'newest requires Java {newest[1]}; '
                               f'pinned Paper is {paper_version}'),
                })
            return pin, held
    raise ValueError('No Geyser release matches the pinned Paper Java version')


def resolve_ambassador(client):
    data = client.json(AMBASSADOR_API)
    tag = data['tag_name']
    version = tag[1:] if tag.startswith('v') else tag
    assets = [asset for asset in data.get('assets', [])
              if re.fullmatch(r'Ambassador-Velocity-.+-all\.jar', asset['name'])]
    if len(assets) != 1:
        raise ValueError('Ambassador release does not have one Velocity all-in-one JAR')
    return {
        'version': version,
        'url': assets[0]['browser_download_url'],
        'source': data['html_url'],
    }


def pin_text(pin):
    if 'build' in pin:
        return f'{pin["version"]} build {pin["build"]}'
    return str(pin.get('version'))


def pin_differs(current, latest):
    for field in ('version', 'build', 'url', 'sha256'):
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


def resolve_all(client, pins, java_version_for):
    paper_version = pins['paper']['version']
    selected = {
        'velocity': resolve_velocity(client),
        'geyser': None,
        'floodgate': resolve_geysermc(client, 'floodgate'),
        'ambassador': resolve_ambassador(client),
    }
    selected['geyser'], held = resolve_geyser_for_paper(
        client, paper_version, java_version_for)
    return selected, held


def apply(client, pins_path, artifacts, selected, today):
    pins = json.loads(pins_path.read_text())
    moved = []
    for name, latest in selected.items():
        data, digest = download_pin(client, latest)
        latest = {**latest, 'sha256': digest}
        write_atomic(artifacts / (name + '.jar'), data)
        current = pins.get(name, {})
        if pin_differs(current, latest):
            moved.append({'name': name, 'old': pin_text(current), 'new': pin_text(latest)})
            pins[name] = {**current, **latest}
    if moved:
        pins['resolved_at'] = today
        pins_path.write_text(json.dumps(pins, indent=2) + '\n')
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
    paper_version = pins['paper']['version']

    def java_version_for(pin):
        data, _ = download_pin(client, pin)
        return geyser_java_version(data)

    selected, held = resolve_all(client, pins, java_version_for)
    # GitHub does not publish an asset digest; download the small optional plugin so
    # --check can compare the pinned SHA-256 as well as the version and URL.
    if 'sha256' not in selected['ambassador']:
        _, selected['ambassador']['sha256'] = download_pin(client, selected['ambassador'])
    behind = [name for name, latest in selected.items()
              if pin_differs(pins.get(name, {}), latest)]

    if args.check:
        for name in behind:
            print(f'{name}: pinned {pin_text(pins.get(name, {}))} -> '
                  f'{pin_text(selected[name])}', file=sys.stderr)
        for item in held:
            print(f'{item["name"]}: held at {item["selected"]}; {item["reason"]}',
                  file=sys.stderr)
        print(json.dumps({'moved': [], 'held': held, 'behind': behind}, sort_keys=True))
        return 1 if behind else 0

    today = datetime.datetime.now(datetime.timezone.utc).date().isoformat()
    moved = apply(client, args.pins, args.artifacts, selected, today)
    for item in moved:
        print(f'{item["name"]}: {item["old"]} -> {item["new"]}', file=sys.stderr)
    for item in held:
        print(f'{item["name"]}: held at {item["selected"]}; {item["reason"]}',
              file=sys.stderr)
    print(json.dumps({'moved': moved, 'held': held, 'resolved_at': today}, sort_keys=True))
    return 0


if __name__ == '__main__':
    sys.exit(main())
