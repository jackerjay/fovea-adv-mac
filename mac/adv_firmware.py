"""Foreground, one-shot USB operation. No file paths or offsets from UI or IPC."""
import contextlib
from dataclasses import dataclass
import hashlib
import json
import os
from pathlib import Path
import re
import secrets
import select
import stat
import sys
import time
import struct
import zlib

from adv_audio import ROOT, VoiceBusy, private_root, voice_lease

# Local development trust anchor. Release signing material stays out of the app.
RELEASE_KEY = bytes.fromhex(
    "3059301306072a8648ce3d020106082a8648ce3d03010703420004e3abee2a5f"
    "11c150124fb0d90ff3165f6b78278ee24809a1ecc84a391fda781227777a1c90"
    "7a59c434207ae1d843ce74da525ed3f78375acc17a543400b2dc25"
)
VERSION = "0.4.2"
BUILD = 2026121605
APP = 0x10000
APP1 = 0x340000
TIMEOUT = 120
# Pinned release inputs. Different compilations must be reviewed and re-pinned.
FILES = {
    "boot": ("DOT-ADV-first-flash/0x0000-bootloader.bin", 20000,
             "ac49562618058b86de5cb847ad0820731140d10ebb28753d3387a6849c90121b"),
    "table": ("DOT-ADV-first-flash/0x8000-partitions.bin", 3072,
              "1d9cca96de0fe07ad7fc0648b9878ddecd9ce565e38b589ad20fea698ed4c80c"),
    "ota": ("DOT-ADV-first-flash/0xE000-boot_app0.bin", 8192,
            "f94c5d786a7a8fab06ac5d10e33bf37711a6697636dc037559ea19cc410a17f0"),
    "r2": ("DOT-ADV-first-flash/0x10000-DOT-ADV.bin", 1231040,
           "2bda25dd91b180b3082177958b57b2a1c86d47bb907b9842e17fdd780b3a88ac"),
    "m3": ("0x10000-Fovea-ADV-0.3.0.bin", 1235632,
           "72291e451bcf868ab1715a1839fccc8422579a57f1e47b178a1e09d2423f2f22"),
    "app": ("0x10000-Fovea-ADV-0.4.2.bin", 1366512,
            "a347efc39a0821f285f26b66ef78676bc5056cc2b81e216fe573d6efa775364f"),
    "m41": ("0x10000-Fovea-ADV-0.4.1.bin", 1311952,
            "7f6aef72d535704b3c8163dc7d696b4bf135b8797db18f5ff32db47ce730b646"),
    "m40": ("0x10000-Fovea-ADV-0.4.0.bin", 1305200,
            "c0a6b3d8e0a8c95bac7768ccf9b228dc8491535db5d4d2e3d0b05bf4299cb5f5"),
    "m31": ("0x10000-Fovea-ADV-0.3.1.bin", 1235728,
            "6b39f39fbe4b25c3a6035bb753e04fc3ac683be092650274a9f7e7ba8b3acc7c"),
    "stock": ("ADV-Factory-V0.3/K132-Adv-Cardputer-Adv-UserDemo-V0.3_0x0.bin", 2690480,
              "7bb1532427c875445b16186b6139afa371f67ddbdc83ae5bfe4a9089c7883b74"),
}
TARGETS = {"install": ("boot", "table", "ota", "app"), "update": ("app",),
           "rollback": ("r2",), "restore": ("stock",)}
OFFSETS = {"boot": 0, "table": 0x8000, "ota": 0xe000, "app": APP, "m41": APP, "m3": APP, "m31": APP, "m40": APP, "r2": APP, "stock": 0}
LABELS = {"app": f"Fovea ADV {VERSION}", "m3": "Fovea ADV 0.3.0", "m31": "Fovea ADV 0.3.1",
          "m41": "Fovea ADV 0.4.1", "m40": "Fovea ADV 0.4.0", "stock": "M5Stack User Demo ADV-V0.3", "r2": "DOT R2"}


class Refused(Exception):
    """Stable failure code only. Serial exceptions may contain personal IDs."""


def digest(data):
    return hashlib.sha256(data).hexdigest()


def is_image(blob):
    return (len(blob) > 256 and blob[0] == 0xe9 and blob[12:14] == b"\x09\x00"
            and blob[23] == 1 and hashlib.sha256(blob[:-32]).digest() == blob[-32:])


