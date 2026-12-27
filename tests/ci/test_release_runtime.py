"""Exercise archive assembly with real runtime records and synthetic build outputs."""
import importlib.util
import json
from pathlib import Path
import tarfile
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location('release', ROOT / 'scripts/release.py')
release = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(release)

LOCK = 'server-runtimes.lock.json'
SOURCES = 'server-runtime-sources.json'
PAPER = 'paper-1.21.11-132'
FIXTURE_COMMIT = '0' * 40


def write(root, relative, data=b'packaging fixture only'):
    target = root / relative
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_bytes(data)


def fixture(root, lock, sources):
    for name in ('LICENSE', 'NOTICE'):
        write(root, name, (ROOT / name).read_bytes())
    for name in ('lkjmc-core', 'lkjmc-agent', 'lkjmc-direct'):
        write(root, 'target/release/' + name)
    for name, jar in (('paper', 'lkjmc-paper'), ('proxy', 'lkjmc-velocity'),
                      ('floodgate-link', 'floodgate-lkjmc-database')):
        write(root, f'plugins/{name}/build/libs/{jar}.jar')
    for name in ('paper', 'velocity', 'worldedit', 'worldguard', 'viaversion',
                 'viabackwards', 'geyser', 'floodgate'):
        write(root, f'.local/artifacts/{name}.jar')
    for name in ('import_server.py', 'guest/guest.py', 'guest/managed-paths.json',
                 'guest/upgrade.py', 'component-candidates.json',
                 'direct/config.example.json', 'direct/lkjmc-direct.service'):
        write(root, 'ops/' + name)
    # A packaging placeholder, not the game's lobby generator or a world.
    write(root, 'worlds/lobby/generate.py', b'def build():\n    return b"fixture", {}, None\n')
    write(root, 'worlds/lobby/manifest.json', b'{}\n')
    write(root, 'ops/' + LOCK, lock)
    write(root, 'ops/' + SOURCES, sources)


def build_archive(root, output):
    git_values = {('status', '--porcelain'): '', ('rev-parse', 'HEAD'): FIXTURE_COMMIT,
                  ('show', '-s', '--format=%ct', 'HEAD'): '0'}
    # No compiler, dependency fetcher, real lobby generator or packaged binary runs.
    with patch.object(release, 'ROOT', root), patch.object(release, 'run'), \
            patch.object(release, 'git', side_effect=lambda *args: git_values[args]):
        release.build(output)
    return output / f'lkjmc-{FIXTURE_COMMIT}.tar.gz'


class ReleaseRuntime(unittest.TestCase):
    def assert_paper_inputs(self, archive, expected_lock, expected_sources):
        with tarfile.open(archive, 'r:gz') as bundle:
            lock = bundle.extractfile(LOCK).read()
            sources = bundle.extractfile(SOURCES).read()
        self.assertEqual(lock, expected_lock, 'Packaged runtime lock differs from input')
        paper, = (row for row in json.loads(lock) if row['software'] == 'paper'
                  and row['version'] == '1.21.11' and row['loader_version'] == '132')
        source = json.loads(sources)['sources'][PAPER]
        self.assertEqual(source['sha256'], paper['sha256'],
                         'Paper build 132 source checksum differs from runtime lock')
        self.assertEqual(sources, expected_sources, 'Packaged runtime sources differ from input')

    def test_archive_preserves_paper_132_inputs(self):
        lock = (ROOT / 'ops' / LOCK).read_bytes()
        sources = (ROOT / 'ops' / SOURCES).read_bytes()
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            fixture(root, lock, sources)
            archive = build_archive(root, root / 'matching')
            self.assertFalse(release.verify(archive)['production_acceptance'])
            self.assert_paper_inputs(archive, lock, sources)
            with tarfile.open(archive, 'r:gz') as bundle:
                for name in ('LICENSE', 'NOTICE'):
                    self.assertEqual(bundle.extractfile(name).read(), (ROOT / name).read_bytes())

            # The generic manifest verifier cannot identify stale but self-consistent inputs.
            stale = json.loads(sources)
            stale['sources'][PAPER]['sha256'] = stale['sources']['paper-1.21.11-130']['sha256']
            write(root, 'ops/' + SOURCES, json.dumps(stale).encode())
            mismatch = build_archive(root, root / 'mismatch')
            self.assertFalse(release.verify(mismatch)['production_acceptance'])
            with self.assertRaisesRegex(AssertionError, 'Paper build 132 source checksum differs'):
                self.assert_paper_inputs(mismatch, lock, sources)
