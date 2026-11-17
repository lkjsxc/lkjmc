"""Proxy component pins resolve from recorded publisher answers, never the network."""
import contextlib
import hashlib
import importlib.util
import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import zipfile

ROOT = Path(__file__).resolve().parents[2]
FIXTURES = ROOT / 'tests/fixtures/proxy_components'


def load():
    spec = importlib.util.spec_from_file_location(
        'proxy_components', ROOT / 'scripts/proxy_components.py')
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def fixture(name):
    return json.loads((FIXTURES / name).read_text())


def fake_geyser_jar(version):
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, 'w') as archive:
        archive.writestr(
            'org/geysermc/mcprotocollib/protocol/codec/MinecraftCodec.class',
            b'\x01\x00' + version.encode('ascii') + b'\x00')
    return buffer.getvalue()


class FakeClient:
    def __init__(self, documents, jars=None):
        self.documents = documents
        self.jars = jars or {}

    def json(self, url):
        return self.documents[url]

    def bytes(self, url):
        return self.jars[url]


def recorded_client(module):
    documents = {
        module.PAPER_API: fixture('velocity-project.json'),
        f'{module.PAPER_API}/versions/4.3.2-SNAPSHOT/builds':
            fixture('velocity-builds-4.3.2-SNAPSHOT.json'),
        f'{module.PAPER_API}/versions/4.3.1/builds':
            fixture('velocity-builds-4.3.1.json'),
        f'{module.PAPER_API}/versions/4.3.0/builds':
            fixture('velocity-builds-4.3.0.json'),
        f'{module.GEYSER_API}/geyser': fixture('geyser-project.json'),
        f'{module.GEYSER_API}/geyser/versions/2.12.1/builds':
            fixture('geyser-builds-2.12.1.json'),
        f'{module.GEYSER_API}/geyser/versions/2.12.0/builds':
            fixture('geyser-builds-2.12.0.json'),
        f'{module.GEYSER_API}/geyser/versions/2.11.3/builds':
            fixture('geyser-builds-2.11.3.json'),
        f'{module.GEYSER_API}/floodgate': fixture('floodgate-project.json'),
        f'{module.GEYSER_API}/floodgate/versions/2.2.5/builds':
            fixture('floodgate-builds-2.2.5.json'),
        module.AMBASSADOR_API: fixture('ambassador-latest.json'),
    }
    return FakeClient(documents)


def java_versions(pin):
    return {'2.12.1': '26.3', '2.12.0': '26.3', '2.11.3': '26.2'}[pin['version']]


def old_pins():
    return {
        'resolved_at': '2026-10-01',
        'purpose': 'fixture',
        'latest_java_release': '26.3',
        'latest_stable_paper': '26.2',
        'paper': {'version': '26.2'},
        'velocity': {
            'version': '4.2.1-SNAPSHOT', 'build': 36, 'channel': 'STABLE',
            'sha256': 'a' * 64, 'url': 'https://example.test/velocity-old.jar',
        },
        'worldedit': '7.4.5',
        'worldguard': '7.0.19',
        'java': {'version': 'Temurin 25.0.4.1+1', 'sha256': 'b' * 64},
        'gradle': {'version': '9.8.0', 'sha256': 'c' * 64},
        'floodgate': {
            'version': '2.2.5', 'build': 141, 'sha256': 'd' * 64,
            'url': 'https://example.test/floodgate-old.jar',
        },
        'geyser': {
            'version': '2.11.3', 'build': 1247, 'sha256': 'e' * 64,
            'url': 'https://example.test/geyser-old.jar',
        },
        'ambassador': {
            'version': '1.4.5', 'optional': True, 'sha256': 'f' * 64,
            'url': 'https://example.test/ambassador-old.jar',
            'source': 'https://example.test/ambassador',
        },
    }


class Resolution(unittest.TestCase):
    def test_velocity_uses_newest_stable_build_and_ignores_beta(self):
        module = load()
        pin = module.resolve_velocity(recorded_client(module))
        self.assertEqual(pin['version'], '4.3.1')
        self.assertEqual(pin['build'], 45)
        self.assertEqual(pin['channel'], 'STABLE')
        self.assertEqual(
            pin['sha256'],
            '0844bcabdcdb4f5b875906fd4c3365bc1bb76918e42bc595ed88ad195258dd75')

    def test_geyser_and_floodgate_use_newest_default_build(self):
        module = load()
        client = recorded_client(module)
        self.assertEqual(module.resolve_geysermc(client, 'geyser')['build'], 1303)
        self.assertEqual(module.resolve_geysermc(client, 'floodgate')['build'], 141)

    def test_geyser_is_held_at_the_newest_release_that_matches_pinned_paper(self):
        module = load()
        pin, held = module.resolve_geyser_for_paper(
            recorded_client(module), '26.2', java_versions)
        self.assertEqual(pin['version'], '2.11.3')
        self.assertEqual(pin['build'], 1254)
        self.assertEqual(held, [{
            'name': 'geyser',
            'newest': '2.12.1 build 1303',
            'selected': '2.11.3 build 1254',
            'reason': 'newest requires Java 26.3; pinned Paper is 26.2',
        }])

    def test_geyser_codec_names_its_java_server_version(self):
        module = load()
        self.assertEqual(module.geyser_java_version(fake_geyser_jar('26.2')), '26.2')
        self.assertEqual(module.geyser_java_version(fake_geyser_jar('26.3')), '26.3')

    def test_ambassador_reads_the_official_velocity_asset(self):
        module = load()
        pin = module.resolve_ambassador(recorded_client(module))
        self.assertEqual(pin['version'], '1.4.5')
        self.assertTrue(pin['url'].endswith('Ambassador-Velocity-1.4.5-all.jar'))


