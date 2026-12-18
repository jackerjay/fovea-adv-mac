"""Exercise identity selection and signature failures without opening a keychain."""
from pathlib import Path
import subprocess
import sys
import unittest
from unittest.mock import patch, call

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'scripts'))
import desktop_signing as signing

PIN = 'B' * 40
ROLE = signing.IDENTIFIER + '.service'
APP = Path('Preview.app')
DETAIL = '''CodeDirectory v=20500 size=1 flags=0x10000(runtime)
Authority=Developer ID Application: Test
Timestamp=Dec 17, 2026 at 12:00:00 PM
'''


class SigningTest(unittest.TestCase):
    def test_fingerprint_only_no_fallback(self):
        with patch.object(signing, 'output') as listing:
            for invalid in ['-', '', 'Developer ID Application', PIN[:12], PIN + '0', 'Q' * 40]:
                with self.subTest(invalid=invalid), self.assertRaises(ValueError):
                    signing.Signer.developer(invalid)
            listing.assert_not_called()
            listing.return_value = f'  1) {PIN} "Developer ID Installer: Test"'
            with self.assertRaises(ValueError):
                signing.Signer.developer(PIN)
            listing.return_value = f'  1) {PIN} "Developer ID Application: Test"'
            self.assertEqual(signing.Signer.developer(PIN.lower()).identity, PIN)
            with self.assertRaises(ValueError):
                signing.Signer.developer('C' * 40)

    def test_helpers_signed_before_bundle(self):
        with patch.object(signing.Signer, 'sign') as sign, patch.object(signing.Signer, 'verify_app') as verify:
            signing.Signer(PIN).sign_app(APP)
            self.assertEqual(sign.call_args_list, [
                call(APP / 'Contents/MacOS/FoveaService', ROLE),
                call(APP / 'Contents/MacOS/FoveaSpeech', signing.IDENTIFIER + '.speech'),
                call(APP, signing.IDENTIFIER)])
            verify.assert_called_once_with(APP)

    def test_local_is_offline_and_developer_pins_every_component(self):
        with patch.object(signing.subprocess, 'run') as run, patch.object(signing.Signer, 'verify') as verify:
            signing.Signer().sign(APP, signing.IDENTIFIER)
            self.assertIn('--timestamp=none', run.call_args.args[0])
            signing.Signer(PIN).sign(APP, signing.IDENTIFIER)
            self.assertIn('--timestamp', run.call_args.args[0])
            self.assertIn('runtime', run.call_args.args[0])
            signing.Signer(PIN).sign(Path('Test.dmg'))
            self.assertNotIn('runtime', run.call_args.args[0])
            self.assertEqual(verify.call_count, 3)
        with patch.object(signing, 'output') as code, patch.object(signing.subprocess, 'check_output', return_value=DETAIL):
            signer = signing.Signer(PIN)
            signer.verify_app(APP)
            signer.verify(Path('Test.dmg'))
            requirements = [c.args[-2] for c in code.call_args_list if '-R' in c.args]
            self.assertEqual(len(requirements), 4)
            for req in requirements:
                self.assertIn(f'certificate leaf = H"{PIN}"', req)
                self.assertIn('anchor apple generic', req)
            self.assertIn(f'identifier "{ROLE}"', requirements[0])
            code.side_effect = subprocess.CalledProcessError(3, 'codesign')
            with self.assertRaises(subprocess.CalledProcessError):
                signer.verify(APP, signing.IDENTIFIER)

    def test_missing_timestamp_wrong_authority_or_runtime_are_rejected(self):
        with patch.object(signing, 'output'), patch.object(signing.subprocess, 'check_output') as details:
            for before, after in [('Timestamp=', 'Signed Time='), ('runtime','adhoc'),
                                  ('Developer ID Application', 'Apple Development')]:
                details.return_value = DETAIL.replace(before, after)
                with self.subTest(before=before), self.assertRaises(ValueError):
                    signing.Signer(PIN).verify(APP, ROLE)
            details.return_value = DETAIL
            with self.assertRaises(ValueError):
                signing.Signer().verify(APP, ROLE)


if __name__ == '__main__':
    unittest.main()
