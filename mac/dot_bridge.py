"""DOT ADV / macOS. Only open the named output. No input stream, audio files or key injection."""
import argparse
import asyncio
import hmac
import struct
import sys
import threading
import time
import uuid
from collections import deque
import numpy as np
from matching import match, get_status, READY

SERVICE, EVENTS, STREAM, REPLY, CAPS = [
    f"52d6000{i}-3236-4d58-b924-a532bcdd3720" for i in range(1, 6)
]
BEGIN, AUDIO, END, ABORT, BEAT, DRAINED, FAILED = 1, 2, 3, 4, 6, 7, 9
HEAD = struct.Struct("<BBIHHH")
STEPS = (7,8,9,10,11,12,13,14,16,17,19,21,23,25,28,31,34,37,41,45,50,55,
         60,66,73,80,88,97,107,118,130,143,157,173,190,209,230,253,279,307,
         337,371,408,449,494,544,598,658,724,796,876,963,1060,1166,1282,1411,
         1552,1707,1878,2066,2272,2499,2749,3024,3327,3660,4026,4428,4871,
         5358,5894,6484,7132,7845,8630,9493,10442,11487,12635,13899,15289,
         16818,18500,20350,22385,24623,27086,29794,32767)
CHANGE = (-1,-1,-1,-1,2,4,6,8)


def response(kind, sid=0, seq=0, flags=0):
    return HEAD.pack(1, kind, sid, seq, 0, flags)


