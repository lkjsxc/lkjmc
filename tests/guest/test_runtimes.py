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

    def prepare(self, runtime):
        runtime['sha256']=hashlib.sha256(b'fixture installer').hexdigest()
        guest.runtime_configuration(runtime['java'],12288,runtime['software'],runtime)
        artifact=str(uuid.uuid4())
        (guest.CONTROL/'incoming'/artifact).write_bytes(b'fixture installer')
        return dict(job_id=str(uuid.uuid4()),artifact_id=artifact,
                    sha256=runtime['sha256'],runtime=runtime)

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
