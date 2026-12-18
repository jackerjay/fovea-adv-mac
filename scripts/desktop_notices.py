"""Build a local inventory from locked, target-filtered Cargo metadata. Never fetch."""
import hashlib
import json
from pathlib import Path
import re
import subprocess

ROOT = Path(__file__).resolve().parents[1]
NOTICE = ROOT / 'mac/licenses'
# Some crate archives lack the repository-wide license file. The five
# published objc2 source revisions contain the identical LICENSE.md blob.
OBJC_REVS = {
    'b4167b582b2f75f9a1be75495c41b765344fd03c',
    '8852b424193ca41602281b3d7540d7c8ed51e49a',
    'd7d2fa23ceaa5e6096c923b081040e5d81b3b9df',
    '7b1abfd750a2cacaea71d6a56ecfb83cb7de560b',
    '8d214f5477365ffcbcbb7de058c86ed9a518efb7',
}
ASSETS = ['ADV-FONT-LICENSE.txt', 'ADV-Theme-Credits.md', 'ICON-LICENSE.txt']


def documents(package, mpl):
    base = Path(package['manifest_path']).parent
    files = [p for p in sorted(base.iterdir()) if p.is_file() and
             re.match(r'^(?:LICEN[SC]E|COPYING|NOTICE|UNLICENSE)(?:$|[-_.])', p.name, re.I)]
    if files:
        return [(p.name, p) for p in files]
    revision = json.loads((base / '.cargo_vcs_info.json').read_text())['git']['sha1']
    repo = package['repository']
    if repo == 'https://github.com/madsmtm/objc2' and revision in OBJC_REVS:
        return [(f'{repo}/blob/{revision}/LICENSE.md', NOTICE / 'objc2.txt'),
                ('https://github.com/spdx/license-list-data/blob/v3.25.0/text/MIT.txt', NOTICE / 'MIT-template.txt')]
    if (package['name'] == 'alloc-stdlib' and repo == 'https://github.com/dropbox/rust-alloc-no-stdlib'
            and revision == '0a81fd6928ea3b33c8cd484aa4575d50ffb98012'):
        return [(f'{repo}/blob/{revision}/LICENSE', NOTICE / 'alloc-stdlib.txt')]
    if package['name'] == 'selectors' and package['license'] == 'MPL-2.0':
        return [('MPL-2.0 (same standard text as cssparser)', mpl)]
    if package['name'] == 'deku_derive' and revision == '8b1f5af4dbe082007a6c807871f955e5993a54c6':
        parent = base.parent / ('deku-' + package['version'])
        if json.loads((parent / '.cargo_vcs_info.json').read_text())['git']['sha1'] == revision:
            return [(f'{repo}/blob/{revision}/LICENSE-MIT', parent / 'LICENSE-MIT')]
    if package['name'] == 'esp-metadata-generated' and revision == 'b70182e37b364eee2686799194ffae10783f3a0a':
        return [(f'{repo}/blob/{revision}/LICENSE-MIT', NOTICE / 'esp-metadata-MIT.txt')]
    if package['name'] == 'parse_int' and revision == '2b7989bf4793c54785217162913000d2cfb6be52':
        return [(f'{repo}/-/blob/{revision}/README.md#license', base / 'README.md'),
                ('https://spdx.org/licenses/MIT.html', NOTICE / 'MIT-template.txt')]
    raise ValueError(f"License inventory missing for {package['name']} {package['version']}")


def notices(resources, arch, ui):
    triple = {'arm64': 'aarch64-apple-darwin', 'x86_64': 'x86_64-apple-darwin'}[arch]
    metadata = json.loads(subprocess.check_output([
        'cargo', 'metadata', '--offline', '--locked', '--format-version', '1',
        '--filter-platform', triple], cwd=ROOT))
    packages = sorted((p for p in metadata['packages'] if p['source']),
                      key=lambda p: (p['name'], p['version']))
    mpl = next(Path(p['manifest_path']).parent / 'LICENSE' for p in packages
               if p['name'] == 'cssparser' and p['license'] == 'MPL-2.0')
    lines = ['Fovea ADV · Third-party notices', '',
             f'Cargo packages for {triple} including build and test dependencies ({len(packages)})',
             'Identical text is included once. See the numbered documents below.',
             'Third-party artwork, icon and font credits follow the dependency notices.', '']
    docs = {}
    for package in packages:
        name, version = package['name'], package['version']
        info = [f'{name} {version}    {package["license"] or "See license file"}',
                f'https://crates.io/crates/{name}/{version}']
        if package['authors']:
            info.append(', '.join(package['authors']))
        for label, path in documents(package, mpl):
            text = path.read_text(encoding='utf-8-sig').strip()
            if not text:
                raise ValueError(f'Empty license in {name}')
            digest = hashlib.sha256(text.encode()).hexdigest()
            number, _ = docs.setdefault(digest, (len(docs) + 1, text))
            info.append(f'  [{number}] {label}')
        lines.extend(info + [''])
    lines.extend(['esp-flasher-stub v1.4.1 · MIT',
                  'https://github.com/espressif/esp-flasher-stub/blob/v1.4.1/LICENSE-MIT',
                  (NOTICE / 'esp-flasher-stub-MIT.txt').read_text().strip(), '',
                  'Cardputer ADV User Demo ADV-V0.3 · M5Stack · local recovery only',
                  'https://github.com/m5stack/M5Cardputer-UserDemo/releases/tag/ADV-V0.3', ''])
    for number, text in docs.values():
        lines.extend([f'[{number}]', text, ''])
    for name in ASSETS:
        lines.extend([name, (ui / name).read_text().strip(), ''])
    result = '\n'.join(lines)
    if any(p in result for p in (str(ROOT), str(Path.home()))):
        raise ValueError('Local build path leaked into the license inventory')
    (resources / 'ThirdPartyNotices.txt').write_text(result, encoding='utf-8')
    print(f'Included {len(packages)} Cargo packages, {len(docs)} license documents and {len(ASSETS)} asset credits')
