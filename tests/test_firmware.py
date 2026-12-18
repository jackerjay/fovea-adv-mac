"""Exercise the production session with an in-memory flash and no serial access."""
from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch
import sys

import adv_firmware as fw
from adv_audio import VoiceBusy

OUTPUTS = Path(__file__).resolve().parents[1] / "outputs"


class MemoryBoard:
    port = "/dev/cu.usbmodemTest"
    serial = "example"
    reset_called = False
    corrupt = False

    def __init__(self, images, source="r2"):
        self.memory = bytearray(b"\xff" * 0x800000)
        self.writes = []
        keys = ("stock",) if source == "stock" else ("boot", "table", "ota", source)
        for key in keys:
            blob = images[key]
            start = fw.OFFSETS[key]
            self.memory[start:start+len(blob)] = blob
        self.memory[0x9001:0x9004] = b"nvs"

    def check(self):
        return self.serial

    def read(self, address, count, progress=None):
        if progress:
            progress(count, count, address)
        return bytes(self.memory[address:address+count])

    def write(self, parts, progress):
        for address, blob in parts:
            self.writes.append(address)
            self.memory[address:address+len(blob)] = blob
            progress(len(blob), len(blob))
        if self.corrupt:
            self.memory[fw.APP+1024] ^= 1

    def reset(self):
        self.reset_called = True


