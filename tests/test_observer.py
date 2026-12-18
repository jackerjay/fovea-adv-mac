"""Transport fixtures exercise the live read path without BLE or audio hardware."""
import unittest
from types import SimpleNamespace
from unittest.mock import patch

import adv_status as adv
import matching as m


class Peripheral:
    mtu_size = 247
    is_connected = True
    initial = b"\x00"
    identity = bytes(range(16))
    session = m.BOUND
    caps = b"DOT2/16000/IMA"
    subscription = True
    late = None

    def __init__(self):
        self.ops = []

    async def read_gatt_char(self, key):
        self.ops.append(key)
        if key == adv.CAPS:
            return self.caps
        if key == adv.INFO:
            return self.info
        if key == m.STATUS:
            return b"DOT2" + bytes([self.session]) + self.identity + bytes(16) + b"\x01\x02\x03" + bytes(32)
        if key == adv.BATTERY:
            if self.late:
                self.notify(None, self.late)
            if self.initial is None:
                raise RuntimeError("no battery service")
            return self.initial
        raise AssertionError(key)

    async def start_notify(self, key, listener):
        self.ops.append(("notify", key))
        if not self.subscription:
            raise RuntimeError("unsupported")
        self.notify = listener

    # No write method. This test client cannot acknowledge, match or start voice.


class ReadOnlyTests(unittest.IsolatedAsyncioTestCase):
    def setUp(self):
        self.changes = []
        self.p = Peripheral()
        self.reader = adv.Reader(self.changes.append)
        self.enterContext(patch.object(adv, "hid_connected", return_value=True))
        self.enterContext(patch.object(adv, "local_tag", return_value=b"\x01\x02\x03"))

    async def test_zero_and_current_mac(self):
        await self.reader.open(self.p)
        s = self.changes[-1]
        self.assertEqual(s["battery"], 0)
        self.assertEqual(s["binding"], "local")
        self.assertFalse(s["verified"])
        self.assertFalse(s["voiceReady"])
        self.assertTrue(s["keyboard"])
        self.assertEqual(self.p.ops, [adv.CAPS, m.STATUS, ("notify", adv.BATTERY), adv.BATTERY])
        self.assertNotIn("nonce", s)
        self.assertNotIn("receipt", s)
        self.assertNotIn("device", s)

    async def test_info_only_after_verification_once_then_cleared(self):
        self.p.info = bytes([1, 16, 1, 0, 0, 3, 0, 0]) + (2026121601).to_bytes(4, "little") + bytes(4)
        self.p.services = SimpleNamespace(get_characteristic=lambda key: key)
        await self.reader.open(self.p)
        self.assertIsNone(self.changes[-1]["firmware"])
        self.p.session |= m.VERIFIED
        await self.reader.update()
        await self.reader.update()
        self.assertEqual(self.p.ops.count(adv.INFO), 1)
        self.assertEqual(self.changes[-1]["firmware"], "0.3.0")
        self.assertEqual(self.changes[-1]["firmwareBuild"], 2026121601)
        self.reader.close()
        self.assertIsNone(self.changes[-1]["firmware"])
        for raw in (b"", bytes(16), self.p.info[:-1], b"\x01\x10\x02" + self.p.info[3:]):
            self.assertEqual(adv.parse_info(raw), (None, None))

    async def test_reboot_retries_missing_info_without_unbounded_gatt_reads(self):
        self.p.services = SimpleNamespace(get_characteristic=lambda key: key)
        self.p.session |= m.VERIFIED
        info = bytes([1, 16, 1, 4, 0, 4, 3, 0]) + (2026121606).to_bytes(4, "little") + bytes(4)
        self.p.info = b""
        await self.reader.open(self.p)
        self.assertIsNone(self.changes[-1]["firmware"])
        self.p.info = info
        await self.reader.update()
        self.assertEqual(self.changes[-1]["firmware"], "0.4.3")
        self.assertEqual(self.p.ops.count(adv.INFO), 2)
        self.p.session &= ~m.VERIFIED
        await self.reader.update()
        self.assertIsNone(self.changes[-1]["firmwareBuild"])
        self.p.session |= m.VERIFIED
        self.p.info = info[:8] + bytes(8)
        for _ in range(5):
            await self.reader.update()
        self.assertIsNone(self.changes[-1]["firmware"])
        self.assertEqual(self.p.ops.count(adv.INFO), 5)
        self.p.info = info
        await self.reader.update(refresh=True)
        self.assertEqual(self.changes[-1]["firmwareBuild"], 2026121606)
        self.assertEqual(self.p.ops.count(adv.INFO), 6)

    async def test_notify_wins_and_disconnect_invalidates(self):
        self.p.late = b"\x41"
        await self.reader.open(self.p)
        self.assertEqual(self.changes[-1]["battery"], 65)
        self.assertEqual(self.changes[-1]["batterySource"], "notify")
        self.reader.close()
        self.p.notify(None, b"\x51")
        self.assertEqual(self.changes[-1]["phase"], "offline")
        self.assertIsNone(self.changes[-1]["battery"])
        self.assertIsNone(self.changes[-1]["voiceReady"])

    async def test_invalid_empty_stale_and_recovery(self):
        await self.reader.open(self.p)
        for value in [b"", b"\x65", b"\xff", b"\x10\x01"]:
            self.p.notify(None, value)
            self.assertIsNone(self.changes[-1]["battery"])
        self.p.notify(None, b"\x64")
        self.assertFalse(self.changes[-1]["stale"])
        self.reader.sample_at -= 46
        await self.reader.update()
        self.assertTrue(self.changes[-1]["stale"])
        self.p.notify(None, b"\x12")
        self.assertFalse(self.changes[-1]["stale"])

    async def test_battery_absence_does_not_hide_status(self):
        self.p.initial = None
        self.p.subscription = False
        await self.reader.open(self.p)
        self.assertIsNone(self.changes[-1]["battery"])
        self.assertEqual(self.changes[-1]["phase"], "online")
        self.p.initial = b"\x2a"
        await self.reader.update(refresh=True)
        self.assertEqual(self.changes[-1]["battery"], 42)

    async def test_phase_changes_and_other_mac(self):
        self.p.session |= m.VERIFIED | m.READY
        await self.reader.open(self.p)
        self.assertTrue(self.changes[-1]["voiceReady"])
        with patch.object(adv, "local_tag", return_value=b"abc"):
            await self.reader.update()
            self.assertEqual(self.changes[-1]["binding"], "other")
            self.assertFalse(self.changes[-1]["voiceReady"])
        self.p.session |= m.WINDOW | m.PENDING
        await self.reader.update()
        self.assertEqual(self.changes[-1]["binding"], "pending")
        self.assertIsNone(self.changes[-1]["tag"])

    async def test_unexpected_identity_or_caps(self):
        self.p.caps = b"UNKNOWN"
        with self.assertRaises(adv.Incompatible):
            await self.reader.open(self.p)
        self.assertEqual(self.p.ops, [adv.CAPS])
        self.p.caps = b"DOT2/16000/IMA"
        with self.assertRaises(adv.IdentityChanged):
            await self.reader.open(self.p, expected=bytes(16))
        self.assertFalse(self.changes)
        await self.reader.open(self.p)
        self.p.identity = bytes(16)
        with self.assertRaises(adv.IdentityChanged):
            await self.reader.update()


