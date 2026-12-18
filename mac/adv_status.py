"""DOT2 status and connection ownership. Voice commands use this same client."""
import asyncio
import hmac
import json
import re
import struct
import subprocess
import time

from matching import BOUND, PENDING, READY, VERIFIED, WINDOW, fingerprint, get_status, read_key

SERVICE = "52d60001-3236-4d58-b924-a532bcdd3720"
CAPS = "52d60005-3236-4d58-b924-a532bcdd3720"
INFO = "52d60008-3236-4d58-b924-a532bcdd3720"
BATTERY_SERVICE = "0000180f-0000-1000-8000-00805f9b34fb"
BATTERY = "00002a19-0000-1000-8000-00805f9b34fb"
NAME = re.compile(r"DOT-[0-9A-F]{6}")
STALE_SECONDS = 45


class Incompatible(Exception):
    pass


class IdentityChanged(Exception):
    pass


def choose(devices, address):
    if address is None:
        return devices[0] if len(devices) == 1 else None
    return next((d for d in devices if d.address == address), None)


def local_tag(device):
    try:
        return fingerprint(read_key(device, False), device)
    except (RuntimeError, OSError):
        return None


def binding(status):
    if status.flags & PENDING:
        return "pending"
    if status.flags & WINDOW:
        return "window"
    if not status.flags & BOUND:
        return "unbound"
    tag = local_tag(status.device)
    if tag is None:
        return "noKey"
    return "local" if hmac.compare_digest(tag, status.host) else "other"


def hid_connected(name):
    # macOS HID enumeration is independent of both BLE STATUS and the keyboard's
    # actual output route. No event taps, keystrokes, or generic USB-name guesses.
    try:
        raw = subprocess.check_output(
            ["/usr/bin/hidutil", "list", "--matching",
             '{"PrimaryUsagePage":1,"PrimaryUsage":6}', "--ndjson"],
            timeout=2, stderr=subprocess.DEVNULL)
        for line in raw.splitlines():
            if not line.strip():
                continue
            row = json.loads(line)
            if (row.get("Product") == name and row.get("Transport") == "Bluetooth Low Energy"
                    and row.get("PrimaryUsagePage") == 1 and row.get("PrimaryUsage") == 6):
                return True
        return False
    except (OSError, ValueError, subprocess.SubprocessError, AttributeError):
        return None


def empty(phase):
    return dict(phase=phase, name=None, keyboard=None, binding=None, tag=None, mtu=None,
                firmware=None, firmwareBuild=None,
                verified=None, voiceReady=None, battery=None, batterySource=None,
                batteryAt=None, stale=False, subscribed=False, statusAt=None, protocol=None)


def parse_info(raw):
    if len(raw) != 16 or raw[:3] != b"\x01\x10\x01":
        return None, None
    build, = struct.unpack_from("<I", raw, 8)
    return ".".join(map(str, raw[4:7])), build