class FlashTests(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.events = []
        self.images = {key: bytes([i]) * size for i, (key, (_, size, _)) in enumerate(fw.FILES.items(), 1)}
        self.enterContext(patch.object(fw, "catalog", return_value=self.images))
        self.board = MemoryBoard(self.images)

    def inspect(self, source=None):
        if source:
            self.board = MemoryBoard(self.images, source)
        session = fw.Session(self.board, OUTPUTS, self.events.append, self.root)
        session.inspect()
        return session

    def test_only_app_written_and_token_consumed(self):
        s = self.inspect()
        token = s.token
        self.assertEqual(self.board.writes, [])
        s.confirm(token, "update")
        self.assertEqual(self.board.writes, [fw.APP])
        self.assertEqual(self.board.read(0x9001, 3), b"nvs")
        self.assertEqual(self.events[-1]["stage"], "verified")
        self.assertTrue(self.board.reset_called)
        with self.assertRaises(fw.Refused):
            s.confirm(token, "update")

    def test_install_rollback_restore(self):
        s = self.inspect("stock")
        self.assertEqual(s.source.actions, ("install",))
        s.confirm(s.token, "install")
        self.assertEqual(self.board.writes, [0, 0x8000, 0xe000, 0x10000])
        s = self.inspect()
        self.assertEqual(s.source.name, "app")
        s.confirm(s.token, "rollback")
        self.assertEqual(self.inspect().source.name, "r2")
        self.board.writes = []
        s = self.inspect()
        s.confirm(s.token, "restore")
        self.assertEqual(self.board.writes, [0])
        self.assertEqual(self.inspect().source.name, "stock")

    def test_stale_plan_wrong_action_and_swapped_usb(self):
        for case in ("expired", "other", "wrong", "invalid", "layout"):
            s = self.inspect("r2")
            if case == "expired":
                s.deadline = 0
            if case == "other":
                self.board.serial = "different"
            if case == "layout":
                self.board.memory[0x8000] ^= 1
            with self.assertRaises(fw.Refused):
                s.confirm("invalid" if case == "invalid" else s.token, "install" if case == "wrong" else "update")
            self.assertEqual(self.board.writes, [])
            self.assertIsNone(s.token)

    def test_unknown_and_non_app0_fail_closed(self):
        for offset in (0, 0x8000, 0xe000, 0xf000, fw.APP + 1024):
            self.board.memory[offset] ^= 1
            with self.assertRaises(fw.Refused):
                self.inspect()
            self.assertFalse(self.board.writes)
            self.board.memory[offset] ^= 1

    def test_failed_verification_retry_same_device_only(self):
        s = self.inspect()
        self.board.corrupt = True
        with self.assertRaisesRegex(fw.Refused, "verify"):
            s.confirm(s.token, "update")
        self.assertFalse(self.board.reset_called)
        self.assertNotIn("verified", [e["stage"] for e in self.events])
        self.board.serial = "different"
        with self.assertRaises(fw.Refused):
            self.inspect()
        self.board.serial = "example"
        self.board.corrupt = False
        retry = self.inspect()
        self.assertEqual(retry.source.name, "interrupted")
        retry.confirm(retry.token, "update")
        self.assertTrue(self.board.reset_called)
        self.assertFalse(retry.journal.exists())

    def test_readback_interrupted_does_not_need_second_write(self):
        s = self.inspect()
        s.journal.write_text("update")
        self.board = MemoryBoard(self.images, "app")
        recovered = self.inspect()
        self.assertEqual(recovered.stage, "verified")
        self.assertIsNone(recovered.token)
        self.assertFalse(recovered.journal.exists())
        self.assertFalse(self.board.reset_called)
        self.assertFalse(self.board.writes)

    def test_damaged_image_needs_explicit_rescue_and_recheck(self):
        self.board.memory[fw.APP + 100] ^= 1
        with self.assertRaisesRegex(fw.Refused, "layout"):
            self.inspect()
        rescue = fw.Session(self.board, OUTPUTS, self.events.append, self.root, mode="rescue")
        rescue.inspect()
        self.assertEqual(rescue.source.actions, ("update",))
        self.board.memory[fw.APP + 110] ^= 1
        with self.assertRaisesRegex(fw.Refused, "changed"):
            rescue.confirm(rescue.token, "update")
        self.assertFalse(self.board.writes)
        rescue.inspect()
        rescue.confirm(rescue.token, "update")
        self.assertEqual(self.board.writes, [fw.APP])

    def test_app1_and_rollback_selector(self):
        import struct, zlib
        def sector(seq, state):
            record = bytearray(b"\xff" * 4096)
            struct.pack_into("<I", record, 0, seq)
            struct.pack_into("<II", record, 24, state, zlib.crc32(record[:4], 0xffffffff))
            return record
        self.board.memory[0xe000:0x10000] = sector(1, 2) + sector(2, 2)
        old = self.images["m41"]
        self.board.memory[fw.APP1:fw.APP1+len(old)] = old
        rescue = fw.Session(self.board, OUTPUTS, self.events.append, self.root, mode="rescue")
        rescue.inspect()
        self.assertEqual(rescue.source.slot, fw.APP1)
        self.assertIn("0x340000", self.events[-1]["options"][0]["parts"][0]["range"])
        rescue.confirm(rescue.token, "update")
        self.assertEqual(self.board.writes, [fw.APP1])
        self.assertEqual(self.board.read(fw.APP, len(self.images["r2"])), self.images["r2"])
        default = self.images["ota"]
        for pending in (0, 1, 22):
            with self.assertRaisesRegex(fw.Refused, "slot"):
                fw.active_slot(sector(1, 2)+sector(2, pending), default)
        self.assertEqual(fw.active_slot(sector(1, 2)+sector(2, 4), default), fw.APP)
        self.assertEqual(fw.active_slot(sector(3, 2)+sector(2, 2), default), fw.APP)

    def test_install_and_rescue_are_separate(self):
        for source, mode in (("stock", "rescue"), ("app", "first")):
            board = MemoryBoard(self.images, source)
            check = fw.Session(board, OUTPUTS, self.events.append, self.root, mode=mode)
            with self.assertRaises(fw.Refused):
                check.inspect()
            self.assertFalse(board.writes)

    def test_legacy_install_offers_only_receiver_migration(self):
        board = MemoryBoard(self.images, "m40")
        check = fw.Session(board, OUTPUTS, self.events.append, self.root, mode="first")
        check.inspect()
        self.assertEqual(check.actions, ("update",))
        self.assertFalse(board.writes)
        with self.assertRaisesRegex(fw.Refused, "expired"):
            check.confirm(check.token, "restore")
        check.inspect()
        check.confirm(check.token, "update")
        self.assertEqual(board.writes, [fw.APP])
        self.assertEqual(board.read(0x9001, 3), b"nvs")

    def test_cancel_and_voice_busy(self):
        session = fw.Session
        with patch.object(fw, "usb_port", return_value=self.board.port), \
                patch.object(fw, "voice_lease") as lease, patch.object(fw, "connect") as connect, \
                patch.object(fw, "Session", wraps=lambda *args, **kwargs: session(*args, root=self.root, **kwargs)):
            connect.return_value.__enter__.return_value = self.board
            fw.run_once(OUTPUTS, self.events.append, lambda _: None)
            self.assertEqual(self.events[-1]["stage"], "cancelled")
            lease.side_effect = VoiceBusy()
            fw.run_once(OUTPUTS, self.events.append, lambda _: None)
            self.assertEqual(self.events[-1]["reason"], "busy")
            self.assertEqual(connect.call_count, 1)
            self.assertFalse(self.board.writes)


class Limits(unittest.TestCase):
    def test_usb_retry_splits_only_failed_read_without_writing(self):
        class FatalError(Exception):
            pass

        stream = bytes(range(256)) * 9
        esp = Mock()
        def read(offset, size):
            if offset == 1024 and size > 256:
                raise FatalError()
            return stream[offset:offset+size]
        esp.read_flash.side_effect = read
        board = fw.Board("test", esp)
        with patch.dict(sys.modules, {"esptool.util": SimpleNamespace(FatalError=FatalError)}):
            self.assertEqual(board.read(0, len(stream)), stream)
            self.assertEqual(esp.flush_input.call_count, 2)
            esp.read_flash.side_effect = FatalError()
            with self.assertRaises(FatalError):
                board.read(0, 1024)
            self.assertEqual(esp.flush_input.call_count, 5)
            esp.write_flash.assert_not_called()

    def test_single_download_port(self):
        good = SimpleNamespace(device=MemoryBoard.port, vid=0x303a, pid=0x1001)
        other = SimpleNamespace(device="/dev/cu.Bluetooth", vid=None, pid=None)
        self.assertEqual(fw.eligible_port([good, other]), good.device)
        runtime = SimpleNamespace(device=MemoryBoard.port, vid=0x303a, pid=0x1001, product="Fovea ADV")
        for ports in ([good, good], [other], [runtime], []):
            with self.assertRaises(fw.Refused):
                fw.eligible_port(ports)

    def test_chip_checks(self):
        for key, value in (("CHIP_NAME", "ESP32"), ("secure_download_mode", True),
                           ("get_secure_boot_enabled", True), ("get_flash_encryption_enabled", True),
                           ("get_flash_cap", 2), ("flash_id", 0x160000)):
            esp = Mock(CHIP_NAME="ESP32-S3", secure_download_mode=False)
            esp.get_secure_boot_enabled.return_value = esp.get_flash_encryption_enabled.return_value = False
            esp.get_flash_cap.return_value = 1
            esp.read_mac.return_value = tuple(range(6))
            esp.flash_id.return_value = 0x170000
            if key in ("CHIP_NAME", "secure_download_mode"):
                setattr(esp, key, value)
            else:
                getattr(esp, key).return_value = value
            with patch.object(fw, "usb_port", return_value="port"), self.assertRaises(fw.Refused):
                fw.Board("port", esp).check()

    def test_missing_or_tampered(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            with self.assertRaises(fw.Refused):
                fw.catalog(root)
            path, size, _ = fw.FILES["boot"]
            (root/path).parent.mkdir()
            (root/path).write_bytes(bytes(size))
            with self.assertRaises(fw.Refused):
                fw.catalog(root)

    @unittest.skipUnless(all((OUTPUTS / name).is_file() for name, _, _ in fw.FILES.values()), "release binaries not staged")
    def test_real_binaries_without_hardware(self):
        images = fw.catalog(OUTPUTS)
        for source, action, expected in [("stock", "install", "app"), ("app", "restore", "stock"),
                                         ("app", "rollback", "r2"), ("r2", "update", "app"),
                                         ("m3", "update", "app"), ("m31", "update", "app"),
                                         ("m40", "update", "app")]:
            board = MemoryBoard(images, source)
            with tempfile.TemporaryDirectory() as tmp:
                check = fw.Session(board, OUTPUTS, lambda _: None, Path(tmp))
                check.inspect()
                check.confirm(check.token, action)
                self.assertEqual(fw.identify(board, images).name, expected)
                if action=="update":
                    self.assertEqual(board.writes, [fw.APP])
                    self.assertEqual(board.memory[0x9001:0x9004], b"nvs")
