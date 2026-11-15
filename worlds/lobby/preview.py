#!/usr/bin/env python3
"""Loopback-only lobby preview: Paper 26.2 plus the Mojang 26.2 client under Xvfb.

`fetch` downloads hash-checked inputs into .local/tools/mc. `shoot` starts a
throwaway Paper server on 127.0.0.1, places the generated structure with the
vanilla `place template` command, joins with a real client rendered by Mesa
llvmpipe, and captures the shots in a shot list. Everything it starts is stopped
on exit. It never uses production hosts, credentials, or worlds; its offline-mode
identities are for this rig only.
"""
import argparse
import ctypes
import hashlib
import json
import os
import shutil
import signal
import subprocess
import sys
import time
import urllib.request
import uuid
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
LOCAL = ROOT / '.local'
TOOLS = LOCAL / 'tools' / 'mc'
RIG = LOCAL / 'lobby-preview'
VERSION = '26.2'
JAVA = Path(os.environ.get('LKJMC_LOBBY_JAVA', LOCAL / 'toolchains' / 'jdk-25.0.4.1+1' / 'bin' / 'java'))
PORT = int(os.environ.get('LKJMC_LOBBY_PORT', '25791'))
DISPLAY = os.environ.get('LKJMC_LOBBY_DISPLAY', ':57')
CAMERA = 'LobbyCamera'
MANIFEST_URL = 'https://piston-meta.mojang.com/mc/game/version_manifest_v2.json'


def download(url, digest, algorithm, target):
    target = Path(target)
    if target.exists() and hashlib.new(algorithm, target.read_bytes()).hexdigest() == digest: return
    request = urllib.request.Request(url, headers={'User-Agent': 'lkjmc-lobby-preview'})
    with urllib.request.urlopen(request, timeout=180) as response: data = response.read()
    if hashlib.new(algorithm, data).hexdigest() != digest: raise RuntimeError('checksum mismatch: ' + url)
    target.parent.mkdir(parents=True, exist_ok=True)
    part = target.with_suffix(target.suffix + '.part')
    part.write_bytes(data)
    part.replace(target)


def version_json():
    path = TOOLS / (VERSION + '.json')
    with urllib.request.urlopen(MANIFEST_URL, timeout=60) as response: manifest = json.load(response)
    entry = next(v for v in manifest['versions'] if v['id'] == VERSION)
    download(entry['url'], entry['sha1'], 'sha1', path)
    return json.loads(path.read_text())


def libraries(meta):
    for lib in meta['libraries']:
        allowed = not lib.get('rules')
        for rule in lib.get('rules', []):
            if rule.get('os', {}).get('name') in (None, 'linux'): allowed = rule['action'] == 'allow'
        artifact = lib['downloads'].get('artifact')
        if not allowed or not artifact: continue
        if ':natives-' in lib['name'] and not lib['name'].endswith(':natives-linux'): continue
        yield artifact


def fetch():
    meta = version_json()
    download(meta['downloads']['client']['url'], meta['downloads']['client']['sha1'], 'sha1', TOOLS / f'client-{VERSION}.jar')
    download(meta['downloads']['server']['url'], meta['downloads']['server']['sha1'], 'sha1', TOOLS / 'server' / f'server-{VERSION}.jar')
    for artifact in libraries(meta):
        download(artifact['url'], artifact['sha1'], 'sha1', TOOLS / 'libraries' / artifact['path'])
    index = meta['assetIndex']
    download(index['url'], index['sha1'], 'sha1', TOOLS / 'assets' / 'indexes' / (index['id'] + '.json'))
    objects = json.loads((TOOLS / 'assets' / 'indexes' / (index['id'] + '.json')).read_text())['objects']
    for name, entry in objects.items():
        # Sounds and most translations are irrelevant to still frames.
        if name.endswith('.ogg') or (name.startswith('minecraft/lang/') and name != 'minecraft/lang/en_us.json'): continue
        if name.startswith(('realms/textures', 'minecraft/resourcepacks', 'icons/snapshot')) or name.endswith('.icns'): continue
        digest = entry['hash']
        download(f'https://resources.download.minecraft.net/{digest[:2]}/{digest}', digest, 'sha1', TOOLS / 'assets' / 'objects' / digest[:2] / digest)
    paper = json.loads((ROOT / 'ops' / 'component-candidates.json').read_text())['paper']
    if paper['version'] != VERSION: raise RuntimeError('component-candidates.json no longer pins Paper ' + VERSION)
    download(paper['url'], paper['sha256'], 'sha256', TOOLS / 'paper.jar')
    print('preview inputs verified in', TOOLS)