class Reader:
    """One generation per connection. Never give the UI raw STATUS, keys or UUIDs."""
    def __init__(self, emit):
        self.emit = emit
        self.closed = asyncio.Event()
        self.started = False
        self.snapshot = empty("connecting")
        self.device = None
        self.samples = 0
        self.sample_at = None
        self.last_read = None
        self.client = None
        self.guard = asyncio.Lock()
        self.receipt = None
        self.last_check = 0
        self.info_attempts = 0

    def close(self, phase="offline"):
        if self.closed.is_set():
            return
        self.closed.set()
        self.snapshot = empty(phase)
        self.emit(dict(self.snapshot))

    def _publish(self):
        if self.started and not self.closed.is_set():
            self.snapshot["stale"] = (self.sample_at is not None
                                      and time.monotonic() - self.sample_at > STALE_SECONDS)
            self.emit(dict(self.snapshot))

    def _battery(self, raw, source):
        if self.closed.is_set():
            return
        self.samples += 1
        valid = raw is not None and len(raw) == 1 and raw[0] <= 100
        self.sample_at = time.monotonic() if valid else None
        self.snapshot.update(battery=raw[0] if valid else None,
                             batteryAt=time.time() if valid else None,
                             batterySource=source if valid else None)

    def _notify(self, _sender, raw):
        self._battery(raw, "notify")
        self._publish()

    async def _read_battery(self):
        before = self.samples
        self.last_read = time.monotonic()
        try:
            raw = await asyncio.wait_for(self.client.read_gatt_char(BATTERY), 3)
        except Exception:
            raw = None  # Optional on older devices or while the BLE cache is cold.
        if self.samples == before:
            self._battery(raw, "read")

    async def _read_status(self, refresh=False):
        async with self.guard:
            status = await asyncio.wait_for(get_status(self.client), 4)
        if self.device is not None and self.device != status.device:
            raise IdentityChanged()
        self.device = status.device
        self.receipt = status.receipt
        self.last_check = time.monotonic()
        kind = binding(status)
        # This is a device-reported session. A matching short ID alone does not
        # authenticate this observer, and the observer never signs a heartbeat.
        verified = kind == "local" and bool(status.flags & VERIFIED)
        if not verified:
            self.info_attempts = 0
            self.snapshot.pop("desk", None)
            self.snapshot.update(firmware=None, firmwareBuild=None)
        elif self.snapshot["firmware"] is None and (refresh or self.info_attempts < 3):
            # INFO may still be unavailable on the first authenticated read
            # after reboot. Retry on later status checks, never in a tight loop.
            self.info_attempts += 1
            try:
                if self.client.services.get_characteristic(INFO) is not None:
                    async with self.guard:
                        raw = await asyncio.wait_for(self.client.read_gatt_char(INFO), 1.5)
                    version, build = parse_info(raw)
                    if version and build:
                        self.snapshot.update(firmware=version, firmwareBuild=build)
            except Exception:
                pass  # Optional characteristic. Never block R2 or interrupt a voice session.
        self.snapshot.update(
            name=status.name, protocol="DOT2", binding=kind,
            tag="M-" + status.host.hex().upper() if kind == "local" else None,
            verified=verified, voiceReady=verified and bool(status.flags & READY),
            mtu=self.client.mtu_size, statusAt=time.time())
        return status

    async def open(self, client, expected=None):
        self.client = client
        self.device = expected
        if bytes(await asyncio.wait_for(client.read_gatt_char(CAPS), 4)) != b"DOT2/16000/IMA":
            raise Incompatible()
        await self._read_status()
        try:
            await asyncio.wait_for(client.start_notify(BATTERY, self._notify), 3)
            self.snapshot["subscribed"] = True
        except Exception:
            self.snapshot["subscribed"] = False
        await self._read_battery()
        self.snapshot["keyboard"] = await asyncio.to_thread(hid_connected, self.snapshot["name"])
        if not client.is_connected or self.closed.is_set():
            self.close()
            return
        self.snapshot["phase"] = "online"
        self.started = True
        self._publish()

    async def update(self, refresh=False):
        if self.closed.is_set():
            return
        if not self.client.is_connected:
            self.close()
            return
        await self._read_status(refresh)
        now = time.monotonic()
        if (refresh or (now - self.last_read >= 15 and
                        (not self.snapshot["subscribed"] or self.sample_at is None))):
            await self._read_battery()
        self.snapshot["keyboard"] = await asyncio.to_thread(hid_connected, self.snapshot["name"])
        self._publish()


