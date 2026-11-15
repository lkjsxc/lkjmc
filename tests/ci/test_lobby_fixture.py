import hashlib
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location('game_dev_lobby', ROOT / 'scripts/game_dev.py')
game_dev = importlib.util.module_from_spec(spec)
spec.loader.exec_module(game_dev)


class LobbyFixture(unittest.TestCase):
    def test_fresh_fixture_has_the_exact_generated_structure(self):
        manifest = json.loads((ROOT / 'worlds/lobby/manifest.json').read_text())
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            game_dev.prepare_lobby(root)
            pack = root / 'lobby/datapacks/lkjmc-lobby'
            template = pack / 'data/lkjmc/structure/lobby.nbt'
            data = template.read_bytes()
            self.assertEqual(hashlib.sha256(data).hexdigest(), manifest['structure']['sha256'])
            self.assertEqual(len(data), manifest['structure']['bytes'])
            self.assertEqual(json.loads((pack / 'pack.mcmeta').read_text())['pack']['min_format'],
                             manifest['minecraft']['data_pack_format'])
            (root / 'lobby/level.dat').write_bytes(b'existing fixture')
            game_dev.prepare_lobby(root)
            self.assertEqual(template.read_bytes(), data)
            template.write_bytes(b'changed')
            with self.assertRaisesRegex(ValueError, 'checksum mismatch'):
                game_dev.prepare_lobby(root)
            template.unlink()
            with self.assertRaisesRegex(ValueError, 'existing world'):
                game_dev.prepare_lobby(root)
