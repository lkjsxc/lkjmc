"""Runtime provisioning and launch boundaries; installers/systemd are simulated."""
import hashlib
import importlib.util
import io
import json
import os
from pathlib import Path
import tempfile
import threading
from types import SimpleNamespace
import unittest
from unittest.mock import patch
import uuid

REPO = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location('runtime_guest', REPO/'ops/guest/guest.py')
guest = importlib.util.module_from_spec(spec)
spec.loader.exec_module(guest)
CATALOG = json.loads((REPO/'ops/server-runtimes.lock.json').read_text())


class Runtimes(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        for key, value in {'ROOT':self.root/'server','CONTROL':self.root/'control',
                           'CONFIG':self.root/'etc/server.json','FIFO':self.root/'run/console'}.items():
            self.enterContext(patch.object(guest,key,value))
        guest.ROOT.mkdir()
        (guest.CONTROL/'incoming').mkdir(parents=True)
        self.enterContext(patch.object(guest,'server_stopped'))
        self.enterContext(patch.object(guest,'owner'))
        self.enterContext(patch.object(guest.os,'chown'))
        self.enterContext(patch.object(guest.os,'sync'))

    def runtime(self, kind):
        return next(r.copy() for r in CATALOG if r['software']==kind)

    def test_bootstrap_enables_transfers_for_direct_runtimes_with_online_authentication(self):
        runtimes = [r.copy() for r in CATALOG]
        def guest_path(value):
            path = Path(value)
            if path.is_absolute() and not path.is_relative_to(self.root):
                return self.root/'guest-fs'/path.relative_to('/')
            return path
        helper = guest_path(guest.__file__)
        helper.parent.mkdir(parents=True)
        helper.write_text('fixture helper')
        image = guest_path('/etc/lkjmc-guest-image')
        image.parent.mkdir(parents=True, exist_ok=True)
        image.write_text('rebuild-v1')
        guest_path('/etc/systemd/system').mkdir(parents=True)
        for runtime in runtimes:
            with self.subTest(software=runtime['software'], version=runtime['version'], direct=runtime['required_client_mods']):
                guest.CONFIG.unlink(missing_ok=True)
                properties = guest.ROOT/'server.properties'
                properties.unlink(missing_ok=True)
                java = guest_path(f"/opt/lkjmc/java/{runtime['java']}/bin/java")
                java.parent.mkdir(parents=True, exist_ok=True)
                java.touch()
                request = dict(java=runtime['java'], memory_mib=12288, software=runtime['software'],
                               runtime=runtime, forwarding_secret='a'*64, server_id=str(uuid.uuid4()))
                with patch.object(guest, 'Path', side_effect=guest_path), \
                     patch.object(guest.os, 'geteuid', return_value=0), \
                     patch.object(guest.pwd, 'getpwnam'), patch.object(guest, 'systemctl'):
                    self.assertTrue(guest.bootstrap(request)['configured'])
                    props = dict(line.split('=', 1) for line in properties.read_text().splitlines())
                    self.assertEqual(props.get('white-list'), 'false')
                    if runtime['required_client_mods']:
                        self.assertEqual(props.get('accepts-transfers'), 'true')
                        self.assertEqual(props['online-mode'], 'true')
                    else:
                        self.assertNotIn('accepts-transfers', props)
                    self.assertEqual(props['enable-rcon'], 'false')
                    original = properties.read_bytes()
                    guest.bootstrap(request)
                    self.assertEqual(properties.read_bytes(), original)

    def prepare(self, runtime):
        runtime['sha256']=hashlib.sha256(b'fixture installer').hexdigest()
        guest.runtime_configuration(runtime['java'],12288,runtime['software'],runtime)
        artifact=str(uuid.uuid4())
        (guest.CONTROL/'incoming'/artifact).write_bytes(b'fixture installer')
        return dict(job_id=str(uuid.uuid4()),artifact_id=artifact,
                    sha256=runtime['sha256'],runtime=runtime)

    def test_legacy_bootstrap_and_prepared_or_committed_jar_install_resume(self):
        def guest_path(value):
            path = Path(value)
            return self.root/'guest-fs'/path.relative_to('/') if path.is_absolute() and not path.is_relative_to(self.root) else path
        helper = guest_path(guest.__file__)
        helper.parent.mkdir(parents=True)
        helper.write_text('fixture helper')
        image = guest_path('/etc/lkjmc-guest-image')
        image.parent.mkdir(parents=True, exist_ok=True)
        image.write_text('rebuild-v1')
        guest_path('/etc/systemd/system').mkdir(parents=True)
        java = guest_path('/opt/lkjmc/java/25/bin/java')
        java.parent.mkdir(parents=True)
        java.touch()
        guest.CONFIG.parent.mkdir(parents=True)
        # This is the exact pre-descriptor configuration, including its old heap.
        legacy = {'java':25, 'heap_mib':4096-512, 'software':'paper'}
        guest.CONFIG.write_text(json.dumps(legacy))
        original = guest.CONFIG.read_bytes()
        properties = guest.ROOT/'server.properties'
        properties.write_text('online-mode=false\nlevel-name=existing-world\n')
        original_properties = properties.read_bytes()
        bootstrap = dict(server_id=str(uuid.uuid4()), software='paper', memory_mib=4096,
                         java=25, runtime=None, forwarding_secret='a'*64)
        job = str(uuid.uuid4())
        data = b'previously pinned Paper jar'
        (guest.CONTROL/'incoming'/job).write_bytes(data)
        install = dict(job_id=job, artifact_id=job, sha256=hashlib.sha256(data).hexdigest(),
                       kind='jar', path='server.jar', storage_mib=16384)
        atomic = guest.atomic
        def interrupt_commit(path, value):
            if path == guest.receipt_path(job) and value['phase'] == 'committed':
                raise InterruptedError('power loss before committed install receipt')
            atomic(path, value)
        with patch.object(guest, 'Path', side_effect=guest_path), \
             patch.object(guest.os, 'geteuid', return_value=0), \
             patch.object(guest.pwd, 'getpwnam'), patch.object(guest, 'systemctl'):
            self.assertTrue(guest.bootstrap(bootstrap)['configured'])
            with patch.object(guest, 'atomic', side_effect=interrupt_commit):
                with self.assertRaises(InterruptedError):guest.install(install)
            self.assertEqual(json.loads(guest.receipt_path(job).read_text())['phase'], 'prepared')
            for _ in range(2):  # Prepared recovery, then lost-ack committed recovery.
                self.assertTrue(guest.bootstrap(bootstrap)['configured'])
                self.assertEqual(guest.install(install)['effect'], 'committed')
                self.assertEqual(guest.CONFIG.read_bytes(), original)
                self.assertEqual(properties.read_bytes(), original_properties)
                self.assertIn('enabled: true', (guest.ROOT/'config/paper-global.yml').read_text())
                guest.verify_runtime()
                self.assertIn('-Xmx3584M', guest.launch_command(legacy))
        self.assertEqual((guest.ROOT/'server.jar').read_bytes(), data)

    def install_fixture(self, command, **kwargs):
        runtime=json.loads(guest.CONFIG.read_text())['runtime']
        stage=Path(next(arg.split('=',2)[2] for arg in command if arg.startswith('--property=WorkingDirectory=')))
        output=stage/runtime['launch'].get('path','fabric-server-launch.jar')
        output.parent.mkdir(parents=True,exist_ok=True)
        output.write_bytes(b'launch fixture')
        library=stage/'libraries/fixture/library.jar'
        library.parent.mkdir(parents=True,exist_ok=True)
        library.write_bytes(b'library fixture')

    def component_request(self):
        runtime=self.runtime('fabric')
        component={**runtime['components'][0],'sha256':hashlib.sha256(b'fixture component').hexdigest()}
        runtime['components']=[component]
        self.prepare(runtime)
        artifact=str(uuid.uuid4())
        (guest.CONTROL/'incoming'/artifact).write_bytes(b'fixture component')
        return dict(artifact_id=artifact,path=component['path'],sha256=component['sha256'])

    def test_runtime_files_and_directory_entries_are_durable_before_receipts(self):
        for kind in ('paper','forge'):
            with self.subTest(kind=kind):
                guest.CONFIG.unlink(missing_ok=True)
                request=self.prepare(self.runtime(kind))
                events=[];atomic=guest.atomic;fsync=guest.os.fsync
                def sync(fd):
                    fsync(fd)
                    events.append(('sync',Path(os.readlink(f'/proc/self/fd/{fd}'))))
                def persist(path,value):
                    if path==guest.receipt_path(request['job_id']):events.append(('receipt',value['phase']))
                    if path==guest.CONFIG.parent/'runtime-files.json':events.append(('manifest',None))
                    atomic(path,value)
                with patch.object(guest.os,'fsync',side_effect=sync), \
                     patch.object(guest,'atomic',side_effect=persist), \
                     patch.object(guest.subprocess,'run',side_effect=self.install_fixture):
                    guest.runtime_build(request)
                saved=json.loads(guest.receipt_path(request['job_id']).read_text())
                prepared=events.index(('receipt','prepared'))
                manifest=events.index(('manifest',None))
                committed=events.index(('receipt','committed'))
                for base,window in ((Path(saved['stage']),events[:prepared]),
                                    (guest.ROOT,events[prepared:manifest])):
                    positions={path:i for i,(event,path) in enumerate(window) if event=='sync'}
                    for name in saved['files']:
                        path=base/name
                        self.assertIn(path,positions)
                        while path!=guest.ROOT.parent:
                            self.assertIn(path.parent,positions)
                            self.assertLess(positions[path],positions[path.parent])
                            path=path.parent
                self.assertIn(('sync',guest.CONFIG.parent/'runtime-files.json'),events[manifest:committed])

    def test_failed_runtime_flush_never_advances_receipt_and_retry_finishes(self):
        for phase in ('prepared','committed'):
            for directory in (False,True):
                with self.subTest(phase=phase,directory=directory):
                    guest.discard(guest.ROOT);guest.ROOT.mkdir()
                    guest.CONFIG.unlink(missing_ok=True)
                    request=self.prepare(self.runtime('forge'))
                    stage=guest.ROOT.parent/'lkjmc-build'/request['job_id']
                    base=stage if phase=='prepared' else guest.ROOT
                    fail=base/'libraries/fixture'
                    if not directory:fail=fail/'library.jar'
                    fsync=guest.os.fsync
                    def sync(fd):
                        if Path(os.readlink(f'/proc/self/fd/{fd}'))==fail:raise OSError('simulated flush failure')
                        fsync(fd)
                    with patch.object(guest.subprocess,'run',side_effect=self.install_fixture) as install:
                        with patch.object(guest.os,'fsync',side_effect=sync):
                            with self.assertRaisesRegex(OSError,'flush failure'):guest.runtime_build(request)
                        receipt=guest.receipt_path(request['job_id'])
                        if phase=='prepared':self.assertFalse(receipt.exists())
                        else:self.assertEqual(json.loads(receipt.read_text())['phase'],'prepared')
                        self.assertEqual(guest.runtime_build(request)['effect'],'committed')
                        self.assertEqual(install.call_count,2 if phase=='prepared' else 1)
                    guest.verify_runtime()

    def test_runtime_replays_a_partially_published_nested_manifest(self):
        request=self.prepare(self.runtime('forge'))
        replace=guest.os.replace
        def interrupt(source,target):
            replace(source,target)
            if Path(target).is_relative_to(guest.ROOT):raise InterruptedError('power lost after rename')
        with patch.object(guest.subprocess,'run',side_effect=self.install_fixture) as install:
            with patch.object(guest.os,'replace',side_effect=interrupt):
                with self.assertRaises(InterruptedError):guest.runtime_build(request)
            self.assertEqual(json.loads(guest.receipt_path(request['job_id']).read_text())['phase'],'prepared')
            self.assertEqual(guest.runtime_build(request)['effect'],'committed')
            self.assertEqual(install.call_count,1)
        guest.verify_runtime()

    def test_component_partial_copy_or_bad_copy_never_publishes_and_retry_finishes(self):
        request=self.component_request();target=guest.ROOT/request['path']
        for failure in ('interrupted','disk full','checksum'):
            with self.subTest(failure=failure):
                target.unlink(missing_ok=True)
                def copy(source,output):
                    output.write(b'partial component')
                    if failure=='interrupted':raise InterruptedError('interrupted copy')
                    if failure=='disk full':raise OSError('disk full')
                with patch.object(guest.shutil,'copyfileobj',side_effect=copy):
                    with self.assertRaises((OSError,ValueError)):guest.runtime_component(request)
                self.assertFalse(target.exists())
                self.assertEqual(list(target.parent.iterdir()),[])
                self.assertEqual(guest.runtime_component(request)['effect'],'committed')
                self.assertEqual(guest.file_sha(target),request['sha256'])

    def test_component_recovers_orphaned_stage_and_flushes_before_publication(self):
        request=self.component_request();target=guest.ROOT/request['path']
        target.parent.mkdir(parents=True)
        temporary=target.with_name('.lkjmc-component-'+target.name)
        temporary.write_bytes(b'left after process termination')
        fsync=guest.os.fsync;replace=guest.os.replace;events=[]
        def sync(fd):
            fsync(fd);events.append(Path(os.readlink(f'/proc/self/fd/{fd}')))
        def publish(source,destination):
            self.assertEqual(destination,target)
            self.assertEqual(guest.file_sha(Path(source)),request['sha256'])
            self.assertEqual(Path(source).stat().st_mode & 0o777,0o644)
            self.assertIn(Path(source),events)
            replace(source,destination)
            events.clear()
        with patch.object(guest.os,'fsync',side_effect=sync), \
             patch.object(guest.os,'replace',side_effect=publish):
            self.assertEqual(guest.runtime_component(request)['effect'],'committed')
        self.assertEqual(events,[target,target.parent,guest.ROOT,guest.ROOT.parent])
        self.assertEqual(list(target.parent.iterdir()),[target])
        with patch.object(guest.shutil,'copyfileobj') as copy:
            guest.runtime_component(request)
            copy.assert_not_called()
        target.write_bytes(b'conflict')
        with self.assertRaisesRegex(ValueError,'Existing component differs'):guest.runtime_component(request)

    def test_component_flush_or_rename_failure_is_retryable(self):
        request=self.component_request();target=guest.ROOT/request['path']
        for failure in ('stage flush','rename','directory flush'):
            with self.subTest(failure=failure):
                target.unlink(missing_ok=True)
                fsync=guest.os.fsync
                def sync(fd):
                    path=Path(os.readlink(f'/proc/self/fd/{fd}'))
                    if (failure=='stage flush' and path.name.startswith('.lkjmc-component-')) or (failure=='directory flush' and path==target.parent):
                        raise OSError('simulated flush failure')
                    fsync(fd)
                with patch.object(guest.os,'fsync',side_effect=sync):
                    if failure=='rename':
                        with patch.object(guest.os,'replace',side_effect=OSError('rename failed')):
                            with self.assertRaises(OSError):guest.runtime_component(request)
                    else:
                        with self.assertRaises(OSError):guest.runtime_component(request)
                self.assertEqual(target.exists(),failure=='directory flush')
                self.assertEqual(guest.runtime_component(request)['effect'],'committed')
                self.assertEqual(guest.file_sha(target),request['sha256'])

    def test_status_distinguishes_legacy_runner_after_helper_upgrade_from_new_startup(self):
        with patch.object(guest,'systemctl',return_value=SimpleNamespace(stdout='ActiveState=active\nResult=success\n')):
            self.assertIsNone(guest.dispatch('status',{})['ready'])
            guest.FIFO.parent.mkdir(parents=True)
            (guest.FIFO.parent/'startup.json').write_text(json.dumps({'monotonic':guest.time.monotonic()}))
            self.assertIs(guest.dispatch('status',{})['ready'],False)
            (guest.FIFO.parent/'ready').touch()
            self.assertIs(guest.dispatch('status',{})['ready'],True)

    def test_launch_templates_cover_every_pinned_kind_without_shell_expansion(self):
        for runtime in CATALOG:
            command=guest.launch_command({'java':runtime['java'],'heap_mib':10444,'runtime':runtime})
            self.assertEqual(command[0],f'/opt/lkjmc/java/{runtime["java"]}/bin/java')
            self.assertEqual(command[-1],'nogui')
            if runtime['software'] in ('forge','neoforge'):
                self.assertNotIn('-jar',command)
                self.assertIn('@'+runtime['launch']['path'],command)
            elif runtime['software']=='fabric':self.assertIn('fabric-server-launch.jar',command)
            else:self.assertIn('server.jar',command)
        runtime=self.runtime('forge');runtime['launch']={'kind':'argfile','path':'../../escape'}
        with self.assertRaises(ValueError):guest.launch_command({'java':17,'heap_mib':10444,'runtime':runtime})

    def test_memory_headroom_and_descriptor_replay(self):
        runtime=self.runtime('forge')
        guest.runtime_configuration(17,12288,'forge',runtime)
        self.assertEqual(json.loads(guest.CONFIG.read_text())['heap_mib'],10444)
        guest.runtime_configuration(17,12288,'forge',runtime)
        with self.assertRaises(ValueError):guest.runtime_configuration(21,12288,'forge',runtime)

    def test_jar_pin_build_replay_and_corruption_refusal(self):
        request=self.prepare(self.runtime('paper'))
        with patch.object(guest.subprocess,'run') as run:
            self.assertEqual(guest.runtime_build(request)['effect'],'committed')
            run.assert_not_called()
        guest.verify_runtime()
        guest.runtime_build(request)
        (guest.ROOT/'server.jar').write_bytes(b'changed')
        with self.assertRaises(ValueError):guest.runtime_build(request)
        with self.assertRaises(ValueError):guest.verify_runtime()

    def test_installer_runs_in_guest_build_sandbox_with_manifest_and_argfiles(self):
        runtime=self.runtime('forge');request=self.prepare(runtime)
        def install(command,**kwargs):
            self.assertEqual(command[0],'systemd-run')
            self.assertIn('--uid=lkjmc-game',command)
            self.assertIn('--property=CPUQuota=400%',command)
            self.assertIn('--property=ProtectSystem=strict',command)
            self.assertIn('--property=InaccessiblePaths='+str(guest.ROOT)+' '+str(guest.CONTROL)+' '+str(guest.CONFIG.parent),command)
            self.assertIn('--installServer',command)
            self.assertIn('/opt/lkjmc/java/17/bin/java',command)
            self.assertIn('-XX:ActiveProcessorCount=4',command)
            stage=Path(next(arg.split('=',2)[2] for arg in command if arg.startswith('--property=WorkingDirectory=')))
            args=stage/runtime['launch']['path'];args.parent.mkdir(parents=True)
            args.write_text('-cp libraries/pinned.jar\nnet.minecraftforge.bootstrap.ForgeBootstrap')
            (stage/'libraries/pinned.jar').write_bytes(b'library')
            (stage/'run.sh').write_text('java @user_jvm_args.txt @'+runtime['launch']['path'])
            (stage/'user_jvm_args.txt').write_text('# memory is managed by lkjmc')
        old=os.umask(0o077)
        try:
            with patch.object(guest.subprocess,'run',side_effect=install) as run:
                guest.runtime_build(request)
                guest.runtime_build(request)
                self.assertEqual(run.call_count,1)
        finally:os.umask(old)
        manifest=json.loads((guest.CONFIG.parent/'runtime-files.json').read_text())
        self.assertEqual(manifest['files']['libraries/pinned.jar'],hashlib.sha256(b'library').hexdigest())
        self.assertEqual((guest.CONFIG.parent/'runtime-files.json').stat().st_mode & 0o777,0o644)
        for path in (guest.ROOT/'libraries').rglob('*'):
            self.assertEqual(path.stat().st_mode & 0o777,0o755 if path.is_dir() else 0o644)
        guest.verify_runtime()
        (guest.ROOT/'libraries/pinned.jar').write_bytes(b'wrong')
        with self.assertRaises(ValueError):guest.verify_runtime()

    def test_fabric_lets_the_game_unpack_libraries_beside_the_pinned_ones(self):
        # A new Fabric server could not start: Minecraft may not create libraries/com (seen 2026-12-27).
        request=self.prepare({**self.runtime('fabric'),'components':[]})
        with patch.object(guest.subprocess,'run',side_effect=self.install_fixture), \
             patch.object(guest.os,'chown') as chown:
            guest.runtime_build(request)
            guest.runtime_build(request)
        for name in ('libraries','libraries/fixture'):
            path=guest.ROOT/name
            self.assertEqual(path.stat().st_mode & 0o7777,0o1775)
            chown.assert_any_call(path,0,guest.ROOT.stat().st_gid)
        library=guest.ROOT/'libraries/fixture/library.jar'
        self.assertEqual(library.stat().st_mode & 0o7777,0o644)
        chown.assert_any_call(library,0,0)
        guest.verify_runtime()

    def test_installer_can_traverse_fresh_and_existing_build_parent_under_private_umask(self):
        base=guest.ROOT.parent/'lkjmc-build'
        for kind in ('fabric','forge','neoforge'):
            for existing in (False,True):
                with self.subTest(kind=kind,existing=existing):
                    guest.discard(base)
                    guest.CONFIG.unlink(missing_ok=True)
                    request=self.prepare(self.runtime(kind))
                    if existing:base.mkdir(mode=0o700)
                    def install(command,**kwargs):
                        stage=Path(next(arg.split('=',2)[2] for arg in command if arg.startswith('--property=WorkingDirectory=')))
                        # The parent belongs to root; the installer owns only stage.
                        self.assertEqual(base.stat().st_mode & 0o777,0o755)
                        self.assertEqual(stage.stat().st_mode & 0o777,0o700)
                        self.assertEqual((stage/'installer.jar').read_bytes(),b'fixture installer')
                        raise InterruptedError('stop after verifying installer access')
                    old=os.umask(0o077)
                    try:
                        with patch.object(guest.subprocess,'run',side_effect=install) as run:
                            with self.assertRaises(InterruptedError):guest.runtime_build(request)
                            run.assert_called_once()
                    finally:os.umask(old)

    def test_all_pinned_runtime_outputs_reject_file_operations_before_preparation(self):
        for kind in ('paper','purpur','folia','fabric','forge','neoforge'):
            with self.subTest(kind=kind):
                guest.CONFIG.unlink(missing_ok=True)
                runtime=self.runtime(kind)
                upload=self.prepare(runtime)
                # Every allowed installer output must remain immutable to tenant tools.
                for path in ('server.jar','fabric-server-launch.jar','fabric-server-launcher.properties',
                             'libraries/pinned.jar','run.sh','run.bat','user_jvm_args.txt',
                             *(c['path'] for c in runtime['components'])):
                    target=guest.ROOT/path
                    target.parent.mkdir(parents=True,exist_ok=True)
                    for action in ('install','file_write','file_delete','directory_create'):
                        target.write_bytes(b'pinned bytes')
                        request=dict(job_id=str(uuid.uuid4()),path=path,kind='jar',text='changed',
                                     artifact_id=upload['artifact_id'],sha256=upload['sha256'],storage_mib=1024,
                                     expected_sha256=hashlib.sha256(b'pinned bytes').hexdigest())
                        with self.subTest(path=path,action=action):
                            with self.assertRaisesRegex(ValueError,'protected'):
                                guest.dispatch(action,request)
                            self.assertFalse(guest.receipt_path(request['job_id']).exists())
                            self.assertEqual(target.read_bytes(),b'pinned bytes')
                self.assertTrue(guest.protected('SERVER.JAR'))
                self.assertTrue(guest.protected('server.jar/child'))

    def test_unmanaged_custom_server_retains_root_jar_upload_and_file_operations(self):
        guest.runtime_configuration(21,2048,'custom')
        for data in (b'original jar',b'replacement jar'):
            artifact=str(uuid.uuid4())
            (guest.CONTROL/'incoming'/artifact).write_bytes(data)
            request=dict(job_id=str(uuid.uuid4()),artifact_id=artifact,path='server.jar',
                         kind='jar',sha256=hashlib.sha256(data).hexdigest())
            self.assertEqual(guest.dispatch('install',request)['effect'],'committed')
            self.assertEqual((guest.ROOT/'server.jar').read_bytes(),data)
            guest.verify_runtime()
        request=dict(job_id=str(uuid.uuid4()),path='server.jar',text='custom jar',
                     expected_sha256=hashlib.sha256(data).hexdigest())
        self.assertEqual(guest.dispatch('file_write',request)['effect'],'committed')
        self.assertEqual(guest.file_read({'path':'server.jar'})['text'],'custom jar')
        request.update(job_id=str(uuid.uuid4()),expected_sha256=hashlib.sha256(b'custom jar').hexdigest())
        self.assertEqual(guest.dispatch('file_delete',request)['effect'],'committed')
        self.assertFalse((guest.ROOT/'server.jar').exists())

    def test_runner_drains_buffered_exit_diagnostics_before_returning_child_status(self):
        guest.runtime_configuration(21,2048,'custom')
        (guest.ROOT/'server.jar').write_bytes(b'custom jar')
        for code in (0,1):
            with self.subTest(code=code):
                waiting=threading.Event();buffered=threading.Event();release=threading.Event()
                finished=threading.Event();drained=threading.Event()
                result=[];errors=[];journal=io.StringIO()
                prefix='Done (1.0s)! For help, type "help"\n' if code==0 else 'Exception in thread "main"\n'
                def output():
                    yield prefix
                    buffered.set()
                    if not release.wait(5):raise TimeoutError('test output reader was not released')
                    yield 'Exception during shutdown\n'
                    yield 'final diagnostic without newline'
                    drained.set()
                def wait():
                    waiting.set()
                    return code
                child=SimpleNamespace(stdout=output(),wait=wait)
                def run():
                    try:result.append(guest.run())
                    except BaseException as error:errors.append(error)
                    finally:finished.set()
                def console_stream(fd):
                    os.close(fd)
                    return io.StringIO('')
                with patch.object(guest.subprocess,'Popen',return_value=child), \
                     patch.object(guest.sys,'stdout',journal), \
                     patch.object(guest.signal,'signal'), \
                     patch.object(guest.os,'fdopen',side_effect=console_stream):
                    runner=threading.Thread(target=run)
                    runner.start()
                    try:
                        self.assertTrue(waiting.wait(5))
                        self.assertTrue(buffered.wait(5))
                        self.assertFalse(finished.wait(0.1),'runner returned while JVM diagnostics were buffered')
                    finally:
                        release.set()
                        runner.join(5)
                        self.assertTrue(drained.wait(5))
                self.assertFalse(runner.is_alive())
                self.assertEqual(errors,[])
                self.assertEqual(result,[code])
                self.assertEqual(journal.getvalue(),prefix+'Exception during shutdown\nfinal diagnostic without newline')
                self.assertEqual((guest.FIFO.parent/'ready').is_file(),code==0)
                self.assertFalse(guest.FIFO.exists())

    def test_bad_input_pin_never_executes_an_installer(self):
        request=self.prepare(self.runtime('neoforge'))
        (guest.CONTROL/'incoming'/request['artifact_id']).write_bytes(b'wrong')
        with patch.object(guest.subprocess,'run') as run:
            with self.assertRaises(ValueError):guest.runtime_build(request)
            run.assert_not_called()

    def test_fabric_build_pins_both_game_and_loader_and_manages_forwarding_files(self):
        runtime=self.runtime('fabric')
        command=guest.build_command(runtime,Path('/private/installer.jar'))
        self.assertEqual(command[-6:],['server','-mcversion','1.19.4','-loader','0.19.3','-downloadMinecraft'])
        for name in ['config/FabricProxy-Lite.toml','mods/FabricProxy-Lite.jar','libraries','run.sh']:
            self.assertTrue(guest.protected(name))
