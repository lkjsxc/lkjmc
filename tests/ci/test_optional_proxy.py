"""Optional Ambassador inputs are explicit, hash checked and isolated from default rigs."""
import hashlib
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]

def load(name):
    spec = importlib.util.spec_from_file_location(name, ROOT / 'scripts' / (name + '.py'))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module

class OptionalProxy(unittest.TestCase):
    def test_offline_fetch_requires_only_selected_and_correctly_pinned_artifacts(self):
        module = load('game_artifacts')
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            target = root / '.local/artifacts'
            target.mkdir(parents=True)
            (root / 'ops').mkdir()
            pins = {}
            for name in ['paper', 'velocity', 'floodgate', 'geyser', 'viaversion', 'viabackwards', 'ambassador']:
                data = name.encode()
                pins[name] = {'url': 'https://example.test/' + name, 'sha256': hashlib.sha256(data).hexdigest()}
                if name != 'ambassador': (target / (name + '.jar')).write_bytes(data)
            (root / 'ops/component-candidates.json').write_text(json.dumps(pins))
            with patch.object(module, 'ROOT', root), patch.object(module, 'TARGET', target), patch.object(module, 'EXTRA', {}):
                with patch('sys.argv', ['game_artifacts', '--offline']): module.main()
                with patch('sys.argv', ['game_artifacts', '--offline', '--ambassador']):
                    with self.assertRaisesRegex(RuntimeError, 'ambassador'): module.main()
                    (target / 'ambassador.jar').write_bytes(b'ambassador')
                    module.main()
                    (target / 'ambassador.jar').write_bytes(b'changed')
                    with self.assertRaisesRegex(RuntimeError, 'ambassador'): module.main()

    def test_network_rig_enables_forge_announcement_and_only_copies_verified_optional_plugin(self):
        module = load('game_dev')
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            local = root / '.local'
            artifacts = local / 'artifacts'
            artifacts.mkdir(parents=True)
            for name in ['paper','velocity','worldedit','worldguard','viaversion','viabackwards','floodgate','geyser']:
                (artifacts / (name + '.jar')).write_bytes(b'fixture')
            for name, jar in [('paper','lkjmc-paper'),('proxy','lkjmc-velocity'),('test-fixture','lkjmc-test-fixture'),('floodgate-link','floodgate-lkjmc-database')]:
                dest = root / 'plugins' / name / 'build/libs'
                dest.mkdir(parents=True)
                (dest / (jar + '.jar')).write_bytes(b'fixture')
            (root / 'ops').mkdir()
            (root / 'ops/component-candidates.json').write_text(json.dumps({'ambassador': {'sha256':hashlib.sha256(b'official-fixture').hexdigest()}}))
            (artifacts / 'ambassador.jar').write_bytes(b'official-fixture')
            with patch.object(module,'ROOT',root), patch.object(module,'LOCAL',local), patch.object(module,'RIG',local / 'game'), patch.object(module,'cli'), patch.object(module,'prepare_lobby'):
                module.setup(True)
                proxy = local / 'game/proxy'
                self.assertIn('announce-forge = true',(proxy / 'velocity.toml').read_text())
                self.assertIn('player-info-forwarding-mode = "MODERN"',(proxy / 'velocity.toml').read_text())
                self.assertFalse((proxy / 'plugins/ambassador.jar').exists())
                module.setup(True, True)
                self.assertEqual((proxy / 'plugins/ambassador.jar').read_bytes(),b'official-fixture')
                module.setup(True, False)
                self.assertFalse((proxy / 'plugins/ambassador.jar').exists())
                (artifacts / 'ambassador.jar').write_bytes(b'changed')
                with self.assertRaisesRegex(ValueError, 'checksum mismatch'): module.setup(True, True)
