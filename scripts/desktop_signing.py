"""Code signing for the three Tauri executables and their disk image.

Ad hoc signatures never request a certificate or use a timestamp server.
Developer ID is an explicit certificate fingerprint, never an automatic choice.
"""
from dataclasses import dataclass
import os
from pathlib import Path
import re
import subprocess

from dist_mac import check_identity, output, require

IDENTIFIER = 'com.fovea.adv.preview'
HELPERS = {'FoveaService': '.service', 'FoveaSpeech': '.speech'}


@dataclass(frozen=True)
class Signer:
    identity: str = '-'

    def __post_init__(self):
        if self.identity != '-':
            require(re.fullmatch('[0-9A-F]{40}', self.identity), 'Expected a certificate SHA-1 fingerprint')

    @classmethod
    def developer(cls, fingerprint):
        signer = cls(fingerprint.upper())
        require(signer.identity != '-', 'Ad hoc is not Developer ID')
        check_identity(signer.identity, output('/usr/bin/security', 'find-identity', '-v', '-p', 'codesigning'))
        return signer

    @property
    def local(self):
        return self.identity == '-'

    @property
    def label(self):
        return 'local ad hoc' if self.local else 'Developer ID Application'

    def sign(self, target: Path, identifier=None):
        command = ['/usr/bin/codesign', '--force', '--sign', self.identity,
                   '--timestamp=none' if self.local else '--timestamp']
        if identifier:
            command.extend(['--identifier', identifier, '--options', 'runtime'])
        subprocess.run([*command, target], check=True, timeout=120)
        self.verify(target, identifier)

    def verify(self, target: Path, identifier=None):
        conditions = []
        if identifier:
            conditions.append(f'identifier "{identifier}"')
        if not self.local:
            conditions.extend(['anchor apple generic', f'certificate leaf = H"{self.identity}"'])
        constraints = ['-R', '=' + ' and '.join(conditions)] if conditions else []
        output('/usr/bin/codesign', '--verify', '--strict', *constraints, target)
        details = subprocess.check_output(['/usr/bin/codesign', '--display', '--verbose=4', target],
                                          text=True, stderr=subprocess.STDOUT, timeout=30,
                                          env={**os.environ, 'LC_ALL': 'C'})
        if identifier:
            require(re.search(r'^CodeDirectory .*flags=0x[0-9a-f]+\([^)]*\bruntime\b', details, re.M),
                    'Hardened runtime missing')
        if self.local:
            require('Signature=adhoc' in details.splitlines(), 'Expected a local signature')
        else:
            require(re.search(r'^Authority=Developer ID Application: .+', details, re.M)
                    and re.search(r'^Timestamp=.+', details, re.M),
                    'Missing Developer ID Application signature or secure timestamp')

    def sign_app(self, app: Path):
        for name, suffix in HELPERS.items():
            self.sign(app / 'Contents/MacOS' / name, IDENTIFIER + suffix)
        self.sign(app, IDENTIFIER)
        self.verify_app(app)

    def verify_app(self, app: Path):
        output('/usr/bin/codesign', '--verify', '--strict', '--deep', app)
        for name, suffix in {**HELPERS, 'FoveaADV': ''}.items():
            self.verify(app / 'Contents/MacOS' / name, IDENTIFIER + suffix)