def decode(data, count):
    if count not in (160, 320) or len(data) != 4 + count // 2:
        raise ValueError("frame length")
    predictor, index, reserved = struct.unpack_from("<hBB", data)
    if index > 88 or reserved:
        raise ValueError("IMA state")
    out = np.empty(count, dtype=np.float32)
    for i in range(count):
        nibble = (data[4+i//2] >> (4*(i % 2))) & 15
        step = STEPS[index]
        delta = step >> 3
        if nibble & 4:
            delta += step
        if nibble & 2:
            delta += step >> 1
        if nibble & 1:
            delta += step >> 2
        predictor = max(-32768, min(32767, predictor + (-delta if nibble & 8 else delta)))
        index = max(0, min(88, index + CHANGE[nibble & 7]))
        out[i] = predictor / 32768.0
    return out


def output_device(sd, *, check_format=True):
    found = [(i, dev) for i, dev in enumerate(sd.query_devices())
             if dev["name"] == "BlackHole 2ch" and dev["max_output_channels"] == 2
             and sd.query_hostapis(dev["hostapi"])["name"] == "Core Audio"]
    if len(found) != 1:
        raise RuntimeError("未找到唯一的 BlackHole 2ch 输出，已停止。")
    device, info = found[0]
    rate = round(info["default_samplerate"])
    if rate not in (16000, 24000, 32000, 44100, 48000, 88200, 96000):
        raise RuntimeError("音频采样率未验证。")
    # On macOS the format probe opens a temporary AudioUnit. Do it before
    # opening our stream, never on the event loop servicing the CDC heartbeats.
    if check_format:
        sd.check_output_settings(device=device, channels=2, samplerate=rate, dtype="float32")
    return device, rate


class Playout:
    """Producer is the BLE event loop. Consumer is the PortAudio callback."""

    # Leave room for a temporary Core Audio pause when a dictation app opens
    # the input. This is a ceiling, not a target delay. Playback starts at 60 ms.
    MAX_BACKLOG_MS = 600

    def __init__(self, rate, begin=None):
        self.begin = begin
        self.rate = rate
        self.lock = threading.Lock()
        self.frames = deque()
        self.loss = self.underflow = self.discarded = 0
        self.reset()

    def reset(self, sid=0, samples=0):
        self.capture = self.begin(sid) if sid and self.begin else None
        with self.lock:
            self.frames.clear()
            self.sid, self.samples, self.seq, self.queued = sid, samples, 0, 0
            self.last_seq, self.end_at = None, 0
            self.presented_at = None
            self.playing = self.sealed = False
            self.last_rx = time.monotonic()
            self.previous = 0.0

    def put(self, pcm):
        if self.capture:
            self.capture.append(pcm)
        n = round(self.rate * len(pcm) / 16000)
        # Include the preceding sample to keep interpolation continuous at a packet boundary.
        buf = np.interp(np.arange(1, n+1) * 16000 / self.rate,
                        np.arange(len(pcm)+1), np.r_[self.previous, pcm]).astype(np.float32)
        self.previous = float(pcm[-1])
        with self.lock:
            self.frames.append(buf)
            self.queued += n
            while self.queued > self.rate * self.MAX_BACKLOG_MS // 1000:
                self.queued -= len(self.frames.popleft())
                self.discarded += 1
            self.playing |= self.queued >= self.rate * 0.06

    def missing(self, count):
        if count > 12:
            raise ValueError("excessive gap")
        for _ in range(count):
            self.put(np.zeros(self.samples, dtype=np.float32))
            self.loss += 1
            self.seq += 1

    def receive(self, raw):
        if len(raw) < HEAD.size:
            return
        version, kind, sid, seq, n, flags = HEAD.unpack_from(raw)
        if version != 1 or not sid or flags:
            return
        if kind == BEGIN:
            if n in (160, 320) and len(raw) == HEAD.size and not seq and not self.sid:
                self.reset(sid, n)
            return
        if sid != self.sid:
            return
        if kind == ABORT:
            self.reset()
        elif self.sealed:
            return
        elif kind == AUDIO:
            if seq < self.seq or (self.last_seq is not None and seq > self.last_seq):
                return
            if n != self.samples:
                raise ValueError("sample count")
            decoded = decode(raw[HEAD.size:], n)
            self.missing(seq-self.seq)
            self.put(decoded)
            self.seq += 1
            self.last_rx = time.monotonic()
        elif kind == END and len(raw) == HEAD.size and self.last_seq is None:
            if seq+1 < self.seq:
                raise ValueError("invalid end")
            self.last_seq, self.end_at = seq, time.monotonic()

    def poll(self, clock):
        if not self.sid:
            return
        now = time.monotonic()
        if now-self.last_rx > 1.1:
            raise ValueError("stale stream")
        if self.last_seq is not None and not self.sealed:
            if self.seq <= self.last_seq and now-self.end_at < 0.045:
                return
            self.missing(self.last_seq+1-self.seq)
            with self.lock:
                self.playing = self.sealed = True
        with self.lock:
            done = self.sealed and not self.queued and self.presented_at is not None and clock >= self.presented_at
        if done:
            reply = response(DRAINED, self.sid, self.last_seq)
            self.reset()
            return reply

    def render(self, out, count, timing, status):
        out.fill(0)
        if not self.lock.acquire(blocking=False):
            return
        try:
            if not self.playing:
                return
            wrote = 0
            while self.frames and wrote < count:
                buf = self.frames[0]
                n = min(len(buf), count-wrote)
                out[wrote:wrote+n, :] = buf[:n, None]
                if n == len(buf):
                    self.frames.popleft()
                else:
                    self.frames[0] = buf[n:]
                self.queued -= n
                wrote += n
            if wrote:
                self.presented_at = max(timing.currentTime, timing.outputBufferDacTime) + wrote/self.rate
            if wrote < count and not self.sealed:
                self.underflow += 1
        finally:
            self.lock.release()


async def devices():
    from bleak import BleakAdapter, BleakScanner
    adapter = await BleakAdapter.get()
    result = await adapter.get_connected_devices([SERVICE])
    # A keyboard can already belong to the OS and have stopped advertising.
    result.extend(await BleakScanner.discover(timeout=3.0, service_uuids=[SERVICE]))
    return {d.address.lower(): d for d in result}


async def play_session(client, session, sd, index, rate, stop, changed, status, health=None, begin=None):
    """One authenticated DOT2 stream shared by CLI and app, on an existing BLE connection."""
    play = Playout(rate, begin)
    pending = deque(maxlen=16)
    subscribed = []
    enabled = True
    completed = aborted = failed = 0
    wake = asyncio.Event()

    def report(stage):
        changed(stage, dict(rate=rate, completed=completed, aborted=aborted, failed=failed,
                            lost=play.loss, discarded=play.discarded, underflow=play.underflow))

    wired = getattr(session, "wired", None)
    usb_sid = None

    def dropped():
        nonlocal usb_sid, aborted
        if usb_sid is not None and play.sid == usb_sid:
            play.reset()
            aborted += 1
            report("ready")
            wake.set()
        usb_sid = None

    def on_frame(sender, data):
        nonlocal aborted, usb_sid
        if not enabled or len(data) < HEAD.size:
            return
        _, kind, sid, *_ = HEAD.unpack_from(data)
        via_usb = wired is not None and sender is wired
        if kind == BEGIN and not play.sid:
            usb_sid = sid if via_usb else None
        if via_usb != (sid == usb_sid):
            return
        previous = play.sid
        if stop.is_set() and not previous and kind == BEGIN:
            pending.append(response(FAILED, sid))
            wake.set()
            return
        try:
            play.receive(bytes(data))
            if not previous and play.sid:
                report("speaking")
            elif previous and not play.sid:
                aborted += 1
                report("ready")
            elif play.sid == sid and kind == END and play.last_seq is not None:
                report("draining")
        except ValueError:
            if sid == play.sid:
                play.reset()
            pending.append(response(FAILED, sid))
        if kind != AUDIO or pending:
            wake.set()

    async def send(packet):
        if usb_sid is not None and packet[1] in (DRAINED, FAILED) and HEAD.unpack(packet)[2] == usb_sid:
            try:
                wired.send(2, packet)
                return
            except OSError:
                wired.disconnect()
                return False
        await asyncio.wait_for(client.write_gatt_char(REPLY, session.sign(packet), response=True), 1.3)

    with sd.OutputStream(device=index, samplerate=rate, channels=2, dtype="float32",
                         blocksize=rate//100, latency="low", callback=play.render) as stream:
        try:
            if output_device(sd, check_format=False) != (index, rate) or not stream.active:
                raise RuntimeError("BlackHole 配置变化。")
            for characteristic in (EVENTS, STREAM):
                await asyncio.wait_for(client.start_notify(characteristic, on_frame), 4)
                subscribed.append(characteristic)
            if wired:
                wired.frame, wired.drop = on_frame, dropped
            await send(response(BEAT))
            current = await status()
            if not current.flags & READY or not hmac.compare_digest(current.receipt, session.receipt):
                raise RuntimeError("语音会话没有通过设备确认。")
            beat = time.monotonic() + 1
            if not play.sid:
                report("ready")
            while client.is_connected:
                if not stream.active:
                    raise RuntimeError("BlackHole 输出已关闭。")
                now = time.monotonic()
                if now >= beat:
                    if output_device(sd, check_format=False) != (index, rate):
                        raise RuntimeError("BlackHole 配置变化。")
                    if health:
                        health()
                    pending.append(response(BEAT))
                    beat = now + 1
                try:
                    # poll resets the player on success. Keep only that utterance until its ACK.
                    capture = play.capture
                    done = play.poll(stream.time)
                    if done:
                        pending.append(done)
                except ValueError:
                    pending.append(response(FAILED, play.sid))
                    play.reset()
                while pending:
                    packet = pending.popleft()
                    sent = await send(packet)
                    if packet[1] == DRAINED:
                        if sent is False:
                            failed += 1
                            report("ready")
                            continue
                        if capture:
                            capture.drained()
                        completed += 1
                        report("ready")
                    elif packet[1] == FAILED:
                        failed += 1
                        report("speaking" if play.sid else "ready")
                # Keep the stream and heartbeats alive through the last ACK.
                if stop.is_set() and not play.sid:
                    break
                wake.clear()
                try:
                    await asyncio.wait_for(wake.wait(), .005 if play.sid else .1)
                except TimeoutError:
                    pass
        finally:
            enabled = False
            active = play.sid
            play.reset()
            stream.abort()
            if client.is_connected and active:
                try:
                    await send(response(FAILED, active))
                except Exception:
                    pass
            if wired:
                wired.frame = wired.drop = None
            for characteristic in reversed(subscribed):
                if client.is_connected:
                    try:
                        await asyncio.wait_for(client.stop_notify(characteristic), 1.5)
                    except Exception:
                        pass


async def connect(device, options):
    import sounddevice as sd
    from bleak import BleakClient
    from adv_audio import voice_lease

    def changed(stage, stats):
        if stage == "ready" and not any(stats[k] for k in ("completed", "aborted", "failed")):
            print("已匹配，语音就绪。输出至 BlackHole 2ch。按 Ctrl+C 退出。", flush=True)

    with voice_lease():
        index, rate = output_device(sd)
        async with BleakClient(device, services=[SERVICE]) as client:
            if bytes(await client.read_gatt_char(CAPS)) != b"DOT2/16000/IMA":
                raise RuntimeError("固件协议版本不匹配。")
            session = await match(client, options.bind)
            await play_session(client, session, sd, index, rate, asyncio.Event(), changed,
                               lambda: get_status(client))
    print("连接断开，已清空音频。需要重新连接。")


async def main():
    parser = argparse.ArgumentParser(description="DOT ADV 至 BlackHole 2ch。在 ADV 上按 Fn+G 设置激活键。")
    choice = parser.add_mutually_exclusive_group(required=True)
    choice.add_argument("--check", action="store_true", help="只查询输出格式")
    choice.add_argument("--list", action="store_true", help="查找 DOT 设备")
    choice.add_argument("--device", type=uuid.UUID, help="明确选择 --list 中的 Mac BLE UUID")
    parser.add_argument("--bind", action="store_true", help="首次匹配或更换 Mac，须在 ADV 上确认")
    args = parser.parse_args()
    if args.bind and not args.device:
        parser.error("--bind 须与 --device 一起使用。")
    if sys.platform != "darwin":
        raise SystemExit("仅支持 macOS。")
    if args.check:
        import sounddevice as sd
        print("BlackHole 2ch / Core Audio / %d Hz / stereo" % output_device(sd)[1])
        return
    found = await devices()
    if args.list:
        print("\n".join(f"{key}  {device.name}" for key, device in found.items()) or "未发现 DOT。")
        return
    device = found.get(str(args.device))
    if device is None:
        raise SystemExit("指定设备未连接或不可见，请确认已配对。")
    await connect(device, args)


if __name__ == "__main__":
    try:
        asyncio.run(main())
    except RuntimeError as err:
        raise SystemExit(str(err)) from err
    except KeyboardInterrupt:
        pass
