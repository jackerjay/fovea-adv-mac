"""DOT2 app-level binding over a paired BLE connection. No key material on SD."""
import asyncio
import hmac
import os
from pathlib import Path
import secrets
import stat
import struct
import time

STATUS = "52d60006-3236-4d58-b924-a532bcdd3720"
PROOF = "52d60007-3236-4d58-b924-a532bcdd3720"
KEY_DIR = Path.home() / "Library" / "Application Support" / "DOT ADV"
BOUND, WINDOW, PENDING, VERIFIED, READY = 1, 2, 4, 8, 16


def read_key(device, enroll, root=KEY_DIR):
    path = root / (device.hex() + ".key")
    if enroll:
        root.mkdir(mode=0o700, parents=True, exist_ok=True)
        try:
            fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600)
        except FileExistsError:
            pass
        else:
            with os.fdopen(fd, "wb") as file:
                file.write(secrets.token_bytes(32))
                file.flush()
                os.fsync(file.fileno())
    try:
        fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    except FileNotFoundError as err:
        raise RuntimeError("本机没有此 ADV 的绑定记录。首次连接请带 --bind。") from err
    with os.fdopen(fd, "rb") as file:
        meta = os.fstat(fd)
        if not stat.S_ISREG(meta.st_mode) or meta.st_uid != os.getuid() or meta.st_mode & 0o077:
            raise RuntimeError("绑定文件须为当前账户的私有文件，权限为 0600。")
        key = file.read(33)
    if len(key) != 32:
        raise RuntimeError("绑定文件损坏。请备份后移走该文件，再使用 --bind。")
    return key


class Status:
    def __init__(self, value):
        if len(value) != 72 or value[:4] != b"DOT2":
            raise RuntimeError("未取得匹配信息。请检查系统配对、连接和固件。")
        self.flags = value[4]
        self.device, self.nonce = value[5:21], value[21:37]
        self.host, self.receipt = value[37:40], value[40:72]
        self.name = "DOT-" + self.device[:3].hex().upper()


def fingerprint(key, device):
    return hmac.digest(key, b"DOT2/id" + device, "sha256")[:3]


class Session:
    def __init__(self, key, status, nonce):
        def derive(role):
            return hmac.digest(key, b"DOT2" + role + status.device + status.nonce + nonce, "sha256")
        self.request = b"A" + nonce + derive(b"A")
        self.receipt = derive(b"D")
        self._session = derive(b"S")
        self._counter = 0

    def sign(self, control):
        if len(control) != 12:
            raise ValueError("control length")
        self._counter += 1
        data = control + struct.pack("<I", self._counter)
        return data + hmac.digest(self._session, data, "sha256")[:16]


async def get_status(client, device=None):
    s = Status(bytes(await client.read_gatt_char(STATUS)))
    if device is not None and device != s.device:
        raise RuntimeError("ADV 标识已改变，连接已停止。")
    return s


async def match(client, enroll=False, *, expected=None, report=None):
    status = await get_status(client, expected)
    if status.flags & READY:
        raise RuntimeError("已有语音桥就绪，请先暂停它。")
    device = status.device
    if enroll and report and not status.flags & WINDOW:
        raise RuntimeError("请先在 ADV 上打开匹配窗口。")
    key = read_key(device, enroll)
    tag = fingerprint(key, device)
    code = "M-" + tag.hex().upper()
    if report is None:
        print(f"{status.name}  ·  本机匹配标识 {code}", flush=True)
    if enroll:
        if report is None:
            print("请在 ADV 打开匹配窗口，核对两端标识一致后按 ADV 的 Enter。", flush=True)
        until = time.monotonic() + 60
        submitted = False
        while time.monotonic() < until:
            if report:
                report(code, max(1, int(until - time.monotonic() + .99)))
            if status.flags & WINDOW:
                if status.flags & PENDING:
                    if status.host != tag:
                        raise RuntimeError("已有其他请求，请取消匹配。")
                elif not submitted:
                    await client.write_gatt_char(PROOF, b"B" + status.nonce + key, response=True)
                    submitted = True
            elif submitted:
                if not status.flags & BOUND or status.host != tag:
                    raise RuntimeError("匹配取消或超时。")
                break
            await asyncio.sleep(.3)
            status = await get_status(client, device)
        else:
            raise RuntimeError("等待匹配超时，未启动语音。")
    if status.flags & WINDOW or not status.flags & BOUND or status.host != tag:
        raise RuntimeError("匹配标识不符或正在换绑。请核对设备，需换绑时使用 --bind。")
    if status.flags & READY:
        raise RuntimeError("已有语音桥正在运行。")
    session = Session(key, status, secrets.token_bytes(16))
    await client.write_gatt_char(PROOF, session.request, response=True)
    result = await get_status(client, device)
    if not result.flags & VERIFIED or not hmac.compare_digest(result.receipt, session.receipt):
        raise RuntimeError("双向验证失败。未启用语音。")
    return session

