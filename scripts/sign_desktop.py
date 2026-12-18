#!/usr/bin/env python3
"""Sign a verified copy of a local Tauri preview. No submission, upload or installation."""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile

import build_desktop as desktop
import desktop_dmg as dmg
from desktop_signing import Signer, IDENTIFIER
from dist_mac import require


def stage(args):
    source = dmg.origin(desktop.BUILD) / dmg.APP
    inventory = dmg.verify_app(source, desktop.BUILD)
    Signer().verify_app(source)
    result = source.parent.with_name(source.parent.name + '-developer-id')
    if not args.rehearse:
        require(not result.exists() and not result.is_symlink(), 'Developer ID output already exists')
    signer = Signer() if args.rehearse else Signer.developer(args.developer_id)
    with tempfile.TemporaryDirectory(prefix='.sign-', dir=source.parent.parent) as temp:
        directory = Path(temp) / 'release'
        directory.mkdir()
        copy = directory / dmg.APP
        desktop.run('/usr/bin/ditto', source, copy)
        require(dmg.inventory(copy) == inventory, 'Input changed while copying')
        signer.sign_app(copy)
        if signer.local:
            try:
                signer.verify(copy / 'Contents/MacOS/FoveaService', IDENTIFIER + '.speech')
            except subprocess.CalledProcessError as error:
                if error.returncode != 3:
                    raise
                print('PASS codesign rejected a service claiming the speech identifier')
            else:
                raise ValueError('Service accepted as speech helper')
        signed = dmg.verify_app(copy, desktop.BUILD)
        mutable = {'Contents/MacOS/' + name for name in dmg.EXECUTABLES}
        mutable.add('Contents/_CodeSignature/CodeResources')
        require(signed.keys() == inventory.keys() and all(
            inventory[name] == entry or name in mutable for name, entry in signed.items()
        ), 'Signing changed a resource')
        desktop.archive(copy / 'Contents/MacOS/FoveaADV', args, signer=signer)
        dmg.package(args, directory=directory, signer=signer)
        require(dmg.inventory(source) == inventory, 'Original preview changed')
        archive, = directory.glob('*.zip')
        image, = directory.glob('installer/*.dmg')
        require(dmg.sha(archive) == archive.with_suffix('.zip.sha256').read_text().split()[0]
                and dmg.sha(image) == (image.parent / 'SHA256SUMS').read_text().split()[0],
                'Package checksum mismatch')
        report = dict(version=dmg.VERSION, build=desktop.BUILD, signing=signer.label,
                      notarized=False, published=False, zipSHA256=dmg.sha(archive), dmgSHA256=dmg.sha(image))
        (directory / 'manifest.json').write_text(json.dumps(report, indent=2) + '\n')
        if signer.local:
            print('PASS signing rehearsal, 3 runtime identities, ZIP, DMG, unchanged source. No Developer ID used.')
        else:
            require(not result.exists() and not result.is_symlink(), 'Output path changed')
            directory.rename(result)
            print('Signed preview only. Not notarized or published.', result)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument('--rehearse', action='store_true', help='Ad hoc, temporary outputs, no timestamp server')
    mode.add_argument('--developer-id', metavar='SHA1', help='Explicit Developer ID Application fingerprint. Requests secure timestamps online.')
    parser.add_argument('--previous-build', type=int, help='Older preview for a temporary rollback drill')
    parser.set_defaults(verify_isolated=True, verify_live=False)
    stage(parser.parse_args())
