"""Exercise preview subscriptions with the Tauri window and WebKit.

For --manual, open Screen preview, switch pages, return, close the window,
reopen, return to Screen preview and quit the preview. Automated modes use a
throwaway build with no service, audio helper or ROM. Only --live-screen
subscribes to the already running local observer. Never save pixels to disk.
"""
import argparse
import base64
import json
import os
from pathlib import Path
import plistlib
import re
import shutil
import socket
import subprocess
import sys
import tempfile
import time

from build_desktop import BUILD, CONFIG, ROOT, STAGE, prepare
sys.path.insert(0, str(ROOT / 'tests'))
from mac_desktop_preview import sample


def line(msg):
    return json.dumps(msg, separators=(',', ':')).encode('ascii') + b'\n'


def frame():
    # An asymmetric RGB332 test pattern. White top left, checkerboard along the bottom.
    colors = [255, 252, 31, 28, 227, 224, 3, 0]
    return base64.b64encode(bytes(
        colors[x//30] if y < 105 else 255 * (((x//15) + (y-105)//15) % 2)
        for y in range(135) for x in range(240)
    )).decode('ascii')


def environment(home):
    env = dict(HOME=str(home), CFFIXED_USER_HOME=str(home), CODEX_HOME=str(home / '.codex'),
               PATH='/usr/bin:/bin:/usr/sbin:/sbin', TMPDIR=str(home))
    for name in ('XPC_FLAGS', 'XPC_SERVICE_NAME', '__CF_USER_TEXT_ENCODING', 'USER', 'LANG', 'LOGNAME', 'SHELL'):
        if name in os.environ:
            env[name] = os.environ[name]
    return env


def live_screen(home, binary):
    env = environment(home)
    env['ADV_OBSERVER_HOME'] = str(Path.home())
    result = subprocess.run([binary], cwd=home, env=env, stdin=subprocess.DEVNULL,
                            capture_output=True, text=True, timeout=45)
    check_live_result(result)


def check_live_result(result):
    trace = []
    tray = []
    frames = []
    for line in result.stdout.splitlines():
        if line.startswith(('Window check ', 'PASS ', 'Stream ', 'Tauri ', 'FAIL ')):
            print(line, flush=True)
        if line.startswith('Stream '):
            trace.append(line)
        if line.startswith('PASS live tray '):
            tray.append(line)
        if re.fullmatch(r'PASS first frame (USB|BLE) [0-9]+ ms', line):
            frames.append(line)
    expected = ['Stream connected']
    expected.extend(event for i in range(1, 6) for event in (f'Stream ON {i}', 'Stream OFF'))
    if result.returncode or trace != expected or 'Window check pass,' not in result.stdout:
        raise RuntimeError(f'Incomplete live check, exit {result.returncode}, {len(trace)} transitions')
    if tray != ['PASS live tray settings', 'PASS live tray home'] or len(frames) != 5:
        raise RuntimeError(f'Incomplete reopen coverage, {len(tray)} tray actions, {len(frames)} timings')
    print('PASS live observer, 5 subscriptions, 5 explicit stops, 5 verified pairs of canvases')


def test(home, binary, manual, simulate=False):
    cache = home / 'Library/Caches/com.fovea.adv'
    cache.mkdir(mode=0o700, parents=True)
    path = cache / 'observer.sock'
    fixture = sample()
    fixture.update(firmware='0.4.77', generation=88)
    if not manual:
        fixture['history'].update(protocol='H1', revision='0000000000000001', locale='zh_CN',
                                  enabled=True, card='ready')
    pixels = frame()
    with socket.socket(socket.AF_UNIX) as server:
        server.bind(str(path))
        path.chmod(0o600)
        server.listen(1)
        server.settimeout(10)
        app = subprocess.Popen([binary], cwd=home, env=environment(home), stdin=subprocess.DEVNULL)
        try:
            client, _ = server.accept()
            print('Synthetic device 0.4.77, preview pid', app.pid, flush=True)
            with client:
                client.settimeout(0.25)
                start, heartbeat = time.monotonic(), 0
                buf = b''
                active, starts, stops, frames = None, 0, 0, 0
                while app.poll() is None and time.monotonic() - start < (300 if manual else 42):
                    if time.monotonic() >= heartbeat:
                        fixture.update(batteryAt=time.time(), statusAt=time.time())
                        client.sendall(line(fixture))
                        heartbeat = time.monotonic() + 3
                    try:
                        chunk = client.recv(4096)
                    except socket.timeout:
                        continue
                    if not chunk:
                        break
                    buf += chunk
                    if len(buf) > 8192:
                        raise RuntimeError('Oversized input')
                    while b'\n' in buf:
                        command, buf = buf.split(b'\n', 1)
                        if command == b'screen:off':
                            if active is not None:
                                stops += 1
                                print('OFF', stops, 'frames', frames, flush=True)
                                if not manual and stops == (2 if simulate else 4):
                                    # H1 changes after the native close cancels this subscription.
                                    fixture['history']['card'] = 'sending'
                                    client.sendall(line(fixture))
                            active = None
                            continue
                        msg = re.fullmatch(rb'screen:88:([1-9][0-9]{0,9})', command)
                        if not msg:
                            raise RuntimeError('Unexpected command to the read-only fixture')
                        ticket = int(msg[1])
                        if active != ticket:
                            if active is not None or (not manual and ticket != starts + 1):
                                raise RuntimeError('Unexpected ticket or missing stop')
                            starts += 1
                            print('ON', starts, 'ticket', ticket, flush=True)
                        active = ticket
                        client.sendall(line(dict(generation=88, ticket=ticket,
                            screen=dict(page=10, route='USB', pixels=pixels))))
                        frames += 1
            code = app.wait(timeout=4)
            expected = 3 if simulate else 5
            if code or starts < 3 or stops < 2 or (not manual and (starts, stops) != (expected, expected)):
                raise RuntimeError(f'Incomplete test, exit {code}, subscriptions {starts}, stops {stops}')
            print(f'PASS isolated preview, one connection, {starts} subscriptions, {stops} explicit stops, {frames} full frames sent')
        finally:
            if app.poll() is None:
                app.terminate()
                app.wait(timeout=4)


def replace_once(path, old, new):
    data = path.read_text()
    if data.count(old) != 1:
        raise RuntimeError('Test entry changed, review ' + path.name)
    path.write_text(data.replace(old, new))


def stage_window(stage):
    """Keep test IPC out of every product binary and avoid changing the source tree."""
    prepare()
    for name in ('Cargo.toml', 'Cargo.lock', 'mac/ADVAudioDevices.h'):
        (stage / name).parent.mkdir(exist_ok=True, parents=True)
        shutil.copy2(ROOT / name, stage / name)
    for name in ('core', 'desktop', 'service', 'history', 'codex', 'recovery', 'platform', 'mac/app'):
        shutil.copytree(ROOT / name, stage / name,
                        ignore=shutil.ignore_patterns('gen', 'target', '__pycache__'))
    ui = stage / '.build/desktop/ui'
    shutil.copytree(STAGE / 'ui', ui)
    probe = ROOT / 'tests/window'
    src = stage / 'desktop/src/macos.rs'
    with (stage / 'desktop/Cargo.toml').open('a') as manifest:
        manifest.write('\n[[bin]]\nname = "window-check"\npath = "src/main.rs"\n')
    # A CLI-launched regular application can be assigned an inactive Space.
    # Accessory windows use the current Space. Keep all visibility guards.
    replace_once(src, 'if checking {\n                app.set_activation_policy',
                 '{\n                app.set_activation_policy')
    return src, ui, probe


def instrument(stage, package, simulate, live=False):
    src, ui, probe = stage_window(stage)
    if live:
        # Removing production commands intentionally leaves their private helpers unused.
        main = stage / 'desktop/src/main.rs'
        main.write_text('#![allow(dead_code)]\n' + main.read_text())
        handlers = re.findall(r'\.invoke_handler\(tauri::generate_handler!\[.*?\]\)', src.read_text(), re.S)
        if len(handlers) != 1:
            raise RuntimeError('Unexpected command list')
        replace_once(src, handlers[0], '.invoke_handler(tauri::generate_handler![observe, window_check])')
        # The native tray has a separate callback outside the webview command list.
        # Allow only Home and Settings in this build, even on a real mouse click.
        replace_once(src, 'fovea_mac_setup(navigate, (!checking).into())',
                     'fovea_mac_setup(window_navigation, (!checking).into())')
        replace_once(src, 'let bytes = model.to_string();',
                     'model["bridgeControl"] = Value::Bool(false);\n    let bytes = model.to_string();')
        replace_once(src, 'let home = app.path().home_dir()?;',
                     'let home = std::path::PathBuf::from(std::env::var_os("ADV_OBSERVER_HOME").unwrap());')
        # Record actual observer socket sends, never the frame or device ID.
        observe = stage / 'desktop/src/observer.rs'
        replace_once(observe, 'let _ = self.serve(stream, on_change);',
                     'println!("Stream connected"); let _ = self.serve(stream, on_change);')
        replace_once(observe, 'socket.write_all(sub.command().as_bytes())?;',
                     'socket.write_all(sub.command().as_bytes())?;\n'
                     'if request != active { println!("Stream ON {}", sub.ticket); }')
    else:
        replace_once(src, '            audit\n        ])', '            audit, window_check\n        ])')
    replace_once(stage / 'desktop/src/observer.rs', 'socket.write_all(b"screen:off\\n")?;',
                 'socket.write_all(b"screen:off\\n")?; '
                 'crate::macos::STREAM_STOPS.fetch_add(1, std::sync::atomic::Ordering::SeqCst); println!("Stream OFF");')
    # The visible WebKit check needs an unoccluded accessory window at startup.
    focus = '' if simulate or live else '\n                window.set_focus()?;'
    replace_once(src, 'window.show()?;', 'window.show()?;' + focus + '\n                check_timeout(&window);')
    with src.open('a') as file:
        file.write('\n' + (probe / 'window.rs').read_text())
    with (stage / 'platform/macos/TrayExtension.swift').open('a') as file:
        file.write('\n' + (probe / 'window.swift').read_text())
    host = ui / 'host.js'
    replace_once(host, 'if (match) desired =',
                 'if (match) markPreviewRequest(Number(match[2]));\n    if (match) desired =')
    replace_once(host, 'if(result.frame)screenPreview.display(result.frame);',
                 'if(result.frame){screenPreview.display(result.frame);checkCanvas(result.frame)}')
    if simulate:
        # Only two screen-renderer predicates in this disposable webview.
        # Keep every native visibility guard and all non-screen checks intact.
        for file, predicate in [(host, "page==='screen'&&!document.hidden&&!updateBusy()"),
                                (ui / 'live.js', "mirror===3&&!document.hidden&&capable()")]:
            replace_once(file, predicate, predicate.replace('!document.hidden', 'window.testDisplay'))
    with host.open('a') as file:
        file.write('\nwindow.testDisplay=' + json.dumps(simulate) + ';\n')
        file.write('window.testLive=' + json.dumps(live) + ';\n')
        file.write((probe / 'window.js').read_text())
    return compile_window(stage, package)


def compile_window(stage, package):
    out = ROOT / '.build/cargo'
    subprocess.run(['cargo', 'build', '--offline', '--locked', '--bin', 'window-check',
                    '-p', 'fovea-adv-desktop'], env={**os.environ, 'CARGO_TARGET_DIR': str(out)},
                   cwd=stage, check=True)
    app = stage / 'Window Check.app'
    exe = app / 'Contents/MacOS/WindowCheck'
    exe.parent.mkdir(parents=True)
    shutil.copy2(out / 'debug/window-check', exe)
    info = plistlib.loads((package / 'Info.plist').read_bytes())
    info.update(CFBundleName='Window Check', CFBundleDisplayName='Window Check',
                CFBundleIdentifier='com.fovea.adv.test-window', CFBundleExecutable=exe.name)
    (app / 'Contents/Info.plist').write_bytes(plistlib.dumps(info))
    res = app / 'Contents/Resources'
    shutil.copytree(package / 'Resources/ui', res / 'ui')
    shutil.copy2(package / 'Resources/release.der', res / 'release.der')
    subprocess.run(['codesign', '--force', '--sign', '-', '--timestamp=none', app], check=True)
    return exe


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument('--manual', action='store_true', help='test the unmodified preview interactively')
    mode.add_argument('--visible', action='store_true', help='self-test with actual WebKit visibility')
    mode.add_argument('--live-screen', action='store_true', help='show the real ADV screen through the current local observer, no writes')
    mode.add_argument('--simulate-visibility', action='store_true', help='offscreen rendering test only')
    args = parser.parse_args()
    path = ROOT / 'outputs/macos' / f"{CONFIG['version']}-{BUILD}-preview" / 'Fovea ADV Preview.app'
    info = plistlib.loads((path / 'Contents/Info.plist').read_bytes())
    if info['CFBundleIdentifier'] != 'com.fovea.adv.preview' or info['CFBundleVersion'] != BUILD:
        raise SystemExit('Build the preview first')
    subprocess.run(['codesign', '--verify', '--deep', '--strict', path], check=True)
    with tempfile.TemporaryDirectory(dir='/tmp', prefix='adv-view-') as temp, \
            tempfile.TemporaryDirectory(dir=ROOT / '.build', prefix='window-') as work:
        print('Preview', BUILD, 'manual', args.manual, 'live screen', args.live_screen,
              'simulated page visibility', args.simulate_visibility, flush=True)
        binary = path / 'Contents/MacOS/FoveaADV' if args.manual else \
            instrument(Path(work), path / 'Contents', args.simulate_visibility, args.live_screen)
        if args.live_screen:
            live_screen(Path(temp), binary)
        else:
            test(Path(temp), binary, args.manual, args.simulate_visibility)
