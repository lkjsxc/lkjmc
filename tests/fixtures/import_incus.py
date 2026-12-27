#!/usr/bin/python3
"""Incus control-flow fixture; all effects are files alongside this executable."""
import json
from pathlib import Path
import shutil
import sys

root = Path(__file__).parent
args = sys.argv[sys.argv.index('--project') + 2:]
with (root / 'calls').open('a') as log:
    # Avoid logging the embedded upgrade source or its input.
    log.write(json.dumps(args[:6] if '-c' in args else args) + '\n')
path = root / 'instance.json'
instance = json.loads(path.read_text())
hashes = json.loads((root / 'hashes.json').read_text())
saved = root / 'snapshots.json'
snapshots = json.loads(saved.read_text()) if saved.exists() else []

if args[0] == 'list':
    print(json.dumps([] if (root/'deleted').exists() else [instance]))
elif args[0] in ('start', 'stop'):
    if args[0] == 'stop' and (root / 'fail-poweroff').exists():
        sys.exit('fixture interrupted before power-off')
    instance['status'] = 'Running' if args[0] == 'start' else 'Stopped'
    path.write_text(json.dumps(instance))
elif args[0] == 'delete':
    assert instance['status']=='Stopped'
    (root/'deleted').touch()
    if (root/'fail-after-delete').exists():sys.exit('fixture lost delete reply')
elif args[:2] == ['snapshot','list']:
    print(json.dumps([{'name': name} for name in snapshots]))
elif args[:2] == ['snapshot','create']:
    assert instance['status']=='Stopped'
    (root / 'snapshots.json').write_text(json.dumps([*snapshots, args[3]]))
elif args[:2] == ['snapshot','delete']:
    snapshots.remove(args[3])
    (root / 'snapshots.json').write_text(json.dumps(snapshots))
elif args[0] == 'export':
    assert instance['status']=='Stopped' and snapshots
    Path(args[2]).write_bytes(b'exported archive')
elif args[0] == 'config':
    key, value = args[-1].split('=', 1)
    instance['expanded_config'][key] = value
    path.write_text(json.dumps(instance))
elif args[0] == 'import':
    assert (root/'deleted').exists(), 'restore may only import a new guest'
    assert Path(args[1]).is_file()
    instance['name']=args[2]
    for index,arg in enumerate(args):
        if arg=='--config':
            key,value=args[index+1].split('=',1)
            instance['expanded_config'][key]=value
        if arg=='--device':
            device,setting=args[index+1].split(',',1)
            key,value=setting.split('=',1)
            instance['expanded_devices'][device][key]=value
    shutil.rmtree(root / 'control', ignore_errors=True)
    shutil.copytree(root / 'snapshot-control', root / 'control')
    if (root / 'snapshot-stale-helper').exists():
        (root / 'stale-helper').touch()
        instance['expanded_config']['user.lkjmc.inspection-helper'] = 'a' * 64
    if (root / 'snapshot-no-helper').exists():
        instance['expanded_config'].pop('user.lkjmc.inspection-helper', None)
    instance['status']='Stopped'
    path.write_text(json.dumps(instance))
    (root/'deleted').unlink()
    if (root/'fail-after-import').exists():sys.exit('fixture lost import reply')
elif args[:2] == ['file', 'push']:
    assert instance['status'] == 'Running'
    if args[-1].startswith(instance['name'] + '/var/lib/lkjmc/incoming/'):
        incoming = root / 'control/incoming'
        incoming.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(args[-2], incoming / Path(args[-1]).name)
