"""Fovea ADV per-user device observer. The CLI and the app share one BLE reader."""
import argparse
import asyncio
import contextlib
import fcntl
import json
import os
import signal
import socket
import sys

from adv_agents import Agents
from adv_history import History
from adv_audio import ROOT, private_root
from adv_status import Observer, empty
from adv_voice import Voice

SOCKET = "observer.sock"


class Detached(RuntimeError):
    """The service that owned the device when we attached has exited."""


def same_user(writer):
    peer = writer.get_extra_info("socket")
    if sys.platform == "darwin":
        # LOCAL_PEERCRED returns struct xucred, starting with version and uid.
        raw = peer.getsockopt(0, 1, 128)
        return len(raw) >= 8 and int.from_bytes(raw[4:8], sys.byteorder) == os.getuid()
    if hasattr(socket, "SO_PEERCRED"):
        return int.from_bytes(peer.getsockopt(socket.SOL_SOCKET, socket.SO_PEERCRED, 12)[4:8],
                              sys.byteorder) == os.getuid()
    return False


class Service:
    def __init__(self, factory=Observer, automatic=False):
        self.snapshot = dict(empty("searching"), choices=[], generation=0)
        self.monitor = factory(self.publish)
        self.subscribers = set()
        self.viewers = {}
        self.agents = None
        self.voice = self.history = None
        if isinstance(self.monitor, Observer):
            self.agents = Agents()
            self.history = History(self.monitor.publish)
            self.voice = self.monitor.voice = Voice(self.monitor.publish, self.monitor.wake.set, automatic, self.history)

    def publish(self, snapshot):
        if self.agents:
            snapshot = dict(snapshot, agents=self.agents.snapshot())
        if self.history:
            snapshot = dict(snapshot, history=self.history.snapshot())
        self.snapshot = snapshot
        # Slow windows receive the newest complete state, never a growing queue.
        for q in self.subscribers:
            if q.full():
                q.get_nowait()
            q.put_nowait(snapshot)

    async def _send(self, writer, q):
        while True:
            data = await q.get()
            writer.write(json.dumps(data, separators=(",", ":")).encode() + b"\n")
            await asyncio.wait_for(writer.drain(), 5)

    def display(self, frame):
        # Never put pixels in the shared snapshot, normal observer output, or a log.
        if not self.snapshot.get("verified") or self.snapshot.get("phase") != "online":
            return
        for queue, (generation, ticket, _) in self.viewers.items():
            if generation != self.snapshot["generation"]:
                continue
            if queue.full():
                queue.get_nowait()
            queue.put_nowait(dict(screen=frame, generation=generation, ticket=ticket))

    def subscribe(self, queue, command):
        control = self.voice.control if self.voice else None
        if command != "screen:off":
            parts = command.split(":")
            if (len(parts) != 3 or parts[1] != str(self.snapshot["generation"])
                    or not parts[2].isdigit() or len(parts[2]) > 10 or not 0 < int(parts[2]) <= 0xffffffff
                    or not self.snapshot.get("verified") or self.snapshot.get("phase") != "online"
                    or not control or not control.running or not control.data.get("screen")):
                return
        old = self.viewers.pop(queue, None)
        if old:
            old[2].cancel()
        if command != "screen:off":
            if old and old[:2] != (self.snapshot["generation"], int(parts[2])) and not queue.empty():
                queue.get_nowait()
            timeout = asyncio.get_running_loop().call_later(2.3, self.subscribe, queue, "screen:off")
            self.viewers[queue] = self.snapshot["generation"], int(parts[2]), timeout
            control.preview(self.display)
        elif old:
            if not queue.empty():
                queue.get_nowait()
            if not self.viewers and control and control.running:
                control.preview(None)

    async def accept(self, reader, writer):
        q = asyncio.Queue(maxsize=1)
        frames = asyncio.Queue(maxsize=1)
        sender = pixels = None
        try:
            if not same_user(writer):
                return
            self.subscribers.add(q)
            q.put_nowait(self.snapshot)
            sender = asyncio.create_task(self._send(writer, q))
            sender.add_done_callback(lambda _: writer.close())
            while raw := await reader.readline():
                command = raw.decode("ascii").strip()
                if command.startswith("screen:"):
                    self.subscribe(frames, command)
                    if frames in self.viewers and not pixels:
                        pixels = asyncio.create_task(self._send(writer, frames))
                        pixels.add_done_callback(lambda _: writer.close())
                elif self.voice and command.startswith(f"desk:{self.snapshot['generation']}:"):
                    self.voice.management(command.split(":", 2)[2])
                elif self.history and command.startswith("history:"):
                    self.history.request(command[8:])
                elif self.agents and command.startswith("event:"):
                    if event := self.agents.receive(command[6:]):
                        self.voice.relay(event)
                        self.monitor.publish()
                elif self.agents and command in {"agents:"+k for k in (
                        "check", "install", "remove", "clear", "excerpts", "private")}:
                    if event := self.agents.request(command[7:]):
                        self.voice.relay(event)
                    self.monitor.publish()
                elif (command in ("refresh", "audio:check") or
                        (command.startswith("select:") and command[7:] in self.snapshot["choices"]) or
                        command in {f"voice:{verb}:{self.snapshot['generation']}"
                                    for verb in ("start", "pause", "bind", "cancel")}):
                    self.monitor.request(command)
        except (OSError, ValueError):
            pass
        finally:
            self.subscribers.discard(q)
            self.subscribe(frames, "screen:off")
            for task in (sender, pixels):
                if task:
                    task.cancel()
                    await asyncio.gather(task, return_exceptions=True)
            writer.close()