class CredentialTests(unittest.TestCase):
    def test_private_key_is_never_created(self):
        with patch.object(adv, "read_key", side_effect=RuntimeError("missing")) as get:
            self.assertIsNone(adv.local_tag(Peripheral.identity))
            get.assert_called_once_with(Peripheral.identity, False)


class SelectionTests(unittest.TestCase):
    def test_no_silent_switch(self):
        a = SimpleNamespace(name="DOT-000001", address="a")
        b = SimpleNamespace(name="DOT-000002", address="b")
        self.assertIs(adv.choose([a], None), a)
        self.assertIsNone(adv.choose([a, b], None))
        self.assertIsNone(adv.choose([b], "a"))
        self.assertIs(adv.choose([b, a], "a"), a)
        self.assertIsNone(adv.choose([], None))


class ReconnectionTests(unittest.IsolatedAsyncioTestCase):
    def setUp(self):
        self.a = SimpleNamespace(name="DOT-000102", address="a")
        self.changes = []
        self.clients = []
        self.enterContext(patch.object(adv, "hid_connected", return_value=True))
        self.enterContext(patch.object(adv, "local_tag", return_value=None))

    def client(self, device, *, services, disconnected_callback, timeout):
        class Connection(Peripheral):
            async def connect(self):
                self.is_connected = True

            async def disconnect(self):
                self.is_connected = False
                disconnected_callback(self)

        client = Connection()
        if len(self.clients) == 2:
            # Same OS reference and short name, different full DOT2 device ID.
            client.identity = client.identity[:-1] + b"\xff"
        self.clients.append(client)
        return client

    async def test_reconnect_pins_full_identity_and_ignores_old_callbacks(self):
        monitor = adv.Observer(self.changes.append, self.client)
        async def disconnect(seconds):
            await self.clients[-1].disconnect()
            return False
        monitor._wait = disconnect
        self.assertTrue(await monitor._follow(self.a))
        self.assertTrue(await monitor._follow(self.a))
        self.assertFalse(await monitor._follow(self.a))
        sequence = [(s["generation"], s["phase"]) for s in self.changes]
        self.assertEqual(sequence, [(1,"connecting"), (1,"online"), (1,"offline"),
                                    (2,"connecting"), (2,"online"), (2,"offline"),
                                    (3,"connecting"), (3,"changed")])
        for client in self.clients[:2]:
            client.notify(None, b"\x51")
        self.assertEqual(len(self.changes), len(sequence))
        self.assertIsNone(self.changes[-1]["battery"])
        self.assertIsNone(self.changes[-1]["keyboard"])
        self.assertNotIn(adv.BATTERY, self.clients[-1].ops)

    async def test_selection_requires_an_offered_id(self):
        monitor = adv.Observer(self.changes.append)
        monitor.choices = {self.a.name: self.a.address}
        monitor.request("select:DOT-FFFF00")
        self.assertIsNone(monitor.address)
        monitor.request("select:" + self.a.name)
        self.assertEqual(monitor.address, self.a.address)
        self.assertFalse(monitor.choices)

    async def test_failed_client_start_can_be_retried(self):
        def fail(*args, **kwargs):
            raise OSError()
        monitor = adv.Observer(self.changes.append, fail)
        self.assertFalse(await monitor._follow(self.a))
        self.assertIsNone(monitor.reader)
        self.assertEqual(self.changes[-1]["phase"], "unavailable")