class Rig:
    def __init__(self, structure, manifest, fov, render_distance):
        self.structure, self.manifest = Path(structure), json.loads(Path(manifest).read_text())
        self.fov, self.render_distance = fov, render_distance
        self.procs = []

    # --- server ----------------------------------------------------------
    def prepare_server(self):
        server = RIG / 'server'
        if server.exists(): shutil.rmtree(server)
        (server / 'cache').mkdir(parents=True)
        shutil.copy2(TOOLS / 'paper.jar', server / 'paper.jar')
        shutil.copy2(TOOLS / 'server' / f'server-{VERSION}.jar', server / 'cache' / f'mojang_{VERSION}.jar')
        biome = self.manifest['world']['biome']
        layers = json.dumps({'layers': [{'block': 'minecraft:air', 'height': 1}], 'biome': biome, 'features': False, 'lakes': False, 'structure_overrides': []})
        (server / 'eula.txt').write_text('eula=true\n')
        (server / 'server.properties').write_text('\n'.join([
            'server-ip=127.0.0.1', f'server-port={PORT}', 'online-mode=false', 'enforce-secure-profile=false',
            'level-name=lobby', 'level-type=minecraft\\:flat', 'generator-settings=' + layers.replace(':', '\\:'),
            'generate-structures=false', 'difficulty=peaceful', 'spawn-protection=0', 'allow-nether=false',
            f'view-distance={self.render_distance}', 'simulation-distance=4', 'max-players=2', 'enable-rcon=false',
            'enable-query=false', 'motd=lkjmc lobby preview (loopback)', 'gamemode=spectator', 'sync-chunk-writes=false', '']))
        (server / 'bukkit.yml').write_text('settings:\n  allow-end: false\n')
        pack = server / 'lobby' / 'datapacks' / 'lkjmc-lobby'
        (pack / 'data' / 'lkjmc' / 'structure').mkdir(parents=True)
        fmt = self.manifest['minecraft']['data_pack_format']
        (pack / 'pack.mcmeta').write_text(json.dumps({'pack': {'description': 'lkjmc lobby preview', 'min_format': fmt, 'max_format': fmt}}))
        shutil.copy2(self.structure, pack / 'data' / 'lkjmc' / 'structure' / 'lobby.nbt')
        return server

    def start_server(self):
        server = self.prepare_server()
        self.server_log = open(server / 'console.log', 'w')
        proc = subprocess.Popen([str(JAVA), '-Xms512M', '-Xmx2G', '-XX:ActiveProcessorCount=4', '-jar', 'paper.jar', '--nogui'],
                                cwd=server, stdin=subprocess.PIPE, stdout=self.server_log, stderr=subprocess.STDOUT,
                                text=True, start_new_session=True)
        self.server = proc
        self.procs.append(proc)
        self.wait_log(server / 'console.log', 'Done (', 600)
        return server

    def cmd(self, line):
        self.server.stdin.write(line + '\n')
        self.server.stdin.flush()

    def wait_log(self, path, needle, timeout, start=0):
        deadline = time.time() + timeout
        while time.time() < deadline:
            text = Path(path).read_text(errors='replace') if Path(path).exists() else ''
            if needle in text[start:]: return text
            for proc in self.procs:
                if proc.poll() is not None: raise RuntimeError(f'process exited while waiting for {needle!r}: {proc.args[0]}')
            time.sleep(1)
        raise TimeoutError(needle)

    def place(self, server):
        (x0, y0, z0), (sx, sy, sz) = self.manifest['structure']['origin'], self.manifest['structure']['size']
        log = server / 'console.log'
        for rule, value in self.manifest['world']['gamerules'].items(): self.cmd(f'gamerule {rule} {value}')
        self.cmd(f'forceload add {x0} {z0} {x0 + sx - 1} {z0 + sz - 1}')
        time.sleep(4)
        mark = len(log.read_text(errors='replace'))
        self.cmd(f'place template lkjmc:lobby {x0} {y0} {z0}')
        text = self.wait_log(log, 'template', 300, mark)
        print('[server]', text[mark:].strip().splitlines()[-1])
        spawn = self.manifest['spawn']
        self.cmd(f"setworldspawn {int(spawn['x'] // 1)} {int(spawn['y'])} {int(spawn['z'] // 1)} {spawn['yaw']} {spawn['pitch']}")
        self.cmd('weather clear')

    # --- client ----------------------------------------------------------
    def start_display(self):
        fb = RIG / 'fb'
        if fb.exists(): shutil.rmtree(fb)
        fb.mkdir(parents=True)
        proc = subprocess.Popen(['Xvfb', DISPLAY, '-screen', '0', '1280x720x24', '-fbdir', str(fb), '-nolisten', 'tcp', '-noreset'],
                                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
        self.procs.append(proc)
        time.sleep(2)
        self.framebuffer = fb / 'Xvfb_screen0'

    def start_client(self):
        meta = version_json()
        game = RIG / 'client'
        if game.exists(): shutil.rmtree(game)
        game.mkdir(parents=True)
        (game / 'options.txt').write_text('\n'.join([
            f'version:{self.manifest["minecraft"]["data_version"]}', f'renderDistance:{self.render_distance}', 'simulationDistance:5',
            f'fov:{(self.fov - 70) / 40:.4f}', 'gamma:0.5', 'guiScale:2', 'pauseOnLostFocus:false', 'tutorialStep:none',
            'onboardAccessibility:false', 'joinedFirstServer:true', 'skipMultiplayerWarning:true', 'chatVisibility:2',
            'narrator:0', 'soundCategory_master:0.0', 'maxFps:30', 'enableVsync:false', 'ao:true', 'entityShadows:false',
            'particles:2', 'biomeBlendRadius:2', 'renderClouds:"false"', 'showAutosaveIndicator:false', 'hideServerAddress:true', '']))
        classpath = [str(TOOLS / 'libraries' / a['path']) for a in libraries(meta)] + [str(TOOLS / f'client-{VERSION}.jar')]
        natives = game / 'natives'
        natives.mkdir()
        env = dict(os.environ, DISPLAY=DISPLAY, LIBGL_ALWAYS_SOFTWARE='1', GALLIUM_DRIVER='llvmpipe', LP_NUM_THREADS='4',
                   MESA_NO_ERROR='1', __GLX_VENDOR_LIBRARY_NAME='mesa')
        offline = uuid.uuid3(uuid.NAMESPACE_OID, 'OfflinePlayer:' + CAMERA)
        args = [str(JAVA), '-Xms512M', '-Xmx2G', '-XX:ActiveProcessorCount=4', '--sun-misc-unsafe-memory-access=allow',
                '--enable-native-access=ALL-UNNAMED', f'-Djava.library.path={natives}', f'-Djna.tmpdir={natives}',
                f'-Dorg.lwjgl.system.SharedLibraryExtractPath={natives}', f'-Dio.netty.native.workdir={natives}',
                '-cp', ':'.join(classpath), meta['mainClass'], '--username', CAMERA, '--version', VERSION,
                '--gameDir', str(game), '--assetsDir', str(TOOLS / 'assets'), '--assetIndex', meta['assetIndex']['id'],
                '--uuid', offline.hex, '--accessToken', '0', '--clientId', '0', '--xuid', '0', '--versionType', 'release',
                '--width', '1280', '--height', '720', '--quickPlayMultiplayer', f'127.0.0.1:{PORT}']
        self.client_log = open(RIG / 'client.log', 'w')
        proc = subprocess.Popen(args, cwd=game, env=env, stdout=self.client_log, stderr=subprocess.STDOUT, start_new_session=True)
        self.procs.append(proc)

    def key(self, keysym):
        x11, xtst = ctypes.CDLL('libX11.so.6'), ctypes.CDLL('libXtst.so.6')
        x11.XOpenDisplay.restype = ctypes.c_void_p
        dpy = ctypes.c_void_p(x11.XOpenDisplay(DISPLAY.encode()))
        code = x11.XKeysymToKeycode(dpy, ctypes.c_ulong(keysym))
        xtst.XTestFakeMotionEvent(dpy, -1, 640, 360, 0)
        xtst.XTestFakeKeyEvent(dpy, code, True, 0)
        x11.XFlush(dpy)
        time.sleep(0.15)
        xtst.XTestFakeKeyEvent(dpy, code, False, 0)
        x11.XFlush(dpy)
        x11.XCloseDisplay(dpy)

    def capture(self, out, width, quality):
        out.parent.mkdir(parents=True, exist_ok=True)
        out.unlink(missing_ok=True)  # ImageIO does not truncate an existing JPEG.
        subprocess.run([str(JAVA), str(HERE / 'tools' / 'Frame.java'), str(self.framebuffer), str(out), str(width), str(quality)], check=True)

    def shoot(self, shots, out_dir, width, quality):
        server = self.start_server()
        self.place(server)
        self.start_display()
        self.start_client()
        self.wait_log(server / 'console.log', f'{CAMERA} joined the game', 600)
        time.sleep(15)
        self.cmd(f'gamemode spectator {CAMERA}')
        self.cmd('gamerule minecraft:send_command_feedback false')
        self.key(0xffbe)  # F1 hides the HUD, hand and crosshair.
        first = True
        for shot in shots:
            self.cmd(f"time set {shot.get('time', 6000)}")
            self.cmd(f"tp {CAMERA} {shot['x']} {shot['y']} {shot['z']} {shot['yaw']} {shot['pitch']}")
            time.sleep(shot.get('wait', 45 if first else 20))
            first = False
            target = Path(out_dir) / (shot['name'] + '.jpg')
            self.capture(target, width, quality)
            print('[shot]', target, target.stat().st_size, 'bytes')

    def close(self):
        if getattr(self, 'server', None) and self.server.poll() is None:
            try:
                self.cmd('stop')
                self.server.wait(60)
            except Exception:
                pass
        for proc in reversed(self.procs):
            if proc.poll() is None:
                try: os.killpg(proc.pid, signal.SIGTERM)
                except ProcessLookupError: pass
                try: proc.wait(20)
                except subprocess.TimeoutExpired:
                    os.killpg(proc.pid, signal.SIGKILL)
                    proc.wait()
        for name in ('server', 'client', 'fb'):
            shutil.rmtree(RIG / name, ignore_errors=True)
        for name in ('client.log',):
            (RIG / name).unlink(missing_ok=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = parser.add_subparsers(dest='action', required=True)
    sub.add_parser('fetch')
    shoot = sub.add_parser('shoot')
    shoot.add_argument('--structure', default=str(LOCAL / 'lobby' / 'lobby.nbt'))
    shoot.add_argument('--manifest', default=str(HERE / 'manifest.json'))
    shoot.add_argument('--shots', default=str(HERE / 'shots.json'))
    shoot.add_argument('--only', nargs='*', help='shot names to render')
    shoot.add_argument('--out', default=str(LOCAL / 'lobby' / 'renders'))
    shoot.add_argument('--width', type=int, default=1280)
    shoot.add_argument('--quality', type=float, default=0.82)
    shoot.add_argument('--fov', type=int, default=70)
    shoot.add_argument('--render-distance', type=int, default=10)
    args = parser.parse_args()
    if args.action == 'fetch': fetch(); return
    shots = json.loads(Path(args.shots).read_text())
    if args.only: shots = [s for s in shots if s['name'] in args.only]
    rig = Rig(args.structure, args.manifest, args.fov, args.render_distance)
    try: rig.shoot(shots, args.out, args.width, args.quality)
    finally: rig.close()


if __name__ == '__main__':
    main()