elif args[0] == 'exec':
    assert instance['status'] == 'Running'
    command = args[args.index('--') + 1:]
    if command == ['/usr/bin/true']:
        pass
    elif command[0] == '/usr/bin/sha256sum':
        print(('0' * 64 if (root / 'stale-helper').exists() else hashes[Path(command[-1]).name]) + '  fixture')
    elif command[:2] == ['python3', '-c']:
        import hashlib
        files = json.load(sys.stdin)
        assert set(files) == set(hashes)
        for name, item in files.items():
            assert hashlib.sha256(item['text'].encode()).hexdigest() == hashes[name] == item['sha256']
        (root / 'stale-helper').unlink(missing_ok=True)
        print('{"updated":true,"autostart":false}')
    elif command[0] == '/usr/local/lib/lkjmc/guest.py':
        action = command[1]
        request = json.load(sys.stdin)
        if action == 'stop':
            print('{"stopped":true}')
        elif action == 'bootstrap' and request['runtime'] is None:
            (root / 'bootstrap-request.json').write_text(json.dumps(request))
            print('{"configured":true}')
        elif action == 'install':
            (root / 'install-request.json').write_text(json.dumps(request))
            print(json.dumps({'effect':'committed','sha256':request['sha256']}))
        elif action == 'inspection_ready':
            print('{"error":"game still active"}' if (root / 'game-active').exists() else '{"game_stopped":true,"guest_ready":true}')
        elif action == 'import_begin':
            (root / 'import-request.json').write_text(json.dumps(request))
            print('{"remaining_bytes":0}')
        elif action == 'import_chunk':
            print('{"present":true}')
        elif action == 'import_finish':
            saved = json.loads((root / 'import-request.json').read_text())
            manifest = json.loads((root / 'control/incoming' / f"{saved['job_id']}.manifest").read_text())
            print(json.dumps({'effect':'committed', 'verified':True, 'game_stopped':True,
                              'observed':'stopped', 'manifest_sha256':saved['manifest_sha256'],
                              'file_count':len(manifest['files']), 'bytes':manifest['bytes']}))
        elif action == 'inspection_release':
            assert not (root / 'stale-helper').exists()
            print('{"released":true}')
        elif action == 'start' and (root / 'exits-after-start').exists():
            print('{"starting":true}')
        elif action == 'status':
            print('{"active":false}')
        elif action in ('bootstrap', 'runtime_build', 'settings_apply', 'import_release', 'import_restore_release', 'start'):
            assert not (root / 'stale-helper').exists()
            # Run guest logic in the disposable fixture tree without a VM or systemd.
            import importlib.util
            spec = importlib.util.spec_from_file_location('guest', root / 'guest-source.py')
            guest = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(guest)
            guest.CONTROL = root / 'control'
            guest.ROOT = root / 'server'
            guest.CONFIG = root / 'etc/server.json'
            def stopped():
                if (root / 'game-active').exists():
                    raise ValueError('game still active')
            guest.server_stopped = stopped
            guest.owner = lambda path: None
            guest.os.chown = lambda *args: None
            guest.os.sync = lambda: None
            guest.systemctl = lambda *args: sys.exit('fixture reached Minecraft start')
            try:
                if action == 'bootstrap':
                    # Let bootstrap write the real default properties in a private guest tree.
                    guest.Path = lambda path: root / 'image' / Path(path).relative_to('/')
                    guest.__file__ = '/usr/local/lib/lkjmc/guest.py'
                    helper = guest.Path(guest.__file__)
                    helper.parent.mkdir(parents=True, exist_ok=True)
                    shutil.copyfile(root / 'guest-source.py', helper)
                    guest.Path('/etc/systemd/system').mkdir(parents=True, exist_ok=True)
                    guest.Path('/etc/lkjmc-guest-image').write_text('rebuild-v1')
                    java = guest.Path(f"/opt/lkjmc/java/{request['java']}/bin/java")
                    java.parent.mkdir(parents=True, exist_ok=True)
                    java.touch()
                    guest.os.geteuid = lambda: 0
                    guest.pwd.getpwnam = lambda name: None
                    guest.systemctl = lambda *args: None
                    request['forwarding_secret'] = 'a' * 64
                    print(json.dumps(guest.dispatch(action, request)))
                elif action == 'runtime_build':
                    assert request['runtime']['launch']['kind'] == 'jar'
                    result = guest.dispatch(action, request)
                    guest.verify_runtime()
                    argv = guest.launch_command(json.loads(guest.CONFIG.read_text()))
                    (root / 'launch.json').write_text(json.dumps(argv))
                    print(json.dumps(result))
                else:
                    print(json.dumps(guest.dispatch(action, request)))
            except (ValueError, OSError) as error:
                print(json.dumps({'error':str(error)}))
        else:
            raise AssertionError('Unexpected helper action')
    else:
        raise AssertionError('Unexpected exec command')
else:
    raise AssertionError('Unexpected Incus action')
