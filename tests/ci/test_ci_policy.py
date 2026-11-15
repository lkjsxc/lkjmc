import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]


class CiPolicy(unittest.TestCase):
    def test_ci_image_provides_guest_yaml_parser(self):
        dockerfile = (ROOT / 'ops/ci/Dockerfile').read_text()
        self.assertIn('python3-yaml', dockerfile.split('&& dpkg-query', 1)[0])


    def test_baked_classifier_uses_exact_checked_out_revision_policy(self):
        with tempfile.TemporaryDirectory() as directory:
            base = Path(directory)
            image = base / 'image'
            source = base / 'source'
            image.mkdir()
            gate = source / 'ops/ci'
            gate.mkdir(parents=True)
            shutil.copyfile(ROOT / 'ops/ci/secret_policy.py', image / 'secret_policy.py')
            # A stale image policy must not shadow the exact source revision.
            (image / 'secret-policy.json').write_text('{"schema": 0}\n')
            shutil.copyfile(ROOT / 'ops/ci/secret-policy.json', gate / 'secret-policy.json')
            (image / 'check.py').write_text('''from pathlib import Path
import json
from secret_policy import classify, load_policy
root = Path.cwd()
policy = load_policy(root)
findings = [{'File': name, 'StartLine': line, 'EndLine': line,
             'RuleID': 'generic-api-key'}
            for name, spec in policy['manifests'].items()
            for line in spec.get('current', spec)['lines']]
print(json.dumps(classify(findings, policy, root, False)))
''')
            for name in json.loads((gate / 'secret-policy.json').read_text())['manifests']:
                target = source / name
                target.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(ROOT / name, target)
            result = subprocess.run([sys.executable, str(image / 'check.py')],
                                    cwd=source, text=True, capture_output=True, check=True)
            self.assertEqual(json.loads(result.stdout), {
                'findings': 23, 'reviewed_public_dependency_checksums': 23, 'unclassified': 0})
            # A changed blob or missing source baseline must fail closed.
            target.write_bytes(target.read_bytes() + b'\n')
            self.assertNotEqual(subprocess.run([sys.executable, str(image / 'check.py')],
                                              cwd=source, capture_output=True).returncode, 0)
            (gate / 'secret-policy.json').unlink()
            self.assertNotEqual(subprocess.run([sys.executable, str(image / 'check.py')],
                                              cwd=source, capture_output=True).returncode, 0)
