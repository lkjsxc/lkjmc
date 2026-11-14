"""The distributed administrator packer must work outside the source checkout."""
import importlib.util
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location('release', ROOT / 'scripts/release.py')
release = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(release)


class ReleaseImport(unittest.TestCase):
    def test_extracted_import_tool_can_load_its_guest_policy(self):
        with tempfile.TemporaryDirectory() as name:
            destination = Path(name)
            for relative, (source, mode) in release.import_inputs().items():
                target = destination / relative
                target.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(source, target)
                target.chmod(mode)
            result = subprocess.run([sys.executable, str(destination / 'import_server.py'), '--help'],
                                    cwd=destination, capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn('--runtime-ref', result.stdout)
            self.assertIn('--storage-mib', result.stdout)