def catalog(directory):
    data = {}
    for key, (relative, size, sha) in FILES.items():
        path = directory / relative
        if path.is_symlink() or not path.is_file() or path.stat().st_size != size:
            raise Refused("image")
        blob = path.read_bytes()
        if digest(blob) != sha:
            raise Refused("image")
        data[key] = blob
    info = bytes([1, 16, 1, 4, *map(int, VERSION.split(".")), 0]) + BUILD.to_bytes(4, "little") + bytes([0x7d, 0x1f, 0, 0])
    if (not all(is_image(data[k]) for k in ("boot", "app", "m41", "m40", "m31", "m3", "r2"))
            or not is_image(data["stock"][APP:]) or len(data["app"]) > 0x330000
            or RELEASE_KEY not in data["app"] or info not in data["app"]):
        raise Refused("image")
    return data


def address(key, slot):
    return slot if key in ("app", "r2") else OFFSETS[key]


def plans(actions, slot=APP):
    options = []
    for action in actions:
        keys = TARGETS[action]
        parts = []
        for key in keys:
            start = address(key, slot)
            _, size, sha = FILES[key]
            # Sectors intersecting the last bytes are erased in their entirety.
            end = (start + size + 4095) // 4096 * 4096 - 1
            parts.append(dict(range=f"0x{start:04X}–0x{end:04X}", size=size, sha=sha))
        options.append(dict(action=action, target=LABELS[keys[-1]], parts=parts))
    return options


def eligible_port(ports):
    usable = [p.device for p in ports if (p.vid, p.pid) == (0x303a, 0x1001)
              and getattr(p, "product", None) != "Fovea ADV"
              and re.fullmatch(r"/dev/cu\.usbmodem[A-Za-z0-9_-]+", p.device)]
    if len(usable) != 1:
        raise Refused("multiple" if usable else "noPort")
    return usable[0]


def usb_port():
    from serial.tools.list_ports import comports
    return eligible_port(comports())


def identity(esp):
    if esp.CHIP_NAME != "ESP32-S3" or esp.secure_download_mode:
        raise Refused("chip")
    if esp.get_secure_boot_enabled() or esp.get_flash_encryption_enabled():
        raise Refused("protected")
    if esp.get_flash_cap() != 1:
        raise Refused("capacity")
    mac = bytes(esp.read_mac())
    if len(mac) != 6 or len(set(mac)) < 2:
        raise Refused("chip")
    return digest(b"Fovea ADV USB v1" + mac)


class Board:
    def __init__(self, port, esp):
        self.port, self.esp = port, esp

    def check(self):
        if usb_port() != self.port:
            raise Refused("changed")
        device = identity(self.esp)
        if self.esp.flash_id(cache=False) >> 16 & 255 != 0x17:
            raise Refused("capacity")
        return device

    def read(self, offset, size, progress=None):
        # Keep one KiB in flight. Long stub read windows can overrun the
        # native USB serial bridge before the host acknowledges a block.
        data = bytearray()
        for pos in range(0, size, 1024):
            length = min(1024, size - pos)
            chunk = self._block(offset + pos, length)
            if len(chunk) != length:
                raise Refused("serial")
            data.extend(chunk)
            if progress:
                progress(len(data), size)
        return bytes(data)

    def _block(self, address, length):
        from esptool.util import FatalError
        try:
            return self.esp.read_flash(address, length)
        except FatalError:
            # Certain SLIP frames stall consistently on the S3 USB bridge.
            # Only retry reads, bounded to this same address on the held FD.
            if length <= 128:
                raise
            self.esp.flush_input()
            half = length // 2
            return self._block(address, half) + self._block(address + half, length - half)

    def write(self, parts, progress):
        import esptool
        from esptool.logger import log
        # A fresh one-shot process owns this logger. Forward only byte counts.
        log.progress_bar = lambda cur_iter, total_iters, **kw: progress(cur_iter, total_iters)
        esptool.write_flash(self.esp, parts, flash_mode="keep", flash_freq="keep",
                            flash_size="keep", erase_all=False, force=False, encrypt=False)

    def reset(self):
        # On the ADV's USB Serial/JTAG port RTS can leave the ROM downloader
        # active after a manual G0 boot. The S3 watchdog resets the entire chip.
        import esptool
        esptool.reset_chip(self.esp, "watchdog-reset")


