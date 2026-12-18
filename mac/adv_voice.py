"""Voice lifecycle for the user service. The observer owns the only BLE client."""
import asyncio
import hmac
import time

from adv_control import Control, supported

from adv_audio import inspect_audio, voice_lease, VoiceBusy
from matching import match, get_status, READY, WINDOW, PENDING


class VoiceError(Exception):
    pass


class Voice:
    def __init__(self, notify, refresh, automatic=False, history=None):
        self.history = history
        self.control = self.last_event = None
        self.notify = notify
        self.refresh = refresh
        self.automatic = automatic
        self.resume_device = None
        self.reader = None
        self.task = self.inspection = None
        self.stop = asyncio.Event()
        self.stage = "idle"
        self.audio = "unknown"
        self.inspected_at = 0
        self.error = self.pair_tag = self.remaining = None
        self.stats = {}
        self.receipt = None

    def snapshot(self):
        return dict(stage=self.stage, audio=self.audio, error=self.error,
                    pairTag=self.pair_tag, remaining=self.remaining, stats=dict(self.stats),
                    enabled=self.resume_device is not None)

    def state(self, stage, error=None):
        self.stage = stage
        self.error = error
        if stage != "pairing":
            self.pair_tag = self.remaining = None
        self.notify()

    def check(self):
        if not self.inspection or self.inspection.done():
            self.inspection = asyncio.create_task(self._inspect())

    async def _inspect(self):
        self.audio = await asyncio.to_thread(inspect_audio)
        self.inspected_at = time.monotonic()
        if self.audio != "ready" and self.resume_device:
            self.resume_device = None
            self.stop.set()
        self.notify()
        return self.audio

    async def preflight(self):
        self.check()
        if await asyncio.shield(self.inspection) != "ready":
            raise VoiceError("audio")

    def attach(self, reader):
        self.reader = reader
        if self.automatic:
            self.automatic = False
            if reader.snapshot["binding"] == "local":
                self.resume_device = reader.device
            else:
                self.state("error", "binding")
        if self.resume_device == reader.device:
            self.request("start")
        elif supported(reader) and reader.snapshot["binding"] == "local" and not reader.snapshot["voiceReady"]:
            self.request("read")

    def lost(self):
        if self.task and not self.task.done():
            self.task.cancel()

    async def detach(self):
        self.lost()
        if self.task:
            await asyncio.gather(self.task, return_exceptions=True)
        await self.close_control()
        self.reader = self.task = self.receipt = None
        self.stats = {}
        self.state("reconnecting" if self.resume_device else "idle")

    async def close_control(self):
        if self.control:
            await self.control.close()
            self.control = None

    def management(self, payload):
        if self.control and self.control.running:
            self.control.request(payload)
        elif payload == "read" and self.reader and supported(self.reader):
            self.request("read")

    def relay(self, event):
        self.last_event = event
        if self.control:
            self.control.relay(event)

    async def close(self):
        await self.close_control()
        if self.inspection and not self.inspection.done():
            self.inspection.cancel()
            await asyncio.gather(self.inspection, return_exceptions=True)

    def request(self, action):
        reader = self.reader
        if action == "pause":
            self.automatic = False
            self.resume_device = None
            self.stop.set()
            if self.task and not self.task.done() and self.stage != "pairing":
                self.state("pausing")
            elif self.stage != "pairing":
                self.state("paused")
            return
        if action == "cancel":
            if self.stage == "pairing" and self.task:
                self.task.cancel()
                self.state("idle")
            return
        if not reader or reader.closed.is_set() or not reader.started:
            return
        if self.task and not self.task.done():
            if action == "start" and self.stage in ("idle","paused"):
                self.task.add_done_callback(lambda _: self.request("start") if self.reader is reader else None)
            return
        if action not in ("start", "bind", "read"):
            return
        if reader.snapshot["voiceReady"]:
            self.state("error", "busy")
            return
        if action in ("start", "read") and reader.snapshot["binding"] != "local":
            self.state("error", "binding")
            return
        if action == "start" and reader.snapshot["mtu"] < 99:
            self.state("error", "mtu")
            return
        self.stats = {}
        self.stop = asyncio.Event()
        if action == "read":
            self.task = asyncio.create_task(self.manage_only(reader))
            return
        self.state("pairing" if action == "bind" else "starting")
        self.task = asyncio.create_task(self._run(reader, action == "bind"))

    def _progress(self, tag, remaining):
        if self.remaining != remaining:
            self.pair_tag, self.remaining = tag, remaining
            self.notify()

    async def control_session(self, reader, session):
        if supported(reader):
            await reader._read_status()
            if not hmac.compare_digest(reader.receipt or b"", session.receipt):
                raise VoiceError("session")
            self.control = Control(reader, session)
            session.wired = self.control.usb
            if self.last_event:
                self.control.relay(self.last_event)

    async def manage_only(self, reader):
        try:
            with voice_lease():
                session = await self._authenticate(reader, False)
                await self.control_session(reader, session)
        except Exception:
            if not reader.closed.is_set():
                reader.snapshot["desk"] = {"sync": "unavailable"}
                reader._publish()

    async def _authenticate(self, reader, enroll):
        await self.close_control()
        # CoreBluetooth supports only one outstanding read per characteristic.
        async with reader.guard:
            status = await asyncio.wait_for(get_status(reader.client, reader.device), 4)
            if status.flags & READY:
                raise VoiceError("busy")
            if enroll and (not status.flags & WINDOW or status.flags & PENDING):
                raise VoiceError("window")
            try:
                return await asyncio.wait_for(
                    match(reader.client, enroll, expected=reader.device, report=self._progress),
                    65 if enroll else 8)
            except Exception as e:
                raise VoiceError("pairFailed" if enroll else "authentication") from e

    async def _run(self, reader, enroll):
        try:
            with voice_lease():
                if enroll:
                    await self._authenticate(reader, True)
                    await reader._read_status()
                    self.state("paired")
                    return
                await self.preflight()
                if self.stop.is_set():
                    self.state("paused")
                    return
                # No audio import, device enumeration or stream when only observing.
                try:
                    import sounddevice as sd
                    from dot_bridge import output_device, play_session
                    index, rate = await asyncio.to_thread(output_device, sd)
                except Exception as e:
                    raise VoiceError("output") from e
                session = await self._authenticate(reader, False)
                self.receipt = session.receipt
                await self.control_session(reader, session)
                if not self.stop.is_set():
                    def begin(sid):
                        return self.history.begin(sid, reader, session.receipt) if self.history else None

                    await play_session(reader.client, session, sd, index, rate, self.stop,
                                       self._change, reader._read_status, self._health, begin)
                if self.stop.is_set():
                    if reader.client.is_connected:
                        await reader._read_status()
                    if self.audio == "ready":
                        self.state("paused")
                    else:
                        self.state("error", "audio")
                elif not reader.closed.is_set():
                    self.state("error", "disconnected")
        except VoiceBusy:
            self.state("error", "busy")
        except VoiceError as e:
            self.state("error", str(e))
        except Exception:
            self.state("error", "stream")
        finally:
            self.receipt = None
            if not reader.closed.is_set() and reader.client.is_connected:
                self.resume_device = None
                self.refresh()
                self.notify()

    def _change(self, stage, stats):
        if self.reader.closed.is_set():
            return
        if not self.stop.is_set():
            self.resume_device = self.reader.device
        before = self.stats
        self.stats = stats
        self.state("pausing" if self.stop.is_set() else stage)
        if stage == "ready" and before:
            self.refresh()

    def _health(self):
        # A new proof, expired session or missing subscriptions invalidate the stream.
        if (self.reader.closed.is_set() or not self.reader.snapshot["voiceReady"]
                or not hmac.compare_digest(self.reader.receipt, self.receipt)):
            raise VoiceError("session")
        if time.monotonic() - self.reader.last_check > 15:
            raise VoiceError("session")
        if self.stage == "ready" and time.monotonic() - self.inspected_at > 30:
            self.check()
