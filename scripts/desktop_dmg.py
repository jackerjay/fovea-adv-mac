#!/usr/bin/env python3
"""Create and verify a full or standard preview DMG. Only temporary copies take part in the rollback drill."""
import argparse
import hashlib
import json
from pathlib import Path
import plistlib
import re
import shutil
import stat
import subprocess
from tempfile import TemporaryDirectory

import build_desktop as desktop
from desktop_signing import Signer
from dist_mac import TARGET, binaries, check_load_commands, copy_from_image, output, require

ROOT = desktop.ROOT
NAME = desktop.CONFIG['productName']
VERSION = desktop.CONFIG['version']
APP = NAME + '.app'
ICONS = {APP: (144, 213), 'Applications': (480, 213)}
EXECUTABLES = ('FoveaADV', 'FoveaService', 'FoveaSpeech')


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def inventory(app):
    """Compare file contents, directories, executable bits and all relative names."""
    require(app.is_dir() and not app.is_symlink(), 'Missing application bundle')
    result = {}
    for path in sorted(app.rglob('*')):
        mode = path.lstat().st_mode
        require(stat.S_ISREG(mode) or stat.S_ISDIR(mode), f'Unexpected entry {path.name}')
        result[str(path.relative_to(app))] = [stat.S_IMODE(mode), sha(path) if stat.S_ISREG(mode) else None]
    return result


def verify_app(app, build, *, current=True, standard=False):
    tree = inventory(app)
    info = plistlib.loads((app / 'Contents/Info.plist').read_bytes())
    require(info['CFBundleIdentifier'] == 'com.fovea.adv.preview' and info['CFBundleVersion'] == str(build)
            and info['CFBundleShortVersionString'] == VERSION and info['CFBundleExecutable'] == EXECUTABLES[0]
            and info['LSMinimumSystemVersion'] == TARGET, 'Wrong app, build or deployment target')
    macos = app / 'Contents/MacOS'
    files = sorted(binaries(app))
    require(set(files) == {macos / name for name in EXECUTABLES}, 'Unexpected native components')
    require(not any(p.endswith(('.py', '.pyc', '.zip', '.fadv')) for p in tree), 'Unexpected runtime payload')
    check_load_commands(output('otool', '-arch', 'arm64', '-l', *files), len(files), app)
    output('codesign', '--verify', '--deep', '--strict', app)
    for file in files:
        output('codesign', '--verify', '--strict', file)
        require('python' not in output('otool', '-L', file).lower(), 'Unexpected Python dependency')
    if current:
        recovery = app / 'Contents/Resources/recovery'
        if standard:
            require(not recovery.exists() and not recovery.is_symlink(), 'Unexpected recovery images')
            require(not any(name.endswith('.bin') for name in tree), 'Unexpected flash image')
        else:
            desktop.desktop_recovery.validate(recovery)
        notice = app / 'Contents/Resources/ThirdPartyNotices.txt'
        text = notice.read_text()
        require(all(k in text for k in ['tauri ', 'rusqlite ', 'getrandom ', 'espflash ', 'serialport ', 'ADV-Theme-Credits.md',
                                         'ICON-LICENSE.txt', 'ADV-FONT-LICENSE.txt']), 'Missing license inventory')
        require((app / 'Contents/Resources/release.der').read_bytes() == (ROOT / 'core/src/release.der').read_bytes(),
                'Update trust root changed')
    return tree


def origin(build):
    require(str(build).isdecimal(), 'Invalid build')
    path = ROOT / 'outputs/macos' / f'{VERSION}-{build}-preview'
    require(path.resolve() == path, 'Unexpected preview path')
    return path


def drill(work, previous, copied, new_tree):
    """Exercise a full two-way swap. Never move a source app or run the old version."""
    require(0 < previous < int(desktop.BUILD), 'Expected an older preview build')
    source = origin(previous) / APP
    old_tree = verify_app(source, previous, current=False)
    current = work / '临时升级 Applications' / APP
    current.parent.mkdir()
    desktop.run('ditto', source, current)
    require(inventory(current) == old_tree, 'Incomplete baseline copy')
    backup = work / 'Previous.app'
    current.rename(backup)
    copied.rename(current)
    require(verify_app(current, desktop.BUILD) == new_tree, 'Upgrade verification failed')
    current.rename(copied)
    backup.rename(current)
    require(verify_app(current, previous, current=False) == old_tree, 'Rollback verification failed')
    require(inventory(source) == old_tree, 'Baseline modified')
    print(f'PASS sandboxed rollback {previous} -> {desktop.BUILD} -> {previous} including {len(old_tree)} entries')
    return dict(previous=previous, restored=True, entries=len(old_tree))