@contextlib.contextmanager
def connect(port):
    import esptool
    with esptool.detect_chip(port, connect_mode="no-reset", connect_attempts=2) as rom:
        identity(rom)
        esp = rom if rom.IS_STUB else rom.run_stub()
        esptool.attach_flash(esp)
        yield Board(port, esp)


@dataclass(frozen=True)
class Source:
    name: str
    actions: tuple
    slot: int = APP
    fingerprint: str = ""


def active_slot(data, factory):
    if data == factory:
        return APP
    if len(data) != 8192:
        raise Refused("slot")
    # IDF writes the sequence checksum with a 0xffffffff starting CRC.
    # Accept only completed selections. Never guess during a pending boot.
    choices = []
    for pos in (0, 4096):
        record = data[pos:pos+4096]
        seq, state, crc = struct.unpack_from("<I20xII", record)
        if (seq in (0, 0xffffffff) or crc != zlib.crc32(record[:4], 0xffffffff)
                or record[4:24] != b"\xff"*20 or record[32:] != b"\xff"*4064):
            raise Refused("slot")
        if state == 2 or (seq == 1 and record == factory[:4096]):
            choices.append(seq)
        elif state not in (3, 4):  # invalid or aborted slots are skipped
            raise Refused("slot")
    if not choices or len(set(choices)) != len(choices):
        raise Refused("slot")
    return APP if max(choices) % 2 else APP1


def identify(board, files, interrupted=None, rescue=False):
    table = board.read(0x8000, 3072)
    stock = files["stock"]
    if table == stock[0x8000:0x8c00]:
        # The factory's NVS is mutable and private. Never read it.
        if (board.read(0, 0x8000) == stock[:0x8000]
                and board.read(APP, len(stock) - APP) == stock[APP:]):
            return Source("stock", ("install",))
    elif table == files["table"] and board.read(0, len(files["boot"])) == files["boot"]:
        selector = board.read(0xe000, 8192)
        try:
            slot = active_slot(selector, files["ota"])
        except Refused:
            if interrupted == "install":
                return Source("interrupted", ("install", "restore"))
            raise
        prefix = board.read(slot, 256)
        for key in ("r2", "m3", "m31", "m40", "m41", "app"):
            candidate = files[key]
            if prefix == candidate[:256] and board.read(slot, len(candidate)) == candidate:
                actions = ("update", "restore") if key == "r2" else ("update", "rollback", "restore")
                return Source(key, actions, slot, digest(selector))
        if interrupted in ("update", "rollback"):
            return Source("interrupted", (interrupted, "restore"), slot, digest(selector))
        if rescue:
            # Explicit rescue only. Keep the exact observed slot and contents
            # bound to this confirmation even when the old image cannot boot.
            return Source("unknown", ("update",), slot, digest(selector + board.read(slot, 0x330000)))
    if interrupted in ("install", "restore"):
        return Source("interrupted", (interrupted, "restore") if interrupted == "install" else ("restore",))
    raise Refused("layout")


