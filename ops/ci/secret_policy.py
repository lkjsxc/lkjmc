"""Classify exact reviewed dependency-checksum findings; reject everything else.

A manifest entry names the findings of its first commit (`historical_commit`, `sha256`, `lines`).
When a reviewed manifest is later re-pinned, `revisions` lists the findings that commit added and
`current` the full reviewed findings and hash of the working-tree file.
"""
import hashlib
import json
from pathlib import Path
import subprocess

def load_policy(root):
    """Read the exact checked-out revision's baseline, not an image snapshot."""
    return json.loads((Path(root) / 'ops/ci/secret-policy.json').read_text())

def expectations(spec, historical):
    """(commit, sha256, lines) groups a scan of the working tree or of history must match."""
    if historical:
        groups = [(spec['historical_commit'], spec['sha256'], spec['lines'])]
        groups += [(item['commit'], item['sha256'], item['lines']) for item in spec.get('revisions', [])]
        return groups
    current = spec.get('current', spec)
    return [(None, current['sha256'], current['lines'])]

def classify(findings, policy, root, historical):
    assert policy['schema'] == 1
    expected = {}
    for name, spec in policy['manifests'].items():
        for commit, digest, lines in expectations(spec, historical):
            for line in lines:
                expected[(name, line, commit)] = digest
    seen = set()
    for finding in findings:
        name, line = finding['File'], finding['StartLine']
        if not historical:
            path = Path(name)
            if path.is_absolute():
                name = path.relative_to(root).as_posix()
        commit = finding['Commit'] if historical else None
        key = (name, line, commit)
        assert key in expected and key not in seen
        assert finding['RuleID'] == 'generic-api-key'
        assert finding['StartLine'] == finding['EndLine']
        if historical:
            data = subprocess.check_output(['git', 'show', commit + ':' + name], cwd=root)
        else:
            source = root / name
            assert not source.is_symlink()
            data = source.read_bytes()
        assert hashlib.sha256(data).hexdigest() == expected[key]
        seen.add(key)
    assert seen == set(expected), 'Scanner result differs from the reviewed baseline'
    return {'findings': len(findings), 'reviewed_public_dependency_checksums': len(seen), 'unclassified': 0}
