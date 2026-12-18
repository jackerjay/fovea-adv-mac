"""Exercise the distribution checks without running any app or requiring a signing certificate."""
from pathlib import Path
import struct
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "scripts"))
import dist_mac as dist


class MacDistribution(unittest.TestCase):
    def setUp(self):
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.app = Path(directory.name).resolve() / "测试 Fovea ADV.app"
        self.app.mkdir()

    def test_developer_id_only(self):
        good, other = "A" * 40, "B" * 40
        identities = f'  1) {good} "Developer ID Application: Test"\n  2) {other} "Apple Development: Test"'
        dist.check_identity(good, identities)
        for value in (other, good[:8], "-", "", "C" * 40):
            with self.subTest(value=value), self.assertRaises(ValueError):
                dist.check_identity(value, identities)
        with self.assertRaises(ValueError):
            dist.check_identity(good, identities.replace("Application", "Installer"))

    @unittest.skipUnless(sys.platform == "darwin", "requires AppKit and iconutil")
    def test_development_and_installer_share_the_dock_icon(self):
        work = self.app.parent
        icon = dist.mac.build_artwork(work)
        first = icon.read_bytes()
        self.assertFalse((work / "Install.png").exists())
        packaged = work / "packaged"
        packaged.mkdir()
        self.assertEqual(first, dist.mac.build_artwork(packaged, dist.TARGET).read_bytes())
        self.assertTrue((packaged / "Install@2x.png").is_file())
        decoded = work / "decoded.iconset"
        subprocess.run(["iconutil", "-c", "iconset", icon, "-o", decoded], check=True)
        for size in (16, 32, 128, 256, 512):
            for suffix, scale in (("", 1), ("@2x", 2)):
                file = decoded / f"icon_{size}x{size}{suffix}.png"
                self.assertEqual(struct.unpack(">II", file.read_bytes()[16:24]), (size * scale,) * 2)

    def test_system_floor_includes_helpers(self):
        records = f"{self.app}/a:\n minos 11.0\n{self.app}/b:\n minos 14.0.0\n"
        dist.check_load_commands(records, 2, self.app)
        with self.assertRaises(ValueError):
            dist.check_load_commands(records, 3, self.app)
        with self.assertRaises(ValueError):
            dist.check_load_commands(records.replace("14.0.0", "14.1"), 2, self.app)

    def test_runtime_paths(self):
        def check(link):
            lines = f"{self.app}/Contents/Resources/a:\n minos 11.0\n path {link} (offset 12)\n"
            dist.check_load_commands(lines, 1, self.app)
        for good in ("@loader_path/../..", "@rpath/libpython3.14.dylib", "/usr/lib/libSystem.B.dylib"):
            check(good)
        for bad in ("@loader_path/../../..", "/opt/homebrew/lib", "/usr/local/lib", "/usr/lib/../../tmp"):
            with self.subTest(link=bad), self.assertRaises(ValueError):
                check(bad)

    def test_personal_data_and_unlisted_images_rejected(self):
        for name in ["release.key", "voice.wav", "history.sqlite3", "hooks.json", "dump.bin", "driver.dll"]:
            file = self.app / name
            file.touch()
            with self.subTest(name=name), self.assertRaises(ValueError):
                dist.binaries(self.app)
            file.unlink()

    def test_arm64_and_symlinks(self):
        file = self.app / "worker"
        file.write_bytes(bytes.fromhex("cf fa ed fe 0c 00 00 01"))
        (self.app / "current").symlink_to(file.name)
        self.assertEqual(dist.binaries(self.app), [file])
        file.write_bytes(bytes.fromhex("cf fa ed fe 07 00 00 01"))
        with self.assertRaises(ValueError):
            dist.binaries(self.app)
        file.write_bytes(b"data")
        (self.app / "external").symlink_to("..")
        with self.assertRaises(ValueError):
            dist.binaries(self.app)

    def test_detach_on_verification_error(self):
        mount = self.app.parent / "mounted"
        with patch.object(dist.subprocess, "run") as run:
            with self.assertRaises(ValueError), dist.mount_readonly("image.dmg", mount):
                raise ValueError("failed validation")
        self.assertEqual(run.call_count, 2)
        self.assertIn("-readonly", run.call_args_list[0].args[0])
        self.assertEqual(run.call_args.args[0], ["hdiutil", "detach", "-quiet", mount])