class Pinning(unittest.TestCase):
    def fake_api(self, module):
        velocity = b'velocity-fixture'
        geyser = fake_geyser_jar('26.2')
        floodgate = b'floodgate-fixture'
        ambassador = b'ambassador-fixture'
        documents = {
            module.PAPER_API: {'versions': {'4.0.0': ['4.3.1']}},
            f'{module.PAPER_API}/versions/4.3.1/builds': [{
                'id': 45, 'channel': 'STABLE',
                'downloads': {'server:default': {
                    'checksums': {'sha256': hashlib.sha256(velocity).hexdigest()},
                    'url': 'https://example.test/velocity.jar'}},
            }],
            f'{module.GEYSER_API}/geyser': {'versions': ['2.11.3']},
            f'{module.GEYSER_API}/geyser/versions/2.11.3/builds': {'builds': [{
                'build': 1254, 'channel': 'default',
                'downloads': {'velocity': {
                    'sha256': hashlib.sha256(geyser).hexdigest()}},
            }]},
            f'{module.GEYSER_API}/floodgate': {'versions': ['2.2.5']},
            f'{module.GEYSER_API}/floodgate/versions/2.2.5/builds': {'builds': [{
                'build': 141, 'channel': 'default',
                'downloads': {'velocity': {
                    'sha256': hashlib.sha256(floodgate).hexdigest()}},
            }]},
            module.AMBASSADOR_API: {
                'tag_name': 'v1.4.5', 'html_url': 'https://example.test/ambassador',
                'assets': [{'name': 'Ambassador-Velocity-1.4.5-all.jar',
                            'browser_download_url': 'https://example.test/ambassador.jar'}],
            },
        }
        jars = {
            'https://example.test/velocity.jar': velocity,
            f'{module.GEYSER_API}/geyser/versions/2.11.3/builds/1254/downloads/velocity': geyser,
            f'{module.GEYSER_API}/floodgate/versions/2.2.5/builds/141/downloads/velocity': floodgate,
            'https://example.test/ambassador.jar': ambassador,
        }
        return FakeClient(documents, jars)

    def test_check_exits_one_and_changes_nothing_when_a_pin_is_behind(self):
        module = load()
        client = self.fake_api(module)
        with tempfile.TemporaryDirectory() as directory:
            pins = Path(directory) / 'component-candidates.json'
            pins.write_text(json.dumps(old_pins()) + '\n')
            before = pins.read_bytes()
            with patch.object(module, 'Client', lambda: client), \
                    contextlib.redirect_stdout(io.StringIO()) as output:
                result = module.main(['--check', '--pins', str(pins)])
            self.assertEqual(result, 1)
            self.assertEqual(pins.read_bytes(), before)
            self.assertIn('velocity', json.loads(output.getvalue())['behind'])

    def test_check_passes_when_every_pin_is_current(self):
        module = load()
        client = self.fake_api(module)
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            pins = root / 'component-candidates.json'
            pins.write_text(json.dumps(old_pins()) + '\n')
            with patch.object(module, 'Client', lambda: client), \
                    contextlib.redirect_stdout(io.StringIO()):
                self.assertEqual(module.main([
                    '--pins', str(pins), '--artifacts', str(root / 'artifacts')]), 0)
            with patch.object(module, 'Client', lambda: client), \
                    contextlib.redirect_stdout(io.StringIO()) as output:
                self.assertEqual(module.main(['--check', '--pins', str(pins)]), 0)
            self.assertEqual(json.loads(output.getvalue())['behind'], [])

    def test_update_rewrites_pins_and_writes_verified_artifacts(self):
        module = load()
        client = self.fake_api(module)
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            pins = root / 'component-candidates.json'
            artifacts = root / 'artifacts'
            pins.write_text(json.dumps(old_pins()) + '\n')
            with patch.object(module, 'Client', lambda: client), \
                    contextlib.redirect_stdout(io.StringIO()):
                self.assertEqual(module.main([
                    '--pins', str(pins), '--artifacts', str(artifacts)]), 0)
            updated = json.loads(pins.read_text())
            self.assertEqual(updated['velocity']['version'], '4.3.1')
            self.assertEqual(updated['velocity']['build'], 45)
            self.assertEqual(updated['geyser']['build'], 1254)
            self.assertEqual(updated['resolved_at'], module.datetime.datetime.now(
                module.datetime.timezone.utc).date().isoformat())
            for name in ('velocity', 'geyser', 'floodgate', 'ambassador'):
                self.assertTrue((artifacts / (name + '.jar')).is_file())
            self.assertEqual(
                hashlib.sha256((artifacts / 'velocity.jar').read_bytes()).hexdigest(),
                updated['velocity']['sha256'])

    def test_a_checksum_mismatch_leaves_the_pin_file_unchanged(self):
        module = load()
        client = self.fake_api(module)
        client.jars['https://example.test/velocity.jar'] = b'wrong bytes'
        with tempfile.TemporaryDirectory() as directory:
            pins = Path(directory) / 'component-candidates.json'
            pins.write_text(json.dumps(old_pins()) + '\n')
            before = pins.read_bytes()
            with patch.object(module, 'Client', lambda: client), \
                    contextlib.redirect_stdout(io.StringIO()):
                with self.assertRaisesRegex(ValueError, 'Checksum mismatch'):
                    module.main(['--pins', str(pins),
                                 '--artifacts', str(Path(directory) / 'artifacts')])
            self.assertEqual(pins.read_bytes(), before)


if __name__ == '__main__':
    unittest.main()