@contextlib.asynccontextmanager
async def owner(directory=ROOT, factory=Observer, automatic=False):
    """Only a lock holder may remove a stale socket or start a BLE session."""
    private_root(directory)
    fd = os.open(directory / "observer.lock", os.O_RDWR | os.O_CREAT | os.O_NOFOLLOW, 0o600)
    try:
        try:
            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            yield False
            return
        path = directory / SOCKET
        if path.is_socket():
            path.unlink()
        service = Service(factory, automatic)
        server = await asyncio.start_unix_server(service.accept, path=path, limit=2048)
        path.chmod(0o600)
        if service.history:
            service.history.check()
        task = asyncio.create_task(service.monitor.run())
        try:
            yield True
        finally:
            # On Python 3.13+ wait_closed also waits for every subscriber.
            # Close streams before waiting so a window can take over after CLI exit.
            server.close()
            if hasattr(server, "close_clients"):
                server.close_clients()
            await server.wait_closed()
            task.cancel()
            await asyncio.gather(task, return_exceptions=True)
            if service.voice:
                await service.voice.close()
            if service.history:
                await service.history.close()
            if path.is_socket():
                path.unlink()
    finally:
        os.close(fd)


async def attach(directory=ROOT):
    # The other process may have acquired the lock just before binding.
    for attempt in range(20):
        try:
            reader, writer = await asyncio.open_unix_connection(directory / SOCKET, limit=65536)
            if not same_user(writer):
                writer.close()
                raise RuntimeError("设备服务不属于当前账户。")
            return reader, writer
        except (FileNotFoundError, ConnectionRefusedError):
            if attempt == 19:
                raise Detached("无法连接设备服务。") from None
            await asyncio.sleep(.05)