class Observer:
    """Follow the same OS peripheral across reconnects. Never scan for unpaired devices."""
    def __init__(self, emit, client_factory=None):
        self.emit = emit
        self.client_factory = client_factory
        self.address = self.identity = None
        self.choices = {}
        self.wake = asyncio.Event()
        self.generation = 0
        self.adapter = None
        self.reader = None
        self.voice = None
        self.latest = empty("searching")

    def send(self, snapshot):
        self.latest = snapshot
        if self.voice and self.reader and self.reader.closed.is_set():
            self.voice.lost()
        self.publish()

    def publish(self):
        data = dict(self.latest, generation=self.generation, choices=list(self.choices))
        if self.voice:
            data["voice"] = self.voice.snapshot()
            if self.reader and self.reader.closed.is_set():
                data["voice"].update(stage="reconnecting" if self.voice.resume_device else "idle",
                                     pairTag=None, remaining=None, stats={})
            elif self.reader and self.reader.started and data["phase"] == "online":
                # Status can be read during a bridge transition, between periodic updates.
                for key in ("verified", "voiceReady", "tag", "binding", "statusAt", "firmware", "firmwareBuild"):
                    data[key] = self.reader.snapshot.get(key)
                live = self.reader.snapshot.get("desk")
                if live:
                    data["desk"] = live
                    if live.get("keyboard") in ("USB", "BLE", "offline"):
                        data["keyboard"] = live["keyboard"] != "offline"
                else:
                    data.pop("desk", None)
        self.emit(data)

    def request(self, command):
        if command == "refresh":
            self.wake.set()
        elif command == "audio:check" and self.voice:
            self.voice.check()
        elif command.startswith("voice:") and self.voice:
            parts = command.split(":")
            if len(parts) == 3 and parts[2] == str(self.generation):
                self.voice.request(parts[1])
        elif command.startswith("select:") and command[7:] in self.choices and not self.reader:
            self.address = self.choices[command[7:]]
            self.identity = None
            self.choices = {}
            self.wake.set()

    async def _discover(self):
        from bleak import BleakAdapter
        if self.adapter is None:
            # The first launch may be waiting on the system Bluetooth dialog.
            # Keep one pending manager alive while the user makes their choice.
            request = asyncio.create_task(BleakAdapter.get())
            try:
                interval = 2
                while not request.done():
                    await asyncio.wait([request], timeout=interval)
                    if not request.done():
                        self.send(empty("authorizing"))
                        interval = 10
                self.adapter = request.result()
            finally:
                if not request.done():
                    request.cancel()
                    await asyncio.gather(request, return_exceptions=True)
        return await asyncio.wait_for(self.adapter.get_connected_devices([SERVICE]), 8)

    async def _wait(self, seconds):
        try:
            await asyncio.wait_for(self.wake.wait(), seconds)
        except TimeoutError:
            return False
        self.wake.clear()
        return True

    async def _follow(self, device):
        if self.client_factory is None:
            from bleak import BleakClient
            self.client_factory = BleakClient
        self.generation += 1
        self.address = device.address
        self.choices = {}
        self.send(empty("connecting"))
        reader = self.reader = Reader(self.send)
        client = None
        phase = "offline"
        try:
            client = self.client_factory(device, services=[SERVICE, BATTERY_SERVICE],
                                         disconnected_callback=lambda _: reader.close(), timeout=8)
            await asyncio.wait_for(client.connect(), 10)
            await reader.open(client, self.identity)
            if reader.started:
                self.identity = reader.device
                if self.voice:
                    self.voice.attach(reader)
            while not reader.closed.is_set():
                refresh = await self._wait(5)
                await reader.update(refresh)
        except Incompatible:
            phase = "incompatible"
        except IdentityChanged:
            phase = "changed"
        except Exception:
            phase = "unavailable"
        finally:
            reader.close(phase)
            if self.voice:
                await self.voice.detach()
            self.reader = None
            if client is not None and client.is_connected:
                try:
                    await asyncio.wait_for(client.disconnect(), 4)
                except Exception:
                    pass
        return reader.started

    async def run(self):
        from bleak.exc import BleakBluetoothNotAvailableError
        delay = 2
        self.send(empty("searching"))
        while True:
            try:
                devices = await self._discover()
                device = choose(devices, self.address)
                if device:
                    if await self._follow(device):
                        delay = 2
                else:
                    # Only explicit selection may change the target. Identical
                    # display names are ambiguous, so never pick one at random.
                    names = [d.name for d in devices]
                    self.choices = {d.name: d.address for d in devices
                                    if NAME.fullmatch(d.name or "") and names.count(d.name) == 1}
                    self.send(empty("select" if devices else "offline"))
            except BleakBluetoothNotAvailableError as error:
                self.adapter = None
                self.choices = {}
                reason = error.reason.name
                phase = "denied" if reason.startswith("DENIED_") else (
                    "poweredOff" if reason == "POWERED_OFF" else "unavailable")
                self.send(empty(phase))
            except Exception:
                self.adapter = None
                self.choices = {}
                self.send(empty("unavailable"))
            if await self._wait(delay):
                delay = 2
            else:
                delay = min(delay * 2, 15)
