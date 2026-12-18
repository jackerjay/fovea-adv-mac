"""Application protocol over the already authenticated USB session. No ROM API."""
import asyncio
import hashlib
import os
import re
import stat
import struct
import time

from adv_audio import ROOT

HEADER = struct.Struct("<8sII32s3Bx")
REPLY = struct.Struct("<BBI")
LIMIT = 0x330000
ASK, WRITE, VERIFY, REBOOT, ERROR = range(1, 6)


def take(token, current, root=ROOT):
    # Swift checked the P-256 signature and displayed the target before staging.
    # Path never comes from the page. The ADV checks the signature independently.
    if not re.fullmatch("[a-f0-9]{64}", token):
        raise ValueError()
    path = root / ("update-" + token)
    fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    with os.fdopen(fd, "rb") as stream:
        meta = os.fstat(fd)
        if (not stat.S_ISREG(meta.st_mode) or meta.st_uid != os.getuid()
                or not 384 < meta.st_size <= LIMIT + 128):
            raise ValueError()
        raw = stream.read(LIMIT + 129)
    if hashlib.sha256(raw).hexdigest() != token:
        raise ValueError()
    path.unlink()
    magic, build, size, digest, *version = HEADER.unpack_from(raw)
    body = raw[128:]
    if (magic != b"FADV8M01" or not current or build <= current or size != len(body)
            or hashlib.sha256(body).digest() != digest or body[0] != 0xe9 or body[12:14] != b"\x09\0"):
        raise ValueError()
    return raw, dict(version=".".join(map(str, version)), build=build)


class Rejected(Exception):
    pass


async def install(usb, raw, publish):
    image = raw[128:]
    total = len(image)
    key = usb.key

    async def call(op, data=b""):
        if not usb.online or usb.key != key:
            raise ConnectionError()
        reply = await usb.read(7, bytes([op]) + data)
        if len(reply) != REPLY.size:
            raise ConnectionError()
        stage, reason, offset = REPLY.unpack(reply)
        if stage == ERROR:
            raise Rejected({2: "cancel", 3: "write", 4: "verify", 5: "busy", 6: "package"}.get(reason, "usb"))
        if reason or offset > total:
            raise ConnectionError()
        return stage, offset

    deadline = time.monotonic() + 32
    if await call(1, raw[:128]) != (ASK, 0):
        raise ConnectionError()
    publish("confirm", None)
    while True:
        if time.monotonic() > deadline:
            raise Rejected("cancel")
        await asyncio.sleep(.12)
        stage, offset = await call(2)
        if stage == WRITE and not offset:
            break
        if stage != ASK or offset:
            raise ConnectionError()
    last = -1
    for i in range(0, total, 192):
        block = image[i:i+192]
        if await call(3, struct.pack("<I", i) + block) != (WRITE, i + len(block)):
            raise ConnectionError()
        percent = (i + len(block)) * 100 // total
        if percent != last:
            publish("write", percent)
            last = percent
    if await call(4) != (VERIFY, 0):
        raise ConnectionError()
    publish("verify", 0)
    done = 0
    deadline = time.monotonic() + 20
    while done < total:
        await asyncio.sleep(.05)
        stage, count = await call(2)
        if stage != VERIFY or count < done or time.monotonic() > deadline:
            raise ConnectionError()
        done = count
        publish("verify", done * 100 // total)
    # Once commit is requested, a lost reply is ambiguous. Never retry or
    # infer success. Wait for matching version and build on a fresh connection.
    publish("restart", None)
    if await call(5) != (REBOOT, 0):
        raise ConnectionError()