async def stream(mode, stop, directory):
    reader, writer = await attach(directory)
    loop = asyncio.get_running_loop()
    piped = mode == "app"

    def receive():
        data = os.read(sys.stdin.fileno(), 512)
        if data:
            writer.write(data)
        else:
            stop.set()

    if piped:
        loop.add_reader(sys.stdin.fileno(), receive)
        writer.write(b"audio:check\n")
    try:
        while raw := await reader.readline():
            if mode == "once" and json.loads(raw)["phase"] in ("searching", "connecting", "authorizing"):
                continue
            sys.stdout.buffer.write(raw)
            sys.stdout.buffer.flush()
            if mode == "once":
                return
        raise Detached("设备服务已退出。")
    except ConnectionError:
        raise Detached("设备服务已断开。") from None
    finally:
        if piped:
            loop.remove_reader(sys.stdin.fileno())
        writer.close()


async def observe(mode, stop, directory=ROOT, factory=Observer, *, automatic=False):
    while not stop.is_set():
        async with owner(directory, factory, automatic) as leader:
            if mode == "serve":
                if not leader:
                    raise RuntimeError("已有设备服务在运行。")
                await stop.wait()
                return
            listener = asyncio.create_task(stream(mode, stop, directory))
            stopping = asyncio.create_task(stop.wait())
            try:
                done, _ = await asyncio.wait([listener, stopping], return_when=asyncio.FIRST_COMPLETED,
                                             timeout=32 if mode == "once" else None)
                if not done:
                    raise RuntimeError("读取设备状态超时。")
                if listener in done:
                    await listener
                return
            except Detached:
                if leader or mode not in ("app", "watch"):
                    raise
                # A short-lived CLI may have owned the lock. Clear its state
                # before competing for ownership again.
                print(json.dumps(empty("offline")), flush=True)
            finally:
                for task in (listener, stopping):
                    task.cancel()
                await asyncio.gather(listener, stopping, return_exceptions=True)
        await asyncio.sleep(.25)


async def run(mode, automatic=False):
    stop = asyncio.Event()
    loop = asyncio.get_running_loop()
    for sig in (signal.SIGINT, signal.SIGTERM):
        loop.add_signal_handler(sig, stop.set)
    await observe(mode, stop, automatic=automatic)


def check_bundle():
    """Exercise the frozen imports and pinned images without acquiring a device lease."""
    from pathlib import Path
    from bleak.backends.corebluetooth.client import BleakClientCoreBluetooth
    from cryptography.hazmat.primitives.serialization import load_der_public_key
    from esptool.targets.esp32s3 import ESP32S3ROM
    from serial.tools import list_ports_osx
    import numpy
    import sounddevice
    from adv_firmware import RELEASE_KEY, catalog

    resources = Path(sys.executable).parents[1]
    key = (resources / "release.der").read_bytes()
    if key != RELEASE_KEY or load_der_public_key(key).key_size != 256:
        raise RuntimeError("无效的固件验签公钥")
    images = catalog(resources / "firmware")
    print(json.dumps({"images": len(images), "portAudio": sounddevice.get_portaudio_version()[0],
                      "sampleBytes": numpy.dtype("<i2").itemsize}))


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-check"]:
        check_bundle()
        raise SystemExit(0)
    if sys.argv[1:] in (["--firmware-ui"], ["--firmware-first"]):
        from adv_firmware import serve
        serve("first" if sys.argv[1] == "--firmware-first" else "rescue")
        raise SystemExit(0)
    parser = argparse.ArgumentParser(description="Fovea ADV · 本机设备状态")
    parser.add_argument("--voice", action="store_true", help="仅配合 --serve，为已匹配设备启动语音")
    options = parser.add_mutually_exclusive_group()
    for name, help_text in [("once", "读取一次状态"), ("watch", "持续输出状态"),
                            ("serve", "仅运行后台服务"), ("app", argparse.SUPPRESS)]:
        options.add_argument("--" + name, dest="mode", action="store_const", const=name, help=help_text)
    try:
        args = parser.parse_args()
        if args.voice and args.mode != "serve":
            parser.error("--voice 只可与 --serve 一起使用")
        asyncio.run(run(args.mode or "once", args.voice))
    except (RuntimeError, OSError) as e:
        raise SystemExit(str(e)) from None
