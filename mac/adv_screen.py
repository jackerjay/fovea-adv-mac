"""Reassemble a single authenticated ADV display stream. No recording or disk cache."""
import base64
import secrets
import struct
import time

HEADER = struct.Struct("<2sIHHHBBI")
PIXELS = 240 * 135
BOUND = PIXELS + (PIXELS + 127) // 128


def unpack_lcd(encoded, checksum):
    """Mirror.hpp uses bounded literals and runs, with FNV-1a on the raw RGB332 frame."""
    pixels = bytearray()
    i = 0
    while i < len(encoded):
        tag = encoded[i]
        i += 1
        if tag & 128:
            if i == len(encoded):
                return None
            pixels.extend(encoded[i:i+1] * (tag-125))
            i += 1
        else:
            end = i+1+tag
            if end > len(encoded):
                return None
            pixels.extend(encoded[i:end])
            i = end
        if len(pixels) > PIXELS:
            return None
    if len(pixels) != PIXELS:
        return None
    value = 2166136261
    for pixel in pixels:
        value = ((value ^ pixel) * 16777619) & 0xffffffff
    if value == checksum:
        return base64.b64encode(pixels).decode("ascii")


class Screen:
    def __init__(self):
        self.publish = None
        self.token = self.until = 0
        self.wire = None
        self.data = bytearray()
        self.meta = self.latest = None

    def interest(self, publish):
        self.publish = publish
        self.until = time.monotonic()+2.3 if publish else 0
        if not publish:
            self.reset()

    def reset(self):
        self.token = 0
        self.data.clear()
        self.meta = self.latest = None

    def command(self, wire):
        if time.monotonic() >= self.until:
            self.reset()
            if self.wire is None:
                return None
            self.wire = None
        else:
            if self.wire != wire or not self.token:
                self.reset()
                self.token = secrets.randbelow(0xffffffff)+1
            self.wire = wire
        return struct.pack("<BI", 4, self.token)

    def receive(self, raw, wire):
        if (not self.token or wire != self.wire or time.monotonic() >= self.until
                or not HEADER.size < len(raw) <= (464 if wire else 244)):
            return
        magic, token, seq, offset, total, page, pet, checksum = HEADER.unpack_from(raw)
        if (magic != b"\xf5\1" or token != self.token or not 0 < total <= BOUND
                or page in (1, 2, 5, 6) or page > 15 or pet > 12):
            return
        meta = seq, total, page, pet, checksum
        if not offset:
            if self.latest is not None and not 0 < (seq-self.latest) % 65536 < 32768:
                return
            self.meta = meta
            self.data.clear()
        part = raw[HEADER.size:]
        if self.meta != meta or offset != len(self.data) or offset+len(part) > total:
            return
        self.data.extend(part)
        if len(self.data) == total:
            pixels = unpack_lcd(self.data, checksum)
            self.meta = None
            self.data.clear()
            if pixels and self.publish:
                self.latest = seq
                self.publish(dict(route="USB" if wire else "BLE", page=page, pet=pet,
                                  pixels=pixels, sequence=seq))