class Session:
    """One port held from read-only inspection to confirmation or cancellation."""
    def __init__(self, board, directory, emit, root=ROOT, mode=None):
        self.mode = mode
        self.board, self.directory, self.emit, self.root = board, directory, emit, root
        self.token = None
        self.stage = "inspect"

    def phase(self, stage, **fields):
        self.stage = stage
        self.emit(dict(stage=stage, **fields))

    def inspect(self):
        self.token = None
        self.phase("inspect")
        self.device = self.board.check()
        private_root(self.root)
        self.journal = self.root / ("pending-" + self.device)
        self.pending = self.journal.read_text() if self.journal.is_file() else None
        files = catalog(self.directory)
        self.source = identify(self.board, files, self.pending, self.mode == "rescue")
        self.actions = self.source.actions
        if self.mode == "first":
            if self.source.name in ("r2", "m3", "m31", "m40", "m41"):
                self.actions = ("update",)  # explicit one-time installation of the receiver
            elif "install" in self.actions:
                self.actions = ("install",)
            else:
                raise Refused("rescue")
        if self.mode == "rescue" and "install" in self.source.actions:
            raise Refused("first")
        if self.pending in TARGETS and self.source.name == TARGETS[self.pending][-1]:
            # A transport failure may have interrupted verification only. Do
            # not offer to reflash a completed target before checking it.
            keys = TARGETS[self.pending]
            if all(self.board.read(address(k, self.source.slot), len(files[k])) == files[k] for k in keys):
                if self.board.check() != self.device:
                    raise Refused("changed")
                self.journal.unlink(missing_ok=True)
                self.phase("verified", reset=False, action=self.pending, target=LABELS[keys[-1]])
                return
        self.token = secrets.token_hex(24)
        self.deadline = time.monotonic() + TIMEOUT
        self.phase("review", token=self.token, port=self.board.port, chip=self.device[:8].upper(),
                   source=self.source.name, current=LABELS.get(self.source.name),
                   slot="app1" if self.source.slot == APP1 else "app0",
                   options=plans(self.actions, self.source.slot), timeout=TIMEOUT)

    def confirm(self, token, action):
        expected, self.token = self.token, None
        if (not expected or not isinstance(token, str) or not secrets.compare_digest(expected, token)
                or action not in self.actions or time.monotonic() >= self.deadline):
            raise Refused("expired")
        self.phase("recheck")
        files = catalog(self.directory)
        if (self.board.check() != self.device
                or identify(self.board, files, self.pending, self.mode == "rescue") != self.source
                or self.board.check() != self.device):
            raise Refused("changed")
        parts = [(address(k, self.source.slot), files[k]) for k in TARGETS[action]]
        # Store only the interrupted operation, never the flash contents or keys.
        self.journal.write_text(action)
        self.phase("write", action=action)
        self.board.write(parts, self.progress("write"))
        self.verify(action, parts)

    def verify(self, action, parts):
        self.phase("verify", action=action)
        for start, blob in parts:
            if self.board.read(start, len(blob), self.progress("verify")) != blob:
                raise Refused("verify")
        if self.board.check() != self.device:
            raise Refused("changed")
        self.journal.unlink(missing_ok=True)
        try:
            self.board.reset()
            reset = True
        except Exception:
            reset = False
        self.phase("verified", reset=reset, action=action, target=LABELS[TARGETS[action][-1]])

    def progress(self, stage):
        previous = -1

        def report(done, total, *_):
            nonlocal previous
            pct = min(100, int(done * 100 / total)) if total else 0
            if pct != previous:
                previous = pct
                self.phase(stage, percent=pct)
        return report


def run_once(directory, emit, confirm, mode=None):
    """No observer socket. Hold the same serial FD and voice lock across review."""
    session = None
    try:
        catalog(directory)
        port = usb_port()
        with voice_lease(), connect(port) as board:
            session = Session(board, directory, emit, mode=mode)
            session.inspect()
            if session.stage == "verified":
                return
            reply = confirm(TIMEOUT)
            if reply is None:
                emit(dict(stage="cancelled"))
            elif isinstance(reply, dict) and set(reply) == {"action", "token"}:
                session.confirm(reply["token"], reply["action"])
            else:
                raise Refused("expired")
    except Exception as error:
        stage = session.stage if session else "inspect"
        code = (str(error) if isinstance(error, Refused) else
                "busy" if isinstance(error, VoiceBusy) else "serial")
        emit(dict(stage="error", failedAt=stage, reason=code))


def app_parent():
    """Only the app executable in this bundle can host the confirmation pipe."""
    import ctypes
    if not getattr(sys, "frozen", False) or not stat.S_ISFIFO(os.fstat(0).st_mode):
        return False
    buf = ctypes.create_string_buffer(4096)
    size = ctypes.CDLL("/usr/lib/libproc.dylib").proc_pidpath(os.getppid(), buf, len(buf))
    expected = Path(sys.executable).parents[2] / "MacOS/FoveaADV"
    return bool(size > 0 and Path(os.fsdecode(buf.value)).samefile(expected))


def serve(mode):
    if not app_parent():
        raise SystemExit(2)
    directory = Path(sys.executable).parents[1] / "firmware"
    output = sys.stdout

    def emit(payload):
        # If the app unexpectedly exits after confirmation, finish verification.
        with contextlib.suppress(BrokenPipeError):
            print(json.dumps(payload), file=output, flush=True)

    def confirm(timeout):
        if not select.select([sys.stdin], [], [], timeout)[0]:
            raise Refused("expired")
        line = sys.stdin.buffer.readline(256)
        return json.loads(line) if line else None

    with open(os.devnull, "w") as sink, contextlib.redirect_stdout(sink):
        run_once(directory, emit, confirm, mode)
