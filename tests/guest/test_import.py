"""Bulk transfer fault tests; no network, source writes, Minecraft, or Incus."""
import gzip
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import struct
import tracemalloc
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
        guest.runtime_configuration(25, 8192, 'paper')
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
        (self.source / 'user_jvm_args.txt').write_text('-Xms1G -Xmx2G -XX:+UseG1GC')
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

    def measure_import(self, operation, request):
        if not tracemalloc.is_tracing():
            tracemalloc.start()
            self.addCleanup(tracemalloc.stop)
        before = tracemalloc.get_traced_memory()[0]
        tracemalloc.reset_peak()
        result = operation(request)
        peak = tracemalloc.get_traced_memory()[1] - before
        return result, peak

    def test_repair_releases_rejected_chunk_before_reading_replacement(self):
        request = self.bundle(large=True)
        guest.import_begin(request)
        i = next(i for i, f in enumerate(self.manifest['files']) if f['bytes'] > guest.IMPORT_CHUNK)
        file = self.manifest['files'][i]
        stage = guest.CONTROL / 'imports' / request['job_id'] / 'tree' / file['path']
        stage.parent.mkdir(parents=True)
        stage.write_bytes(b'x' * guest.IMPORT_CHUNK)
        incoming = guest.CONTROL / 'incoming' / (request['job_id'] + '.chunk')
        expected = (self.destination / 'chunks' / file['chunks'][0]['sha256']).read_bytes()
        incoming.write_bytes(expected)

        result, peak = self.measure_import(guest.import_chunk, {**request, 'file':i, 'chunk':0})
        self.assertEqual(result, {'present':True})
        self.assertEqual(stage.read_bytes(), expected)
        self.assertFalse(incoming.exists())
        self.assertLess(peak, guest.IMPORT_CHUNK + (1 << 20))

    def test_resume_releases_manifest_and_chunks_between_reads(self):
        request = self.bundle()
        block = b'x' * guest.IMPORT_CHUNK
        tail = b'last chunk'
        def part(data):
            return {'bytes':len(data), 'sha256':hashlib.sha256(data).hexdigest()}

        digest = hashlib.sha256()
        for _ in range(3):
            digest.update(block)
        digest.update(tail)
        size = 3 * len(block) + len(tail)
        files = [
            {'path':'world/level.dat', 'bytes':size, 'sha256':digest.hexdigest(),
             'chunks':[part(block)] * 3 + [part(tail)]},
            {'path':'partial', **part(tail), 'chunks':[part(tail)]},
            {'path':'absent', **part(block), 'chunks':[part(block)]},
        ]
        total = sum(file['bytes'] for file in files)
        # Valid JSON padding makes a retained raw manifest visible at the first read.
        raw = json.dumps({**self.manifest, 'files':files, 'bytes':total}).encode() + b' ' * (2 << 20)
        request['manifest_sha256'] = hashlib.sha256(raw).hexdigest()
        (guest.CONTROL / 'incoming' / (request['job_id'] + '.manifest')).write_bytes(raw)
        self.assertEqual(guest.import_begin(request)['remaining_bytes'], total)
        tree = guest.CONTROL / 'imports' / request['job_id'] / 'tree'
        (tree / 'world').mkdir()
        with (tree / 'world/level.dat').open('wb') as stream:
            stream.write(block)
            stream.seek(len(block), os.SEEK_CUR)  # Sparse second chunk.
            stream.write(block)
            stream.write(b'!' * len(tail))
        (tree / 'partial').write_bytes(tail[:-1])

        result, peak = self.measure_import(guest.import_begin, request)
        self.assertEqual(result, {'ready':True, 'phase':'receiving',
                                  'remaining_bytes':2 * len(block) + 2 * len(tail)})
        # Allow a MiB for metadata and I/O above one full chunk.
        self.assertLess(peak, guest.IMPORT_CHUNK + (1 << 20))

    def test_begin_refusals_and_verified_receipt(self):
        request = self.bundle()
        base = guest.CONTROL / 'imports' / request['job_id']
        with patch.object(guest.shutil, 'disk_usage') as usage:
            usage.return_value.free = self.manifest['bytes'] + (64 << 20) - 1
            with self.assertRaisesRegex(ValueError, 'checksum'):
                guest.import_begin({**request, 'manifest_sha256':'0' * 64})
            usage.assert_not_called()
            with self.assertRaisesRegex(ValueError, 'insufficient space'):
                guest.import_begin(request)
            self.assertEqual(list(base.iterdir()), [])
            usage.return_value.free += 1
            initial = guest.import_begin(request)
            usage.reset_mock()
            usage.return_value.free = 0
            self.assertEqual(guest.import_begin(request), initial)
            receipt = base / 'receipt.json'
            saved = json.loads(receipt.read_bytes())
            saved['phase'] = 'verified'
            receipt.write_text(json.dumps(saved))
            self.assertEqual(guest.import_begin(request),
                             {'ready':True, 'phase':'verified', 'remaining_bytes':0})
            self.assertEqual(json.loads(receipt.read_bytes()), saved)
            usage.assert_not_called()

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
        self.assertTrue(any(o['key']=='rcon.password' for o in result['overrides']))
        self.assertTrue(any(o['key']=='accepts-transfers' for o in result['overrides']))
        self.assertNotIn('DO-NOT-APPLY', json.dumps(result))
        self.assertEqual(guest.import_finish(request), result)
        for path, data in before.items():self.assertEqual((self.source / path).read_bytes(), data)
        self.assertEqual((guest.ROOT / 'plugins/ledger/economy.sqlite').read_bytes(), before[Path('plugins/ledger/economy.sqlite')])
        self.assertIn('online-mode=false', (guest.ROOT / 'server.properties').read_text())
        self.assertIn('accepts-transfers=true', (guest.ROOT / 'server.properties').read_text())
        with self.assertRaises(ValueError):guest.dispatch('start', {})
        guest.dispatch('import_release', request)
        self.assertFalse((guest.CONTROL / 'import-block.json').exists())

    def test_complete_settings_and_managed_yaml_overrides_survive_retry(self):
        request = self.bundle()
        # Repack a fresh immutable bundle after adding source configuration.
        (self.source / 'config').mkdir()
        (self.source / 'config/paper-global.yml').write_text('chunk-system:\n  worker-threads: 3\nproxies:\n  velocity:\n    enabled: false\n    secret: source-private-fixture\n')
        (guest.ROOT / 'config').mkdir()
        (guest.ROOT / 'config/paper-global.yml').write_text('proxies:\n  velocity:\n    enabled: true\n    online-mode: true\n    secret: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n')
        (self.source / 'world/paper-world.yml').write_text('entities: {spawning: {per-player-mob-spawns: false}}\n')
        (self.source / 'commands.yml').write_text('aliases: {greet: [say hello]}\n')
        (self.source / 'permissions.yml').write_text('# intentionally empty\n')
        (self.source / 'help.yml').write_text('topics: {welcome: {shortText: Hello}}\n')
        (self.source / 'purpur.yml').write_text('settings: {use-alternate-keepalive: true}\n')
        (self.source / 'bukkit.yml').write_text('settings:\n  allow-end: false\n')
        (self.source / 'spigot.yml').write_text('settings:\n  bungeecord: true\nworld-settings:\n  default:\n    mob-spawn-range: 6\n')
        (self.source / 'user_jvm_args.txt').write_text('-Xms2G -Xmx4G -XX:+UseG1GC -Dexample=value')
        with (self.source / 'server.properties').open('a') as out:out.write('resource-pack=https://example.invalid/pack\ncustom-plugin-option=preserved\n')
        self.destination = self.root / 'new-bundle'
        request['manifest_sha256'] = packer.pack(self.source, self.destination, 81920, request['runtime_ref'])
        self.manifest = json.loads((self.destination / 'manifest.json').read_bytes())
        (guest.CONTROL / 'incoming' / (request['job_id'] + '.manifest')).write_bytes((self.destination / 'manifest.json').read_bytes())
        guest.import_begin(request); self.transfer()
        result = guest.import_finish(request)
        self.assertEqual(guest.import_finish(request), result)
        self.assertEqual(result['settings']['properties']['custom-plugin-option'], 'preserved')
        self.assertFalse(result['settings']['configs']['world/paper-world.yml']['entities']['spawning']['per-player-mob-spawns'])
        self.assertEqual(result['settings']['configs']['permissions.yml'], {})
        self.assertEqual(result['settings']['configs']['commands.yml']['aliases']['greet'], ['say hello'])
        self.assertEqual(result['settings']['jvm_args'], ['-Xms2G','-Xmx4G','-XX:+UseG1GC','-Dexample=value'])
        self.assertIn('-Xmx4G', guest.launch_command(json.loads(guest.CONFIG.read_text())))
        installed = guest.import_yaml((guest.ROOT / 'config/paper-global.yml').read_bytes())
        self.assertEqual(installed['chunk-system']['worker-threads'], 3)
        self.assertTrue(installed['proxies']['velocity']['enabled'])
        guest.verify_managed_auth((guest.ROOT/'server.properties').read_text(),(guest.ROOT/'config/paper-global.yml').read_text())
        self.assertEqual(installed['proxies']['velocity']['secret'], 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa')
        self.assertNotIn('private-fixture', json.dumps(result))
        self.assertNotIn('a'*64,json.dumps(result))
        self.assertFalse(guest.import_yaml((guest.ROOT / 'spigot.yml').read_bytes())['settings']['bungeecord'])
        self.assertTrue((guest.CONTROL / 'imports' / request['job_id'] / 'source/config/paper-global.yml').exists())
        (guest.ROOT / 'server.properties').write_text('custom-plugin-option=changed\n')
        with self.assertRaises(ValueError):guest.import_finish(request)

    def test_ambiguous_yaml_and_unsafe_or_oversized_jvm_fail(self):
        for raw in (b'a: 1\na: 2', b'a: &x {}\nb: *x', b'!!python/object:bad {}'):
            with self.assertRaises(Exception):guest.import_yaml(raw)
        for args in (['-Xms2G','-Xmx1G'], ['-Xms1G','-Xmx20G'], ['@args'], ['-Xms1G','-Xmx2G','-jar']):
            with self.assertRaises(ValueError):guest.validate_jvm_args(args, 4096)

    def test_settings_are_stopped_only_preserve_managed_keys_and_resume_partial_apply(self):
        guest.runtime_configuration(25,8192,'paper')
        (guest.ROOT/'server.properties').write_text('online-mode=false\nserver-port=25565\ndifficulty=easy\n')
        (guest.ROOT/'config').mkdir()
        (guest.ROOT/'config/paper-global.yml').write_text('proxies: {velocity: {enabled: true, secret: private-fixture}}\n')
        settings={'properties':{'difficulty':'hard','custom':'preserved'},'configs':{'config/paper-global.yml':{'chunk-system':{'worker-threads':4}}},'jvm_args':['-Xms1G','-Xmx2G']}
        request={'revision':1,'settings':settings}
        real=guest.mutation
        calls=0
        def crash(*args,**kwargs):
            nonlocal calls
            result=real(*args,**kwargs);calls+=1
            if calls==1:raise test_guest.PowerLoss()
            return result
        with patch.object(guest,'mutation',crash),self.assertRaises(test_guest.PowerLoss):guest.settings_apply(request)
        self.assertEqual(guest.settings_apply(request),{'applied_revision':1})
        self.assertEqual(guest.settings_apply(request),{'applied_revision':1})
        values,_=guest.import_properties((guest.ROOT/'server.properties').read_bytes())
        self.assertEqual(values,{'online-mode':'false','server-port':'25565','difficulty':'hard','custom':'preserved'})
        value=guest.import_yaml((guest.ROOT/'config/paper-global.yml').read_bytes())
        self.assertEqual(value['proxies']['velocity']['secret'],'private-fixture')
        with self.assertRaises(ValueError):guest.settings_apply({'revision':1,'settings':{**settings,'jvm_args':None}})
        with patch.object(guest,'server_stopped',side_effect=ValueError('running')):
            with self.assertRaises(ValueError):guest.settings_apply({'revision':2,'settings':settings})
        for bad in ({**settings,'properties':{'online-mode':'true'}},{**settings,'configs':{'spigot.yml':{'settings':{'bungeecord':True}}}}):
            with self.assertRaises(ValueError):guest.settings_apply({'revision':2,'settings':bad})

    def test_packer_requires_explicit_complete_launch_settings(self):
        self.bundle()
        (self.source/'user_jvm_args.txt').unlink()
        with self.assertRaisesRegex(ValueError,'explicit'):
            packer.pack(self.source,self.root/'no-launch',81920,'runtime:existing-version')
        for args in (['-Xmx2G'],['-Xms1G','-Xmx2G','--module=other/main']):
            with self.assertRaises(ValueError):packer.pack(self.source,self.root/uuid.uuid4().hex,81920,'runtime:existing-version',args)
        packer.pack(self.source,self.root/'explicit-launch',81920,'runtime:existing-version',['-Xms1G','-Xmx2G'])
        values,_=guest.import_properties('custom=first\u2028second\u0085third\n'.encode())
        self.assertEqual(values['custom'],'first\u2028second\u0085third')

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
        value = {'schema':2, 'jvm_args':['-Xms1G','-Xmx2G'], 'runtime_ref':'runtime:old', 'bytes':size, 'directories':['world','world/region'], 'files':files, 'excluded':[]}
        guest.import_manifest(value, 81920, 'runtime:old')
        with self.assertRaises(ValueError):guest.import_manifest(value, 32768, 'runtime:old')

    def test_nbt_and_properties_must_be_readable_and_typed(self):
        path = self.root / 'level.dat'; path.write_bytes(level())
        self.assertEqual(guest.import_dataversion(path), 4189)
        # Minecraft's Java properties contain escaped colons, Unicode and continuations.
        values, ignored = guest.import_properties(b'level-type=minecraft\\:normal\nmotd=Hello\\u0020world\\nsecond line\nresource-pack=https\\://example.invalid\n')
        self.assertEqual(values['level-type'], 'minecraft:normal')
        self.assertEqual(values['motd'], 'Hello world\nsecond line')
        self.assertEqual(ignored, [])
        self.assertEqual(values['resource-pack'], 'https://example.invalid')
        encoded = ('\n'.join(k+'='+guest.import_property_encode(v) for k,v in values.items())+'\n').encode()
        self.assertEqual(guest.import_properties(encoded)[0], values)

        for data in (b'not gzip', gzip.compress(b'\x0a\x00\x00\x00'), level()[:-8]):
            path.write_bytes(data)
            with self.assertRaises((ValueError, EOFError, OSError)):guest.import_dataversion(path)
        for data in (b'view-distance=999', b'pvp=maybe', b'difficulty=hard\ndifficulty=easy', b'level-name=../escape'):
            with self.assertRaises(ValueError):guest.import_properties(data)
