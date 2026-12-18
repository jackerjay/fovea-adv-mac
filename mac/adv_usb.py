"""Authenticated CDC side channel. USB alone cannot select a BLE keyboard."""
import asyncio
import hmac
import struct
import time

HEADER = struct.Struct("<2sHBI")
HEARTBEAT_TIMEOUT = 1.35
DEVICE_LEASE = 1.45  # Firmware drops the session after 1450 ms without a host beat.


def sign(key, data):
    return hmac.digest(key, data, "sha256")[:16]


def packet(key, kind, seq, data=b"", magic=b"H4"):
    message = HEADER.pack(magic, len(data), kind, seq) + data
    return message + sign(key, message)


def connect():
    import serial
    from serial.tools.list_ports import comports
    # Never open a ROM loader, unrelated serial link or ambiguous set of boards.
    ports = [p.device for p in comports() if p.vid == 0x303a and p.product == "Fovea ADV"
             and p.device.startswith("/dev/cu.usbmodem")]
    if len(ports) == 1:
        return serial.Serial(ports[0], 115200, timeout=0, write_timeout=.04, exclusive=True)


class Wired:
    def __init__(self, session, summary, lost):
        self.session, self.summary, self.lost = session, summary, lost
        self.frame = self.drop = self.screen = None
        self.port = self.waiter = None
        self.buf = bytearray()
        self.health = dict(drops=0, lateReads=0)
        self.reset()

    def reset(self):
        self.key = None
        self.online = False
        self.peer_challenge = False
        self.last_poll = self.gap_ms = 0
        self.received = self.sent = self.ack = self.beat = 0
        self.buf.clear()
        if self.waiter and not self.waiter[1].done():
            self.waiter[1].set_exception(ConnectionError())

    def disconnect(self, reason=None):
        active = self.online
        if active and reason:
            # No device identity, exception text, packet contents or audio.
            self.health.update(drops=self.health["drops"]+1, reason=reason,
                               ackAgeMs=int(1000*(time.monotonic()-self.ack)), pollGapMs=self.gap_ms)
        self.reset()
        if self.port:
            try:
                self.port.close()
            except OSError:
                pass
        self.port = None
        if active:
            if self.drop:
                self.drop()
            self.lost()

    def send(self, kind, data=b""):
        if not self.key or (kind != 1 and not self.online):
            raise ConnectionError()
        self.sent += 1
        raw = packet(self.key, kind, self.sent, data)
        try:
            count = self.port.write(raw)
        except OSError:
            self.disconnect("writeError")
            raise
        if count != len(raw):
            self.disconnect("shortWrite")
            raise ConnectionError()

    async def read(self, kind, data=b""):
        if self.waiter:
            raise RuntimeError("simultaneous CDC read")
        future = asyncio.get_running_loop().create_future()
        self.waiter = (kind, future)
        try:
            self.send(kind, data)
            return await asyncio.wait_for(future, 2 if kind == 7 else 1)
        except Exception as exc:
            future.cancel()
            self.disconnect("replyTimeout" if isinstance(exc, TimeoutError) else "requestError")
            raise
        finally:
            self.waiter = None

    def accept(self, data):
        self.buf.extend(data)
        while len(self.buf) >= HEADER.size:
            magic, n, kind, seq = HEADER.unpack_from(self.buf)
            if magic != b"U4" or n > 464:
                del self.buf[0]
                continue
            end = HEADER.size+n
            if len(self.buf) < end+16:
                return
            body, tag = bytes(self.buf[:end]), bytes(self.buf[end:end+16])
            del self.buf[:end+16]
            value = body[HEADER.size:]
            if kind == 0 and n == 16:
                key = hmac.digest(self.session._session, value, "sha256")
                if hmac.compare_digest(sign(key, body), tag) and key != self.key:
                    if self.online:
                        # Only a diagnostic hint. Never rekey a live transfer.
                        self.peer_challenge = True
                    else:
                        self.key, self.sent, self.received, self.beat = key, 0, seq, 0
                continue
            if not self.key or seq <= self.received or not hmac.compare_digest(sign(self.key, body), tag):
                continue
            self.received = seq
            if kind == 1 and n == 33 and self.sent:
                self.peer_challenge = False
                self.online, self.ack = True, time.monotonic()
                self.summary(value)
            elif self.online and kind == 2 and self.frame:
                self.frame(self, value)
            elif self.online and kind == 6 and self.screen:
                self.screen(value, True)
            elif self.online and self.waiter and kind == self.waiter[0] and not self.waiter[1].done():
                self.waiter[1].set_result(value)

    async def run(self):
        try:
            while True:
                reason = "openError"
                try:
                    if not self.port:
                        self.port = await asyncio.to_thread(connect)
                        if not self.port:
                            await asyncio.sleep(2)
                            continue
                        self.opened = time.monotonic()
                    now = time.monotonic()
                    self.gap_ms = int(1000*(now-self.last_poll)) if self.last_poll else 0
                    self.last_poll = now
                    # Do not revive a stale session after sleep. Within the lease,
                    # drain the nonblocking port before judging a delayed heartbeat.
                    if self.online and now-self.beat >= DEVICE_LEASE:
                        reason = "leaseExpired"
                        raise TimeoutError()
                    late = self.online and now-self.ack > HEARTBEAT_TIMEOUT
                    reason = "readError"
                    if raw := self.port.read(4096):
                        self.accept(raw)
                    if now-(self.ack or self.opened) > (HEARTBEAT_TIMEOUT if self.online else 3):
                        reason = "newChallenge" if self.peer_challenge else "heartbeat"
                        raise TimeoutError()
                    if late:
                        self.health["lateReads"] += 1
                    if self.key and now-self.beat >= .36:
                        self.send(1)
                        self.beat = now
                    if self.waiter and self.waiter[0] == 7:
                        await asyncio.sleep(.001)
                    else:
                        await asyncio.sleep(.005 if (self.frame or self.screen) and self.online else .025)
                except Exception:
                    self.disconnect(reason)
                    await asyncio.sleep(1.25)
        finally:
            self.disconnect()
