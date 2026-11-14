import hashlib
import importlib.util
import io
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

ROOT=Path(__file__).resolve().parents[2]
spec=importlib.util.spec_from_file_location('server_artifacts',ROOT/'scripts/server_artifacts.py')
artifacts=importlib.util.module_from_spec(spec)
spec.loader.exec_module(artifacts)


class ArtifactPins(unittest.TestCase):
    def test_catalog_is_immutable_and_shared_installer_is_deduplicated(self):
        pins=artifacts.pins()
        self.assertEqual(len(pins),13)
        self.assertEqual(sum('/fabric-installer/' in p['url'] for p in pins),1)

    def test_failed_download_cannot_replace_a_verified_pin(self):
        data=b'official fixture'
        pin=dict(url='https://maven.fabricmc.net/pinned.jar',sha256=hashlib.sha256(data).hexdigest())
        with tempfile.TemporaryDirectory() as directory:
            target=Path(directory)
            with patch.object(artifacts.urllib.request,'urlopen',return_value=io.BytesIO(b'wrong')):
                with self.assertRaises(ValueError):artifacts.fetch(pin,target)
            self.assertEqual(list(target.iterdir()),[])
            with patch.object(artifacts.urllib.request,'urlopen',return_value=io.BytesIO(data)):
                path=artifacts.fetch(pin,target)
            self.assertEqual(path.read_bytes(),data)
            with patch.object(artifacts.urllib.request,'urlopen') as request:
                artifacts.fetch(pin,target,offline=True)
                request.assert_not_called()
            path.write_bytes(b'changed')
            with self.assertRaises(ValueError):artifacts.fetch(pin,target,offline=True)