def package(args, *, directory=None, signer=None):
    from dmgbuild import build_dmg
    standard = getattr(args, 'without_recovery', False)
    if standard and args.previous_build is not None:
        raise ValueError('Use the full package for the local rollback drill')
    if directory is None:
        directory = origin(desktop.BUILD)
        if standard:
            directory = directory.with_name(directory.name + '-standard')
            require(directory.resolve() == directory, 'Unexpected standard preview path')
    signer = signer or Signer()
    source = directory / APP
    tree = verify_app(source, desktop.BUILD, standard=standard)
    signer.verify_app(source)
    channel = 'preview' if signer.local else 'preview-developer-id'
    if standard:
        channel += '-standard'
    stem = f'Fovea-ADV-{VERSION}-{desktop.BUILD}-{channel}-arm64'
    result = directory / 'installer'
    require(not result.exists() and not result.is_symlink(), 'An installer already exists for this build')
    with TemporaryDirectory(dir=directory) as temporary:
        work = Path(temporary)
        release = work / 'package'
        release.mkdir()
        label = f'{VERSION} ({desktop.BUILD})   ·   ' + ('Preview' if standard else '本地预览' if signer.local else 'Developer ID')
        desktop.run('xcrun', 'swift', ROOT / 'scripts/MacInstaller.swift', work, ROOT / 'prototype/brand',
                    label, TARGET, NAME)
        image = release / (stem + '.dmg')
        build_dmg(str(image), NAME, settings={
            'files': [str(source)], 'symlinks': {'Applications': '/Applications'},
            'background': str(work / 'Install.png'), 'icon': str(source / 'Contents/Resources/FoveaADV.icns'),
            'window_rect': ((150, 140), (624, 360)), 'icon_locations': ICONS,
            'icon_size': 106, 'text_size': 14,
        })
        signer.sign(image)
        copy = copy_from_image(image, work, name=APP, icons=ICONS)
        require(verify_app(copy, desktop.BUILD, standard=standard) == tree == inventory(source), 'DMG content differs from build')
        signer.verify_app(copy)
        # The copy is now detached from its volume. Verify the actual relocated app.
        desktop.verify(copy / 'Contents/MacOS/FoveaADV', args)
        rollback = drill(work, args.previous_build, copy, tree) if args.previous_build is not None else None
        # Reject a damaged copy and preserve the source and volume.
        with (copy / 'Contents/Resources/release.der').open('ab') as f:
            f.write(b'\x00')
        bad = subprocess.run(['codesign', '--verify', '--strict', '--deep', copy], capture_output=True)
        require(bad.returncode != 0, 'Corruption was not detected')
        fingerprint = sha(image)
        report = dict(archive=image.name, version=VERSION, build=desktop.BUILD, identifier='com.fovea.adv.preview',
                      signing=signer.label, notarized=False, arch='arm64', minimumOS=TARGET,
                      sha256=fingerprint, bytes=image.stat().st_size, layout=ICONS, readOnlyMount=True,
                      copiedContents=tree, isolatedWindow=args.verify_isolated, liveObserver=args.verify_live,
                      damagedCopyRejected=True, rollback=rollback)
        (release / 'manifest.json').write_text(json.dumps(report, indent=2, ensure_ascii=False) + '\n')
        for name in ('SHA256SUMS', image.name + '.sha256'):
            (release / name).write_text(f'{fingerprint}  {image.name}\n')
        shutil.copyfile(work / 'Install@2x.png', release / 'Background.png')
        release.rename(result)
        print('PASS', signer.label, 'DMG, Finder layout, copy, signatures, no Python runtime, notices and damage rejection')
        print(result / image.name, fingerprint)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--without-recovery', action='store_true', help='Use the standard CI build without local images')
    parser.add_argument('--previous-build', type=int, help='Older local preview for an optional rollback drill')
    parser.add_argument('--verify-isolated', action='store_true', help='Audit a copy in a disposable home')
    parser.add_argument('--verify-live', action='store_true', help='Read the existing owner using the detached copy')
    package(parser.parse_args())
