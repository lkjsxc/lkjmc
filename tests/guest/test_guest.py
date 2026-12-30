"""Filesystem fault tests. Does not run Incus, systemd, Java, or a production guest."""
import contextlib
import hashlib
import fcntl
import threading
import time
import importlib.util
import io
import json
import os
from pathlib import Path
import tarfile
import tempfile
import unittest
from unittest.mock import patch
import uuid
import weakref
from types import SimpleNamespace
import zipfile
import sys

# The accepted offline runner predates python3-yaml. Use the pinned upstream
# pure-Python parser for these filesystem tests; production still requires PyYAML 6.
_yaml_root = Path(__file__).resolve().parents[1] / "vendor/pyyaml"
_yaml_pin = json.loads((_yaml_root / "provenance.json").read_text())
for _item in _yaml_pin["files"]:
    assert hashlib.sha256((_yaml_root / _item["path"]).read_bytes()).hexdigest() == _item["sha256"]
sys.path.insert(0, str(_yaml_root))

spec = importlib.util.spec_from_file_location(
    "guest", Path(__file__).resolve().parents[2] / "ops/guest/guest.py"
)
guest = importlib.util.module_from_spec(spec)
spec.loader.exec_module(guest)


class GuestLock(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix="lkjmc-lock-test-")
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.enterContext(patch.object(guest, "CONTROL", self.root))
        self.fd = os.open(self.root / "operations.lock", os.O_RDWR | os.O_CREAT, 0o600)
        self.addCleanup(os.close, self.fd)
        fcntl.flock(self.fd, fcntl.LOCK_EX | fcntl.LOCK_NB)

    def test_brief_observer_contention_waits_then_keeps_exclusive_lock(self):
        release = threading.Timer(0.05, lambda: fcntl.flock(self.fd, fcntl.LOCK_UN))
        release.start()
        self.addCleanup(release.join)
        with guest.guest_lock():
            with self.assertRaises(BlockingIOError):
                fcntl.flock(self.fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        fcntl.flock(self.fd, fcntl.LOCK_EX | fcntl.LOCK_NB)

    def test_long_contention_is_bounded_and_does_not_enter_operation(self):
        entered = False
        started = time.monotonic()
        with patch.object(guest, "GUEST_LOCK_WAIT_SECONDS", 0.05):
            with self.assertRaisesRegex(ValueError, "Another guest operation is still running"):
                with guest.guest_lock():
                    entered = True
        self.assertFalse(entered)
        self.assertLess(time.monotonic() - started, 1.0)
        fcntl.flock(self.fd, fcntl.LOCK_UN)
        with guest.guest_lock():
            pass


class PowerLoss(BaseException):
    pass


class GuestFiles(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix="lkjmc-guest-test-")
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        for key, value in {
            "ROOT": self.root / "server",
            "CONTROL": self.root / "control",
            "FIFO": self.root / "console",
            "CONFIG": self.root / "etc/lkjmc/server.json",
        }.items():
            self.enterContext(patch.object(guest, key, value))
        guest.ROOT.mkdir()
        (guest.CONTROL / "incoming").mkdir(parents=True)
        self.enterContext(patch.object(guest, "server_stopped"))
        self.enterContext(patch.object(guest, "owner"))
        self.enterContext(patch.object(guest.os, "sync"))

    def test_launcher_never_reads_private_control_storage_and_start_enforces_barriers(self):
        guest.runtime_configuration(25, 2048, 'paper')
        (guest.ROOT / 'server.jar').write_bytes(b'fixture')
        original_exists = Path.exists
        original_open = os.open
        def launcher_open(path, *args, **kwargs):
            # Keep startup marker fsyncs real; only the mocked FIFO uses a fake fd.
            if path == guest.FIFO:return 123
            return original_open(path, *args, **kwargs)
        def unprivileged_exists(path):
            if path.is_relative_to(guest.CONTROL):
                raise PermissionError('private root-owned control storage')
            return original_exists(path)
        with patch.object(Path, 'exists', unprivileged_exists), \
             patch.object(guest.os, 'mkfifo'), patch.object(guest.os, 'open', side_effect=launcher_open), \
             patch.object(guest.threading, 'Thread'), patch.object(guest.signal, 'signal'), \
             patch.object(guest.subprocess, 'Popen') as process:
            process.return_value.wait.return_value = 0
            self.assertEqual(guest.run(), 0)
            process.assert_called_once()
        self.assertIn('monotonic', json.loads((guest.FIFO.parent / 'startup.json').read_text()))
        for marker in ('import-block.json', 'inspection.json'):
            with self.subTest(marker=marker), patch.object(guest, 'systemctl') as service:
                path = guest.CONTROL / marker
                path.write_text('{}')
                with self.assertRaises(ValueError):guest.dispatch('start', {})
                service.assert_not_called()
                path.unlink()

    def test_inspection_release_retry_with_no_marker_does_not_require_stopped_game(self):
        with patch.object(guest, 'server_stopped', side_effect=ValueError('game is running')) as stopped:
            self.assertEqual(guest.dispatch('inspection_release', {}), {'released':True})
            stopped.assert_not_called()
        (guest.CONTROL / 'inspection.json').write_text('{}')
        with patch.object(guest, 'server_stopped', side_effect=ValueError('game is running')):
            with self.assertRaises(ValueError):guest.dispatch('inspection_release', {})
        self.assertTrue((guest.CONTROL / 'inspection.json').exists())

    def test_runtime_is_readable_under_private_bootstrap_umask_without_exposing_credentials(self):
        old = os.umask(0o077)
        try:
            guest.runtime_configuration(25, 2048, 'paper')
            token = guest.CONFIG.parent / 'role-token'
            token.write_text('private fixture')
            self.assertEqual(token.stat().st_mode & 0o777, 0o600)
            original = guest.CONFIG.read_bytes()
            guest.runtime_configuration(17, 4096, 'custom')
            self.assertEqual(guest.CONFIG.read_bytes(), original)
            self.assertEqual(guest.CONFIG.parent.stat().st_mode & 0o777, 0o755)
            self.assertEqual(guest.CONFIG.stat().st_mode & 0o777, 0o644)
            self.assertEqual(token.stat().st_mode & 0o777, 0o600)
        finally:
            os.umask(old)

    def test_runtime_configuration_rejects_symlinks(self):
        guest.CONFIG.parent.mkdir(parents=True)
        target = self.root / 'untouched'
        target.write_text('original')
        guest.CONFIG.symlink_to(target)
        with self.assertRaises(ValueError):
            guest.runtime_configuration(25, 2048, 'paper')
        self.assertEqual(target.read_text(), 'original')

    def archive(self, members, *, tar=False):
        path = self.root / str(uuid.uuid4())
        if tar:
            with tarfile.open(path, "w") as archive:
                for name, data in members:
                    entry = tarfile.TarInfo(name)
                    entry.size = len(data)
                    archive.addfile(entry, io.BytesIO(data))
        else:
            with zipfile.ZipFile(path, "w") as archive:
                for name, data in members:
                    archive.writestr(name, data)
        return path

    def request(self, data=b"new server jar", kind="jar", target="server.jar"):
        artifact = str(uuid.uuid4())
        source = guest.CONTROL / "incoming" / artifact
        source.write_bytes(data)
        return dict(job_id=str(uuid.uuid4()), artifact_id=artifact,
                    sha256=hashlib.sha256(data).hexdigest(), kind=kind,
                    path=target, storage_mib=1024)

    def test_snapshot_releases_visited_names_before_descending_in_digest_order(self):
        world = guest.ROOT / "world"
        (world / "z").mkdir(parents=True)
        (world / "a").write_bytes(b"A")
        (world / "b").write_bytes(b"B")

        class Name(str):
            pass

        visited = weakref.WeakSet()

        def entries():
            for name in ("b", "a", "z"):
                child = Name(name)
                if name != "z":
                    visited.add(child)
                yield SimpleNamespace(name=child)

        def scans():
            yield contextlib.nullcontext(entries())
            # Opening z must not retain either file name in the parent.
            self.assertEqual(len(visited), 0)
            yield contextlib.nullcontext(())

        with guest.root_fd() as root, patch.object(guest.os, "scandir", side_effect=scans()):
            snapshot = guest.snapshot(root, "world", tree=True)
        expected = (b"D\0F/a\0" + hashlib.sha256(b"A").digest()
                    + b"F/b\0" + hashlib.sha256(b"B").digest() + b"D/z\0")
        self.assertEqual(snapshot["sha256"], hashlib.sha256(expected).hexdigest())

    def test_nested_world_zip_and_tar_preserve_bytes(self):
        for tar in (False, True):
            with self.subTest(tar=tar):
                source = self.archive([("./world/level.dat", b"level"),
                                       ("./world/region/r.0.0.mca", b"region")], tar=tar)
                destination = self.root / str(uuid.uuid4())
                destination.mkdir()
                self.assertEqual(guest.extract_world(source, destination, 100), 11)
                self.assertEqual((destination / "level.dat").read_bytes(), b"level")
                self.assertEqual((destination / "region/r.0.0.mca").read_bytes(), b"region")

    def test_archive_cannot_escape_or_exceed_storage(self):
        for name in ("../escaped", "/tmp/escaped", "world/../../escaped", "a\\escaped"):
            for tar in (False, True):
                with self.subTest(name=name, tar=tar):
                    destination = self.root / str(uuid.uuid4())
                    destination.mkdir()
                    with self.assertRaises(ValueError):
                        guest.extract_world(self.archive([(name, b"x")], tar=tar), destination, 100)
        destination = self.root / "quota"
        destination.mkdir()
        with self.assertRaises(ValueError):
            guest.extract_world(self.archive([("level.dat", b"x" * 101)]), destination, 100)
        self.assertFalse((self.root / "escaped").exists())

    def test_archive_links_are_rejected(self):
        for kind in (tarfile.SYMTYPE, tarfile.LNKTYPE, tarfile.CHRTYPE):
            source = self.root / str(uuid.uuid4())
            with tarfile.open(source, "w") as archive:
                entry = tarfile.TarInfo("level.dat")
                entry.type = kind
                entry.linkname = "/etc/passwd"
                archive.addfile(entry)
            destination = self.root / str(uuid.uuid4())
            destination.mkdir()
            with self.assertRaises(ValueError):
                guest.extract_world(source, destination, 100)
        source = self.root / "links.zip"
        with zipfile.ZipFile(source, "w") as archive:
            entry = zipfile.ZipInfo("level.dat")
            entry.create_system = 3
            entry.external_attr = 0o120777 << 16
            archive.writestr(entry, "/etc/passwd")
        with self.assertRaises(ValueError):
            guest.extract_world(source, self.root / "unzip", 100)

    def test_install_rolls_forward_after_each_rename(self):
        for interruption in (1, 2):
            with self.subTest(interruption=interruption):
                target = guest.ROOT / ('world'+str(interruption))
                target.mkdir()
                (target/'level.dat').write_bytes(b'old world')
                source = self.archive([('level.dat', b'new world')])
                request = self.request(source.read_bytes(), 'world', target.name)
                original = guest.rename_new
                calls = 0
                def rename(*args):
                    nonlocal calls
                    original(*args)
                    calls += 1
                    if calls == interruption:
                        raise PowerLoss()
                with patch.object(guest, 'rename_new', rename), self.assertRaises(PowerLoss):
                    guest.install(request)
                self.assertEqual(json.loads(guest.receipt_path(request['job_id']).read_text())['phase'], 'prepared')
                result = guest.install(request)
                self.assertEqual(result['effect'], 'committed')
                self.assertEqual((target/'level.dat').read_bytes(), b'new world')
                self.assertEqual(guest.install(request), result)
                self.assertEqual(list(guest.ROOT.glob('.lkjmc-before-*')), [])
                with self.assertRaises(ValueError):
                    guest.install({**request, 'path': 'changed'})

    def test_zip_without_a_world_is_saved_as_the_file_its_destination_names(self):
        packs = guest.ROOT / 'world/datapacks'
        packs.mkdir(parents=True)
        source = self.archive([('pack.mcmeta', b'{}'), ('data/example/function/hi.mcfunction', b'say hi')])
        request = self.request(source.read_bytes(), 'world', 'world/datapacks/my pack.zip')
        result = guest.install(request)
        self.assertEqual(result['sha256'], request['sha256'])
        self.assertEqual((packs / 'my pack.zip').read_bytes(), source.read_bytes())
        self.assertEqual(guest.install(request), result)
        self.assertEqual([p.name for p in packs.iterdir()], ['my pack.zip'])
        # A world is still extracted, whatever its folder is called.
        world = self.archive([('My World/level.dat', b'level')])
        guest.install(self.request(world.read_bytes(), 'world', 'copy.zip'))
        self.assertEqual((guest.ROOT / 'copy.zip/level.dat').read_bytes(), b'level')
        # Any other destination still asks for a whole world.
        with self.assertRaises(ValueError):
            guest.install(self.request(source.read_bytes(), 'world', 'world2'))

    def test_bad_world_and_checksum_do_not_replace_existing_world(self):
        target = guest.ROOT / "world"
        target.mkdir()
        (target / "level.dat").write_bytes(b"old level")
        source = self.archive([("../bad", b"x")])
        request = self.request(source.read_bytes(), "world", "world")
        with self.assertRaises(ValueError):
            guest.install(request)
        self.assertFalse(guest.receipt_path(request["job_id"]).exists())
        self.assertEqual((target / "level.dat").read_bytes(), b"old level")
        request = self.request()
        request["sha256"] = "0" * 64
        with self.assertRaises(ValueError):
            guest.install(request)
        self.assertFalse((guest.ROOT / "server.jar").exists())

    def test_committed_install_cleans_displaced_files_after_restart(self):
        target=guest.ROOT / 'world'
        target.mkdir()
        (target/'level.dat').write_bytes(b'old')
        request=self.request(self.archive([('level.dat',b'new')]).read_bytes(),'world','world')
        original=guest.atomic
        def atomic(path,value):
            original(path,value)
            if value['phase']=='committed':raise PowerLoss()
        with patch.object(guest,'atomic',atomic),self.assertRaises(PowerLoss):
            guest.install(request)
        self.assertEqual(len(list(guest.ROOT.glob('.lkjmc-before-*'))),1)
        self.assertEqual(guest.install(request)['effect'],'committed')
        self.assertEqual((target/'level.dat').read_bytes(),b'new')
        self.assertEqual(list(guest.ROOT.glob('.lkjmc-before-*')),[])

    def test_managed_paths_and_symlink_escape_are_rejected(self):
        (guest.ROOT / "outside").symlink_to(self.root)
        for value in ("eula.txt", "lkjmc-control", "../server.jar", "outside/escape", "/root/x", ".hidden"):
            with self.subTest(value=value), self.assertRaises(ValueError):
                guest.checked_path(value)

    def test_console_never_replays_a_line_with_uncertain_delivery(self):
        os.mkfifo(guest.FIFO)
        reader = os.open(guest.FIFO, os.O_RDONLY | os.O_NONBLOCK)
        self.addCleanup(os.close, reader)
        request = dict(job_id=str(uuid.uuid4()), line="say exactly once", lease_token=str(uuid.uuid4()), authorized_at="2026-10-04T12:00:00Z")
        atomic = guest.atomic

        def crash_before_commit(path, value):
            if value["phase"] == "committed":
                raise PowerLoss()
            atomic(path, value)

        with patch.object(guest, "atomic", crash_before_commit), self.assertRaises(PowerLoss):
            guest.console(request)
        self.assertEqual(os.read(reader, 4096), b"say exactly once\n")
        recovered = guest.console({**request, "lease_token": str(uuid.uuid4())})
        self.assertEqual(recovered["effect"], "uncertain")
        self.assertTrue(recovered["prepared_receipt"])
        self.assertEqual(recovered["job_id"], request["job_id"])
        self.assertEqual(recovered["prepared_lease_token"], request["lease_token"])
        self.assertEqual(recovered["command_sha256"], hashlib.sha256(b"say exactly once\n").hexdigest())
        self.assertEqual(os.read(reader, 4096), b"")
        with self.assertRaises(ValueError):
            guest.console({**request, "line": "say changed"})

    def test_a_console_line_for_a_game_that_ended_is_known_unsent(self):
        # Otherwise the job retries forever and holds back the server's stop and start.
        request = dict(job_id=str(uuid.uuid4()), line="say hello", lease_token=str(uuid.uuid4()), authorized_at="2026-10-04T12:00:00Z")
        with patch.dict(os.environ, {"LKJMC_GUEST_JOB": request["job_id"]}):
            with self.assertRaises(FileNotFoundError):
                guest.console(request)
            self.assertEqual(guest.failed_effect("console"), "none")
            os.mkfifo(guest.FIFO)
            with self.assertRaises(OSError):  # Nobody reads it.
                guest.console(request)
            self.assertEqual(guest.failed_effect("console"), "none")
            reader = os.open(guest.FIFO, os.O_RDONLY | os.O_NONBLOCK)
            self.addCleanup(os.close, reader)
            with patch.object(guest.os, "write", side_effect=OSError("interrupted")), self.assertRaises(OSError):
                guest.console(request)
            self.assertEqual(guest.failed_effect("console"), "uncertain")

    def test_the_answer_to_a_console_line_leaves_out_other_people(self):
        os.mkfifo(guest.FIFO)
        reader = os.open(guest.FIFO, os.O_RDONLY | os.O_NONBLOCK)
        self.addCleanup(os.close, reader)
        (guest.ROOT / "logs").mkdir()
        log = guest.ROOT / "logs/latest.log"
        (guest.ROOT / "usercache.json").write_text('[{"name":"Steve"}]')
        log.write_text("[12:00:00] [Server thread/INFO]: before\n")
        request = dict(job_id=str(uuid.uuid4()), line="help", output=True, lease_token=str(uuid.uuid4()), authorized_at="2026-10-04T12:00:00Z")
        answer = """[12:00:01] [Server thread/INFO]: There are 1 of 20 players online: Steve
[12:00:01] [Server thread/INFO] (Minecraft) a line
that goes on
[27Dec2026 12:00:01.123] [Server thread/INFO] [net.minecraft.server.MinecraftServer/]: from Forge
[12:00:01] [Async Chat Thread - #0/INFO]: <Steve> secret
which goes on
[12:00:01] [Server thread/INFO]: [Not Secure] <Steve> secret
[12:00:01] [Server thread/INFO]: Steve issued server command: /msg Alex secret
[12:00:01] [Server thread/INFO]: Steve[/203.0.113.9:5000] logged in with entity id 7 at (1, 2, 3)
[12:00:01] [Server thread/INFO]: Steve joined the game
[12:00:01] [Server thread/INFO]: [Steve] secret
[12:00:01] [Server thread/INFO]: * Steve secret
[12:00:01] [Server thread/INFO]: [Steve -> Alex] secret
[12:00:01] [Server thread/INFO]: [Not Secure] [Alex] secret
[12:00:01] [Server thread/INFO]: [WorldEdit] done
[12:00:01] [Server thread/INFO]: [Alex: Set own game mode to Creative Mode]
[12:00:01] [Server thread/INFO]: banned 203.0.113.9: x, 2001:db8::1. /[2001:db8:0:0:0:0:0:1]:5000 at 12:34:56 on 1.21.11
"""
        write = os.write

        def game(fd, data):
            count = write(fd, data)
            if data == b"help\n":
                with log.open("a") as stream:
                    stream.write(answer)
            return count

        with patch.object(guest.os, "write", game):
            result = guest.console_run(request)
        self.assertEqual(result["effect"], "committed")
        self.assertEqual(result["output"], {"truncated": False, "lines": [
            "There are 1 of 20 players online: Steve", "a line", "that goes on", "from Forge", "[WorldEdit] done",
            "banned [address]: x, [address] /[[address]]:5000 at 12:34:56 on 1.21.11",
        ]})
        # Asked again after a lost reply: sent once, and a later log is not taken for the answer.
        self.assertNotIn("output", guest.console_run(request))
        self.assertEqual(os.read(reader, 4096), b"help\n")
        # A server without a log still gets the line.
        log.unlink()
        self.assertNotIn("output", guest.console_run({**request, "job_id": str(uuid.uuid4())}))
        self.assertEqual(os.read(reader, 4096), b"help\n")

    def test_a_retried_console_line_is_only_looked_up(self):
        os.mkfifo(guest.FIFO)
        reader = os.open(guest.FIFO, os.O_RDONLY | os.O_NONBLOCK)
        self.addCleanup(os.close, reader)
        request = dict(job_id=str(uuid.uuid4()), line="list", lease_token=str(uuid.uuid4()), authorized_at="2026-10-04T12:00:00Z")
        self.assertEqual(guest.console({**request, "reconcile_only": True}), {"effect": "none"})
        # The first attempt arrives late.
        self.assertEqual(guest.console(request), {"effect": "none"})
        sent = {**request, "job_id": str(uuid.uuid4())}
        self.assertEqual(guest.console(sent)["effect"], "committed")
        self.assertEqual(guest.console({**sent, "reconcile_only": True})["effect"], "committed")
        self.assertEqual(os.read(reader, 4096), b"list\n")


if __name__ == "__main__":
    unittest.main()
