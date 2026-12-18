"""Local signed channel -> Tauri -> Swift review -> U1 -> C++ -> boot readback.

The disposable window can reach only the test owner's sockets. No Bluetooth,
serial port, audio, live credentials, user defaults or system trust changes.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import plistlib
import re
import shutil
import subprocess
import tempfile

from check_preview_window import (ROOT, BUILD, CONFIG, stage_window, compile_window, replace_once)
from https_channel import loopback


def instrument(stage, package):
    src, ui, probe = stage_window(stage)
    # Do not expose device, configuration, ROM or service commands in this build.
    main = stage / 'desktop/src/main.rs'
    main.write_text('#![allow(dead_code)]\n' + main.read_text())
    handlers, = re.findall(r'\.invoke_handler\(tauri::generate_handler!\[.*?\]\)', src.read_text(), re.S)
    replace_once(src, handlers, '.invoke_handler(tauri::generate_handler![observe, channel, update_probe])')
    # The real channel rejects background requests. Focus the disposable
    # window once at launch and wait for the OS before clicking any controls.
    replace_once(src, 'window.show()?;', 'window.show()?;\n                window.set_focus()?;')
    replace_once(src, 'let home = app.path().home_dir()?;', 'let home = fixture_home();')
    replace_once(src, 'let Ok(home) = app.path().home_dir() else {\n        return 0;\n    };',
                 'let home = fixture_home();')
    with src.open('a') as code:
        code.write('\n'+(probe/'update.rs').read_text())
    native = stage / 'platform/macos/Updates.swift'
    replace_once(native, 'updates = PreviewUpdates(key:key, verify:',
                 'updates = PreviewUpdates(key:key, defaults: UserDefaults(suiteName: UUID().uuidString)!, '
                 'makeSession: { FirmwareChannel.session(delegate: fixtureTLS) }, verify:')
    replace_once(native, '    return 1\n}', '    try! updates!.feed.configure(fixtureOrigin + "/flow", .preview)\n'
                 '    return 1\n}')
    replace_once(native, 'let response = alert.runModal()', 'let response = fixtureResponse(alert, pkg)')
    with native.open('a') as code:
        code.write('\n'+(ROOT/'tests/LocalTLS.swift').read_text()+'\n'+(probe/'update.swift').read_text())
    with (ui/'host.js').open('a') as code:
        code.write('\n'+(probe/'update.js').read_text())
    return compile_window(stage, package)


def receiver(work, firmware):
    peer = work/'receiver'
    peer.mkdir()
    shutil.copy2(firmware/'firmware/DotADV/Upgrade.hpp',peer)
    (peer/'Version.hpp').write_text('#pragma once\nnamespace dot { constexpr uint32_t firmwareBuild=2026121606; }\n')
    executable = peer/'peer'
    subprocess.run(['clang++','-std=c++17','-Wall','-Wextra','-Werror','-I',peer,'-I',firmware/'firmware/DotADV',
                    firmware/'tests/upgrade.cpp','-o',executable],check=True)
    assert subprocess.check_output([executable,'build']).strip()==b'2026121606'
    return executable


def run(releases, firmware):
    package = ROOT/'outputs/macos'/f"{CONFIG['version']}-{BUILD}-preview"/'Fovea ADV Preview.app/Contents'
    assert plistlib.loads((package/'Info.plist').read_bytes())['CFBundleVersion']==BUILD
    subprocess.run(['codesign','--verify','--strict','--deep',package.parent],check=True)
    verifier = package/'MacOS/FoveaService'
    def verify(cmd, arg, data):
        return json.loads(subprocess.check_output([verifier,cmd,arg],input=data,timeout=10))
    with tempfile.TemporaryDirectory(dir=ROOT/'.build',prefix='update-path-') as tmp:
        work = Path(tmp)
        peer = receiver(work,firmware)
        window = instrument(work,package)
        with loopback(work,releases) as (url,public,der,files,requests):
            assert public.read_bytes()==(package/'Resources/release.der').read_bytes()
            tested = verify('--verify-channel','tested',files['tested.json'])
            release = verify('--verify-channel','preview',files['preview.json'])
            assert tested['build']==2026121606 and release['build']>tested['build']
            blob = files[release['path']]
            record = verify('--verify-package',str(tested['build']),blob)
            assert all(release[k]==record[k] for k in ('version','build','bytes','sha256'))
            assert release['sha256']==hashlib.sha256(blob).hexdigest()
            # The service fixture compares each outgoing byte with the signed original.
            fixture=work/'expected.fadv'
            fixture.write_bytes(blob)
            print('Package',release['version'],release['build'],len(blob),'SHA-256',release['sha256'],flush=True)
            env=dict(os.environ,FOVEA_TEST_WINDOW=str(window),FOVEA_TEST_PEER=str(peer),
                     FOVEA_TEST_ORIGIN=url,FOVEA_TEST_TLS=str(der),FOVEA_TEST_HASH=release['sha256'],
                     FOVEA_TEST_BUILD=str(release['build']),FOVEA_SIGNED_FIXTURE=str(fixture))
            result=subprocess.run(['cargo','test','--offline','--locked','-p','fovea-adv-service',
                'tests::installation::https_window_usb','--','--ignored','--exact','--nocapture'],
                env=env,cwd=ROOT,stdout=subprocess.PIPE,text=True,timeout=150)
            print(result.stdout,flush=True)
            result.check_returncode()
            assert '1 passed;' in result.stdout and 'PASS signed service socket and C++ receiver' in result.stdout
        assert requests==[('/flow/preview.json',False),('/flow/'+release['path'],False)],requests
        print('PASS one manifest, one signed download, no credentials, cancelled review, U1 and boot readback')


if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--releases',type=Path,required=True,help='Local channel, tested 0.4.3 and newer preview')
    parser.add_argument('--firmware',type=Path,default=ROOT,help='Checkout with the C++ receiver and host peer')
    args=parser.parse_args()
    run(args.releases.resolve(),args.firmware.resolve())
