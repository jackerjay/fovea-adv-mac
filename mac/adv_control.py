"""Fovea ADV M4. Session-local telemetry, atomic configuration and Agent updates."""
import asyncio
import base64
import hmac
import secrets
import struct
import time

from adv_usb import Wired, sign
import adv_upgrade
from adv_screen import Screen


def characteristic(number):
    return f"52d600{number:02x}-3236-4d58-b924-a532bcdd3720"


STATE, VOICE, ROUTES, CONFIG, RESULT, COMMAND = map(characteristic, range(9, 15))
REV = struct.Struct("<I")
RESULT_FRAME = struct.Struct("<IBI")
NAMES = ("unknown", "offline", "BLE", "USB")


def revision(blob):
    return REV.unpack_from(blob, 4)[0]


def valid(blob):
    return (len(blob) == 464 and blob[0] == 1 and blob[1] <= 1 and blob[2] <= 12
            and blob[3] <= 2 and revision(blob) and blob[11] == blob[15] == 0xd2)


def supported(reader):
    try:
        return reader.client.services.get_characteristic(STATE) is not None
    except (AttributeError, KeyError):
        return False


class Control:
    def __init__(self, reader, session):
        self.reader, self.session, self.client = reader, session, reader.client
        self.usb = Wired(session, self.summary, self.unplug)
        self.screen = Screen()
        self.clock_synced = 0
        self.next_poll = 0
        self.preview_due = False
        self.subscribed = []
        self.data = {"sync": "reading"}
        self.seq = {}
        self.serial = 0
        self.saved = None
        self.running = True
        self.pending = None
        self.upgrade = None
        self.agent = None
        self.wake = asyncio.Event()
        self.task = asyncio.create_task(self.run())

    def publish(self):
        if self.running and not self.reader.closed.is_set():
            self.reader.snapshot["desk"] = dict(self.data, wired=self.usb.online, usbHealth=self.usb.health.copy())
            self.reader._publish()

    def unplug(self):
        self.screen.reset()
        self.preview_due = True
        self.data.pop("routes", None)
        self.wake.set()
        self.publish()

    def observe(self, char, raw):
        if not self.running or len(raw) != 16 or raw[:2] != b"\x01\x10":
            return False
        seq = int.from_bytes(raw[2:4], "little")
        if char in self.seq and (seq-self.seq[char]) % 65536 >= 32768:
            return False
        if char == STATE:
            if raw[5] > 3 or raw[6] > 3 or raw[7] > 3 or raw[8] > 1 or raw[9] > 2 or raw[10] > 12:
                return False
            rev = REV.unpack_from(raw, 12)[0]
            self.data.update(screen=bool(raw[11] & 1), english=bool(raw[11] & 2), direct=bool(raw[11] & 4),
                             slot={8: "app0", 16: "app1"}.get(raw[11] & 24),
                             layer=raw[6], recording=raw[7], keyboard=NAMES[raw[5]],
                             mode=raw[8], trigger=raw[9], pet=raw[10], revision=rev)
            if self.saved is None or revision(self.saved) != rev or (not raw[7] and self.agent):
                self.wake.set()
        else:
            if any(b > 3 for b in raw[10:14]):
                return False
            self.data.update(routes=[NAMES[b] for b in raw[10:14]], reason=raw[14],
                             routeRevision=revision(raw), bleMask=raw[8], usbMask=raw[9])
        self.seq[char] = seq
        return True

    def summary(self, raw):
        old = self.data.copy()
        self.observe(STATE, raw[:16])
        self.observe(ROUTES, raw[16:32])
        s = self.reader.snapshot
        voltage = raw[32]
        if self.data.get("routes", [])[-1:] == ["USB"] and (s.get("batterySource") != "usb"
                or s.get("battery") != voltage or time.time()-(s.get("batteryAt") or 0) > 12):
            if voltage <= 100:
                self.reader._battery(raw[32:], "usb")
                self.publish()
        if old != self.data or not s.get("desk", {}).get("wired"):
            self.publish()

    def preview(self, publish):
        self.screen.interest(publish)
        self.preview_due = True
        self.wake.set()

    def notify(self, char, raw):
        if char == STATE and raw[:2] == b"\xf5\1":
            self.screen.receive(raw, False)
            return
        if self.observe(char, raw):
            self.publish()

    def wire(self):
        return self.usb.online and (not self.saved or self.saved[3] != 1)

    async def read(self, char, wire=False):
        if wire and char in (CONFIG, RESULT):
            return await self.usb.read(3 if char == CONFIG else 5)
        async with self.reader.guard:
            return bytes(await asyncio.wait_for(self.client.read_gatt_char(char), 2))

    async def send(self, body, wire):
        if wire:
            self.usb.send(4, body)
            return
        self.serial += 1
        raw = b"F4" + REV.pack(self.serial) + body
        async with self.reader.guard:
            await asyncio.wait_for(self.client.write_gatt_char(
                COMMAND, raw + sign(self.session._session, raw), response=True), 2)

    def request(self, payload):
        if self.upgrade is not None or self.pending or self.data["sync"] == "saving":
            return
        if payload.startswith("upgrade-"):
            if len(payload) != 72:
                return
            self.upgrade = payload[8:]
            self.wake.set()
            return
        if payload == "read":
            self.saved = None
            self.data.update(sync="reading")
        else:
            try:
                raw = base64.b64decode(payload, validate=True)
            except ValueError:
                return
            if not valid(raw) or not self.saved or revision(raw) != revision(self.saved):
                self.data.update(sync="conflict")
            elif self.data.get("recording"):
                self.data.update(sync="busy")
            else:
                self.pending = raw
                self.data.update(sync="saving")
        self.publish()
        self.wake.set()

    def relay(self, event):
        self.agent = event
        self.wake.set()

    async def commit(self, raw):
        wire = self.wire()
        size = 150 if wire else min(150, self.client.mtu_size-32)
        if size < 12:
            return "mtu"
        tx = REV.pack(secrets.randbelow(0xffffffff)+1)
        for i in range(0, len(raw), size):
            if self.data.get("recording"):
                return "busy"
            await self.send(b"\1"+tx+struct.pack("<H", i)+raw[i:i+size], wire)
        await self.send(b"\2"+tx, wire)
        for _ in range(20):
            await asyncio.sleep(.06)
            result = await self.read(RESULT, wire)
            if result[:4] == tx and len(result) == 9:
                _, code, rev = RESULT_FRAME.unpack(result)
                if code != 1:
                    return {2:"invalid", 3:"conflict", 4:"busy", 5:"storage"}.get(code, "unknown")
                expected = raw[:4] + REV.pack(revision(raw)+1) + raw[8:]
                if rev != revision(expected) or await self.read(CONFIG, wire) != expected:
                    return "mismatch"
                return "saved"
        return "unknown"

    async def sync(self):
        # A display heartbeat must not trigger extra GATT reads or snapshots.
        if self.preview_due and self.saved and self.data.get("routes") and not self.pending \
                and self.agent is None and revision(self.saved) == self.data.get("revision") \
                and time.monotonic() < self.next_poll:
            return
        if not self.wire() or not self.saved or not self.data.get("routes"):
            for char in (STATE, ROUTES):
                self.observe(char, await self.read(char))
        self.next_poll = time.monotonic() + (5 if len(self.subscribed)==2 else 1.5)
        if self.pending:
            raw, self.pending = self.pending, None
            self.data["sync"] = await self.commit(raw)
            self.saved = None
            self.observe(STATE, await self.read(STATE))
        if not self.saved or revision(self.saved) != self.data.get("revision"):
            blob = await self.read(CONFIG, self.wire())
            if not valid(blob) or revision(blob) != self.data.get("revision"):
                raise ValueError()
            self.saved = blob
            self.data.update(config=base64.b64encode(blob).decode())
            if self.data["sync"] in ("reading", "unavailable"):
                self.data["sync"] = "ready"
        if self.agent is not None and not self.data.get("recording"):
            event, self.agent = self.agent, None
            message = event.get("text") or event.get("tool", "")
            short = message.encode()[:83].decode(errors="ignore").encode()
            await self.send(b"\3"+REV.pack(int(time.time()))+bytes([event["source"], event["state"]])+short,
                            self.wire())
        self.publish()

    async def screen_commands(self):
        if not self.data.get("screen") or self.data.get("recording"):
            return
        wire = self.wire()
        if self.preview_due or self.screen.wire is not None and self.screen.wire != wire:
            self.preview_due = False
            cmd = self.screen.command(wire)
            self.usb.screen = self.screen.receive if wire and self.screen.token else None
            if cmd and (wire or STATE in self.subscribed):
                await self.send(cmd, wire)
        if time.monotonic() >= self.clock_synced:
            t = time.localtime()
            await self.send(b"\5"+REV.pack(t.tm_hour*3600+t.tm_min*60+t.tm_sec), wire)
            self.clock_synced = time.monotonic()+60

    async def transfer(self):
        target = {}

        def status(stage, percent=None, **fields):
            self.data["upgrade"] = dict(target, stage=stage, percent=percent, **fields)
            self.publish()

        try:
            state = self.reader.snapshot
            if (not self.usb.online or not self.data.get("direct") or self.data.get("recording")
                    or not state.get("verified") or self.pending or self.data.get("sync") not in ("ready", "saved")):
                raise adv_upgrade.Rejected("busy")
            raw, target = adv_upgrade.take(self.upgrade, state.get("firmwareBuild"))
            await adv_upgrade.install(self.usb, raw, status)
            # The board normally reboots within one second. Do not leave the
            # foreground locked forever if the session never disconnects.
            if not self.reader.closed.is_set():
                try:
                    await asyncio.wait_for(self.reader.closed.wait(), 10)
                except TimeoutError:
                    status("error", reason="unconfirmed")
        except adv_upgrade.Rejected as err:
            status("error", reason=str(err))
        except (ValueError, OSError, RuntimeError) as err:
            if self.data.get("upgrade", {}).get("stage") == "restart":
                status("error", reason="unconfirmed")
            else:
                status("error", reason="package" if isinstance(err, ValueError) else "usb")
        finally:
            self.upgrade = None

    async def run(self):
        usb = asyncio.create_task(self.usb.run())
        try:
            for char in (STATE, ROUTES):
                try:
                    await asyncio.wait_for(self.client.start_notify(char, lambda _, raw, c=char: self.notify(c, raw)), 3)
                    self.subscribed.append(char)
                except Exception:
                    pass  # Some hosts expose reads only. Poll the same complete snapshots.
            while self.running and not self.reader.closed.is_set():
                self.wake.clear()
                if not hmac.compare_digest(self.reader.receipt or b"", self.session.receipt):
                    self.data = {"sync": "unavailable"}
                    self.publish()
                    return
                if self.upgrade:
                    await self.transfer()
                    continue
                try:
                    await self.sync()
                except Exception:
                    self.next_poll = time.monotonic()+1.5
                    status = self.data["sync"]
                    self.pending = self.saved = None
                    if status not in ("mismatch", "unknown", "conflict"):
                        self.data.update(sync="unknown" if status=="saving" else "unavailable")
                    self.data.pop("config", None)
                    self.wake.clear()
                    self.publish()
                try:
                    await self.screen_commands()
                except Exception:
                    # Display loss must not invalidate a saved keymap or drop audio.
                    self.screen.reset()
                try:
                    await asyncio.wait_for(self.wake.wait(), max(.25, self.next_poll-time.monotonic()))
                except TimeoutError:
                    pass
        finally:
            self.running = False
            self.screen.interest(None)
            usb.cancel()
            await asyncio.gather(usb, return_exceptions=True)
            for char in self.subscribed:
                if self.client.is_connected:
                    try:
                        await asyncio.wait_for(self.client.stop_notify(char), 1)
                    except Exception:
                        pass

    async def close(self):
        self.running = False
        self.reader.snapshot.pop("desk", None)
        self.task.cancel()
        await asyncio.gather(self.task, return_exceptions=True)
