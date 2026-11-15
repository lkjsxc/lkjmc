"""Merged feature branches must retain one ordered database history."""
from pathlib import Path
import unittest


class MigrationHistory(unittest.TestCase):
    def test_migration_versions_are_unique_and_contiguous(self):
        root = Path(__file__).resolve().parents[2]
        files = sorted((root / 'migrations').glob('*.sql'))
        versions = [int(path.name.split('_', 1)[0]) for path in files]
        self.assertEqual(versions, list(range(1, len(files) + 1)),
                         'Each migration needs a unique, contiguous version after merging')
