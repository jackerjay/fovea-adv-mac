"""Stage fixed local recovery inputs only. No builds, downloads or device operations."""
import argparse
import hashlib
import json
import os
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parents[1]
CATALOG = json.loads((ROOT / 'recovery/catalog.json').read_text())


def checked(path, entry):
    if path.is_symlink() or not path.is_file() or path.stat().st_size != entry['size']:
        raise ValueError(f"Missing or invalid recovery input: {path.name}")
    raw = path.read_bytes()
    if hashlib.sha256(raw).hexdigest() != entry['sha']:
        raise ValueError(f"Unexpected recovery input digest: {path.name}")
    return raw


def prepare(output, required):
    entries = CATALOG['files']
    inputs = ROOT / 'outputs'
    if not required and any(not (inputs / e['source']).exists() for e in entries.values()):
        print("Recovery images unavailable. Firmware recovery disabled in this build.")
        return
    output.mkdir()
    for label, entry in entries.items():
        (output / label).write_bytes(checked(inputs / entry['source'], entry))
    validate(output)


def validate(output):
    entries = CATALOG['files']
    if output.is_symlink() or set(p.name for p in output.iterdir()) != set(entries):
        raise ValueError('Unexpected recovery resources')
    for label, entry in entries.items():
        checked(output / label, entry)


def stage(source):
    entries = CATALOG['files'].values()
    dest = ROOT / 'outputs'
    # Only fixed, public release bytes. Never stage a dump, signing key or user backup.
    source = source.resolve()
    files = [(e, checked(source / e['source'], e)) for e in entries]
    for entry, blob in files:
        target = dest / entry['source']
        if target.resolve() != target:
            raise ValueError('Recovery input path contains symlinks')
        if target.exists():
            checked(target, entry)
            continue
        target.parent.mkdir(parents=True, exist_ok=True)
        with target.open('xb') as stream:
            stream.write(blob)
        checked(target, entry)
    print('Staged six pinned recovery inputs including the 0.4.3 signed package')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--stage-from', type=Path, help='Known release input directory to import')
    parser.add_argument('--test', action='store_true', help='Exercise the Rust planner against in-memory flash')
    args = parser.parse_args()
    if args.stage_from:
        stage(args.stage_from)
    with TemporaryDirectory() as tmp:
        root = Path(tmp) / 'recovery'
        prepare(root, required=not args.test)
        if args.test:
            if not root.is_dir():
                if any((ROOT / 'outputs' / e['source']).is_file() for e in CATALOG['files'].values()):
                    raise SystemExit('Incomplete local recovery input set')
                print('Source-only checkout. Signed ROM fixture checks skipped.')
                raise SystemExit(0)
            subprocess.run(['cargo', 'test', '--offline', '--locked', '-p', 'fovea-adv-recovery',
                            '--', '--ignored'], cwd=ROOT, check=True, env=dict(os.environ, FOVEA_RECOVERY_INPUTS=str(root)))
    print('Recovery input SHA-256 checks passed')