class AdapterTests(unittest.IsolatedAsyncioTestCase):
    async def test_prompt_wait_does_not_restart_adapter(self):
        import asyncio
        from bleak import BleakAdapter
        pending, allow = asyncio.Event(), asyncio.Event()
        monitor = adv.Observer(lambda s: pending.set() if s["phase"] == "authorizing" else None)

        async def get():
            await allow.wait()
            return SimpleNamespace(get_connected_devices=devices)

        async def devices(uuids):
            self.assertEqual(uuids, [adv.SERVICE])
            return []

        with patch.object(BleakAdapter, "get", side_effect=get) as create:
            task = asyncio.create_task(monitor._discover())
            await asyncio.wait_for(pending.wait(), 4)
            self.assertFalse(task.done())
            allow.set()
            self.assertEqual(await task, [])
            self.assertEqual(await monitor._discover(), [])
            create.assert_awaited_once()

    async def test_denied_and_powered_off_are_distinct(self):
        import asyncio
        from bleak.exc import BleakBluetoothNotAvailableError, BleakBluetoothNotAvailableReason as Reason
        for reason, expected in [(Reason.DENIED_BY_USER, "denied"), (Reason.POWERED_OFF, "poweredOff")]:
            with self.subTest(reason=reason):
                changes = []
                monitor = adv.Observer(changes.append)
                failure = BleakBluetoothNotAvailableError("simulation", reason)
                with patch.object(monitor, "_discover", side_effect=failure), \
                        patch.object(monitor, "_wait", side_effect=asyncio.CancelledError):
                    with self.assertRaises(asyncio.CancelledError):
                        await monitor.run()
                self.assertEqual(changes[-1]["phase"], expected)
                self.assertIsNone(changes[-1]["battery"])
                self.assertFalse(changes[-1]["choices"])


class KeyboardTests(unittest.TestCase):
    def test_keyboard_requires_matching_ble_product(self):
        import json
        name = "DOT-010203"
        kbd = dict(Product=name, Transport="Bluetooth Low Energy", PrimaryUsage=6, PrimaryUsagePage=1)
        for change, connected in [({}, True), ({"Product":"DOT-000000"}, False),
                                  ({"PrimaryUsage":2}, False), ({"Transport":"USB"}, False)]:
            with self.subTest(change=change), patch.object(
                    adv.subprocess, "check_output", return_value=json.dumps(kbd | change).encode()):
                self.assertEqual(adv.hid_connected(name), connected)
        with patch.object(adv.subprocess, "check_output", side_effect=OSError):
            self.assertIsNone(adv.hid_connected(name))
