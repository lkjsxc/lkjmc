"""Bulk transfer fault tests; no network, source writes, Minecraft, or Incus."""
import gzip
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import struct
import unittest
from unittest.mock import patch
import uuid
import test_guest

guest = test_guest.guest
SPEC = importlib.util.spec_from_file_location('pack', Path(__file__).resolve().parents[2] / 'ops/import_server.py')
packer = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(packer)


def level(version=4189):
    return gzip.compress(b'\x0a\x00\x00\x0a\x00\x04Data\x03\x00\x0bDataVersion' + struct.pack('>i', version) + b'\x00\x00')


class BulkImport(unittest.TestCase):
    setUp = test_guest.GuestFiles.setUp

    def bundle(self, large=False):
        self.source = self.root / 'snapshot'; self.source.mkdir()
        (self.source / 'world/playerdata').mkdir(parents=True)
        (self.source / 'world/level.dat').write_bytes(level())
        (self.source / 'plugins/ledger').mkdir(parents=True)
        (self.source / 'plugins/ledger/economy.sqlite').write_bytes(os.urandom(guest.IMPORT_CHUNK + 17) if large else b'opaque ledger and homes')
        (self.source / 'ops.json').write_text(json.dumps([{'uuid':str(uuid.uuid4()), 'name':'Operator', 'level':4}]))
        (self.source / 'whitelist.json').write_text(json.dumps([{'uuid':str(uuid.UUID(int=2533274790395901)), 'name':'.Bedrock'}]))
        (self.source / 'banned-players.json').write_text('[]')
        (self.source / 'banned-ips.json').write_text('[]')
        (self.source / 'server.properties').write_text('level-name=world\ndifficulty=hard\nwhite-list=true\nonline-mode=true\naccepts-transfers=false\nrcon.password=DO-NOT-APPLY\n')
        (guest.ROOT / 'server.properties').write_text('online-mode=false\nenable-rcon=false\naccepts-transfers=true\nserver-port=25565\ndifficulty=normal\n')
        (self.source / 'server.jar').write_bytes(b'runtime managed elsewhere')
        self.destination = self.root / 'bundle'
        self.digest = packer.pack(self.source, self.destination, 81920, 'runtime:existing-version')
        self.manifest = json.loads((self.destination / 'manifest.json').read_bytes())
        self.request = {'job_id':str(uuid.uuid4()), 'manifest_sha256':self.digest, 'storage_mib':81920, 'runtime_ref':'runtime:existing-version'}
        (guest.CONTROL / 'incoming' / (self.request['job_id'] + '.manifest')).write_bytes((self.destination / 'manifest.json').read_bytes())
        self.enterContext(patch.object(guest.pwd, 'getpwnam', return_value=type('User', (), {'pw_uid':os.getuid(), 'pw_gid':os.getgid()})()))
        return self.request

    def transfer(self, stop=None):
        count = 0
        for i, file in enumerate(self.manifest['files']):
            if not file['chunks']:
                guest.import_chunk({**self.request, 'file':i})
            for j, chunk in enumerate(file['chunks']):
                request = {**self.request, 'file':i, 'chunk':j}
                if not guest.import_chunk({**request, 'probe':True})['present']:
                    data = (self.destination / 'chunks' / chunk['sha256']).read_bytes()
                    (guest.CONTROL / 'incoming' / (self.request['job_id'] + '.chunk')).write_bytes(data)
                    guest.import_chunk(request)
                count += 1
                if stop and count == stop:return

    def test_interrupt_resume_and_preserve_plugin_bytes_properties_and_source(self):
        request = self.bundle(large=True)
        before = {p.relative_to(self.source):p.read_bytes() for p in self.source.rglob('*') if p.is_file()}
        initial = guest.import_begin(request); self.transfer(stop=2)
        self.assertEqual(initial['remaining_bytes'], self.manifest['bytes'])
        progress = guest.import_begin(request)
        self.assertLess(progress['remaining_bytes'], initial['remaining_bytes'])
        self.assertFalse((guest.ROOT / 'world/level.dat').exists())
        guest.import_begin(request); self.transfer()
        self.assertEqual(guest.import_begin(request)['remaining_bytes'], 0)
        result = guest.import_finish(request)
        self.assertEqual(result['worlds'][0]['data_version'], 4189)
        self.assertEqual(result['file_count'], len(self.manifest['files']))
        self.assertEqual(result['excluded'], ['server.jar'])
        self.assertEqual(result['properties']['difficulty'], 'hard')
        self.assertIn('rcon.password', result['ignored_properties'])
        self.assertIn('accepts-transfers', result['ignored_properties'])
        self.assertNotIn('DO-NOT-APPLY', json.dumps(result))
        self.assertEqual(guest.import_finish(request), result)
        for path, data in before.items():self.assertEqual((self.source / path).read_bytes(), data)
        self.assertEqual((guest.ROOT / 'plugins/ledger/economy.sqlite').read_bytes(), before[Path('plugins/ledger/economy.sqlite')])
        self.assertIn('online-mode=false', (guest.ROOT / 'server.properties').read_text())
        self.assertIn('accepts-transfers=true', (guest.ROOT / 'server.properties').read_text())
        with self.assertRaises(ValueError):guest.dispatch('start', {})
        guest.dispatch('import_release', request)
        self.assertFalse((guest.CONTROL / 'import-block.json').exists())

    def test_corrupt_chunk_is_rejected_then_resume_repairs_partial_bytes(self):
        request = self.bundle(); guest.import_begin(request)
        i = next(i for i, f in enumerate(self.manifest['files']) if f['chunks'])
        file = self.manifest['files'][i]; chunk = file['chunks'][0]
        incoming = guest.CONTROL / 'incoming' / (request['job_id'] + '.chunk')
        incoming.write_bytes(b'x' * chunk['bytes'])
        with self.assertRaisesRegex(ValueError, 'checksum'):guest.import_chunk({**request, 'file':i, 'chunk':0})
        self.transfer()
        stage = guest.CONTROL / 'imports' / request['job_id'] / 'tree' / file['path']
        stage.write_bytes(b'x' * file['bytes'])
        with self.assertRaisesRegex(ValueError, 'mismatch'):guest.import_finish(request)
        self.transfer(); self.assertTrue(guest.import_finish(request)['verified'])

    def test_release_retry_after_start_does_not_require_a_stopped_game(self):
        request = self.bundle(); guest.import_begin(request); self.transfer()
        guest.import_finish(request)
        guest.dispatch('import_release', request)
        with patch.object(guest, 'server_stopped', side_effect=ValueError('game is running')) as stopped:
            self.assertEqual(guest.dispatch('import_release', request), {'released':True})
            stopped.assert_not_called()

    def test_present_barrier_requires_stopped_game_matching_job_and_verification(self):
        request = self.bundle(); guest.import_begin(request)
        marker = guest.CONTROL / 'import-block.json'
        with patch.object(guest, 'server_stopped', side_effect=ValueError('game is running')):
            with self.assertRaisesRegex(ValueError, 'game is running'):
                guest.dispatch('import_release', request)
        with self.assertRaisesRegex(ValueError, 'Another import'):
            guest.dispatch('import_release', {'job_id':str(uuid.uuid4())})
        with self.assertRaisesRegex(ValueError, 'incomplete'):
            guest.dispatch('import_release', request)
        self.assertTrue(marker.exists())

    def test_restore_releases_snapshot_import_only_when_its_own_receipt_is_verified(self):
        request = self.bundle(); guest.import_begin(request); self.transfer()
        marker = guest.CONTROL / 'import-block.json'
        receipt = guest.CONTROL / 'imports' / request['job_id'] / 'receipt.json'
        for phase in ('receiving', 'committing'):
            with self.subTest(phase=phase):
                original = json.loads(receipt.read_bytes())
                receipt.write_text(json.dumps({**original, 'phase':phase}))
                with self.assertRaisesRegex(ValueError, 'incomplete'):
                    guest.dispatch('import_restore_release', {})
                self.assertTrue(marker.exists())
        receipt.write_text(json.dumps({**original, 'phase':'receiving'}))
        guest.import_finish(request)
        # Core still names a later import; ordinary starts cannot release this one.
        with self.assertRaisesRegex(ValueError, 'Another import'):
            guest.dispatch('import_release', {'job_id':str(uuid.uuid4())})
        with patch.object(guest, 'server_stopped', side_effect=ValueError('game is running')):
            with self.assertRaisesRegex(ValueError, 'game is running'):
                guest.dispatch('import_restore_release', {})
        self.assertTrue(marker.exists())
        with patch.object(guest, 'systemctl') as service:
            self.assertEqual(guest.dispatch('import_restore_release', {}), {'released':True})
            service.assert_not_called()
        self.assertFalse(marker.exists())
        with patch.object(guest, 'server_stopped', side_effect=ValueError('game is running')) as stopped:
            self.assertEqual(guest.dispatch('import_restore_release', {}), {'released':True})
            stopped.assert_not_called()

    def test_complete_report_is_bounded_before_any_destination_changes(self):
        request = self.bundle()
        # Valid excluded paths fit the manifest limit, but exceed the stdout limit.
        self.manifest['excluded'] = [f'.{i:05d}-' + 'x' * 200 for i in range(30000)]
        raw = json.dumps(self.manifest).encode()
        self.assertLess(len(raw), guest.IMPORT_MANIFEST_MAX)
        request['manifest_sha256'] = hashlib.sha256(raw).hexdigest()
        (guest.CONTROL / 'incoming' / (request['job_id'] + '.manifest')).write_bytes(raw)
        before = (guest.ROOT / 'server.properties').read_bytes()
        guest.import_begin(request); self.transfer()
        for _ in range(2):
            with self.assertRaisesRegex(ValueError, 'report exceeds metadata bound'):
                guest.import_finish(request)
            saved = json.loads((guest.CONTROL / 'imports' / request['job_id'] / 'receipt.json').read_bytes())
            self.assertEqual(saved['phase'], 'receiving')
            self.assertFalse((guest.ROOT / 'world').exists())
            self.assertFalse((guest.ROOT / 'plugins').exists())
            self.assertEqual((guest.ROOT / 'server.properties').read_bytes(), before)

    def test_report_bound_includes_the_result_envelope(self):
        request = self.bundle(); guest.import_begin(request); self.transfer()
        base = guest.CONTROL / 'imports' / request['job_id']
        result = guest.import_finish(request)
        self.assertLessEqual(len((json.dumps(result, ensure_ascii=False) + '\n').encode()), 1024 * 1024)
        # Exercise the same guard during recovery of a verified receipt.
        manifest = json.loads((base / 'manifest.json').read_bytes())
        report_size = len((json.dumps(result, ensure_ascii=False) + '\n').encode())
        # Exclusions alone fit; their complete result envelope exceeds the limit.
        old_size = len(json.dumps(result['excluded'], ensure_ascii=False).encode())
        manifest['excluded'] = ['.' + f'{i:05d}-' + 'x' * 193 for i in range(5000)]
        remaining = 1024 * 1024 - report_size + old_size - len(json.dumps(manifest['excluded']).encode())
        manifest['excluded'].extend('.' + 'x' * 199 for _ in range(remaining // 204))
        remaining = 1024 * 1024 - report_size + old_size - len(json.dumps(manifest['excluded']).encode())
        if remaining < 5:
            manifest['excluded'].pop()
            remaining += 204
        manifest['excluded'].append('.' + 'x' * (remaining - 5))
        self.assertLess(len(json.dumps(manifest['excluded']).encode()), 1024 * 1024)
        (base / 'manifest.json').write_text(json.dumps(manifest))
        accepted = guest.import_finish(request)
        self.assertEqual(len((json.dumps(accepted, ensure_ascii=False) + '\n').encode()), 1024 * 1024)
        self.assertEqual(guest.import_finish(request), accepted)
        manifest['excluded'][-1] += 'x'
        (base / 'manifest.json').write_text(json.dumps(manifest))
        with self.assertRaisesRegex(ValueError, 'report exceeds metadata bound'):
            guest.import_finish(request)

    def test_manifest_mismatch_limits_and_unsafe_paths_fail_closed(self):
        request = self.bundle()
        with self.assertRaisesRegex(ValueError, 'checksum'):guest.import_begin({**request, 'manifest_sha256':'0'*64})
        guest.import_begin(request)
        with self.assertRaisesRegex(ValueError, 'runtime'):guest.import_begin({**request, 'runtime_ref':'changed'})
        changed = {**self.manifest, 'bytes':self.manifest['bytes']+1}
        with self.assertRaises(ValueError):guest.import_manifest(changed, 81920, request['runtime_ref'])
        with self.assertRaises(ValueError):guest.import_manifest(self.manifest, 0, request['runtime_ref'])
        for name in ('../escape', '/escape', 'plugins/lkjmc-control/key', 'a/./b'):
            changed = json.loads(json.dumps(self.manifest)); changed['files'][0]['path']=name
            with self.subTest(path=name), self.assertRaises(ValueError):guest.import_manifest(changed, 81920, request['runtime_ref'])
        (self.source / 'link').symlink_to(self.root)
        with self.assertRaises((ValueError, OSError)):packer.pack(self.source, self.root / 'second', 81920, request['runtime_ref'])

    def test_resumes_after_each_commit_rename_and_detects_later_corruption(self):
        request = self.bundle(); guest.import_begin(request); self.transfer()
        original = guest.os.rename
        interrupted = False
        def crash(*args, **kwargs):
            nonlocal interrupted
            original(*args, **kwargs)
            if not interrupted and kwargs.get('dst_dir_fd') is not None:
                interrupted = True
                raise test_guest.PowerLoss()
        with patch.object(guest.os, 'rename', crash), self.assertRaises(test_guest.PowerLoss):guest.import_finish(request)
        result = guest.import_finish(request)
        self.assertEqual(guest.import_finish(request), result)
        (guest.ROOT / 'world/level.dat').write_bytes(b'corrupted')
        with self.assertRaises(ValueError):guest.import_finish(request)

    def test_50_gib_manifest_is_not_subject_to_browser_limit(self):
        checksum = 'a' * 64
        size = 55 * 1024**3
        files = [{'path':'world/region/large.mca', 'bytes':size, 'sha256':checksum,
                  'chunks':[{'sha256':checksum, 'bytes':guest.IMPORT_CHUNK}] * (size // guest.IMPORT_CHUNK)},
                 {'path':'world/level.dat', 'bytes':0, 'sha256':hashlib.sha256(b'').hexdigest(), 'chunks':[]}]
        value = {'schema':1, 'runtime_ref':'runtime:old', 'bytes':size, 'directories':['world','world/region'], 'files':files, 'excluded':[]}
        guest.import_manifest(value, 81920, 'runtime:old')
        with self.assertRaises(ValueError):guest.import_manifest(value, 32768, 'runtime:old')

    def test_nbt_and_properties_must_be_readable_and_typed(self):
        path = self.root / 'level.dat'; path.write_bytes(level())
        self.assertEqual(guest.import_dataversion(path), 4189)
        # Minecraft's Java properties contain escaped colons, Unicode and continuations.
        values, ignored = guest.import_properties(b'level-type=minecraft\\:normal\nmotd=Hello\\u0020world\\nsecond line\nresource-pack=https\\://example.invalid\n')
        self.assertEqual(values['level-type'], 'minecraft:normal')
        self.assertEqual(values['motd'], 'Hello world\nsecond line')
        self.assertEqual(ignored, ['resource-pack'])
        encoded = ('\n'.join(k+'='+guest.import_property_encode(v) for k,v in values.items())+'\n').encode()
        self.assertEqual(guest.import_properties(encoded)[0], values)

        for data in (b'not gzip', gzip.compress(b'\x0a\x00\x00\x00'), level()[:-8]):
            path.write_bytes(data)
            with self.assertRaises((ValueError, EOFError, OSError)):guest.import_dataversion(path)
        for data in (b'view-distance=999', b'pvp=maybe', b'difficulty=hard\ndifficulty=easy', b'level-name=../escape'):
            with self.assertRaises(ValueError):guest.import_properties(data)
