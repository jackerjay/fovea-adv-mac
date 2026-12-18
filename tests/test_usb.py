"""Exercise the wired reader with an idle Mac, CDC backpressure and unplug."""
import asyncio
import hmac
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import adv_usb as usb

SESSION = b"s"*32
KEY = b"k"*32


def reply(number=4):
    return usb.packet(KEY, 1, number, bytes(33), b"U4")


class Reader(unittest.IsolatedAsyncioTestCase):
    async def step(self, incoming=b"", gap=1.36, write=None):
        events = []
        def receive(_):
            if isinstance(incoming, OSError):
                raise incoming
            return incoming
        link = usb.Wired(SimpleNamespace(_session=SESSION),
                         lambda data: events.append("ack"), lambda: events.append("lost"))
        link.port = SimpleNamespace(read=receive, write=write or len, close=lambda: None)
        link.online, link.key, link.received, link.sent = True, KEY, 3, 3
        link.ack = link.beat = 41.
        observed = {}

        async def once(_):
            # Stop before the normal cancellation cleanup closes the port.
            observed.update(events=events.copy(), online=link.online, health=link.health.copy())
            raise asyncio.CancelledError()

        with patch.object(usb, "time", SimpleNamespace(monotonic=lambda: 41.+gap)), \
                patch.object(usb.asyncio, "sleep", once):
            with self.assertRaises(asyncio.CancelledError):
                await link.run()
        return SimpleNamespace(**observed)

    async def test_queued_heartbeat_before_timeout(self):
        seen = await self.step(reply())
        self.assertEqual(seen.events, ["ack"])
        self.assertTrue(seen.online)
        self.assertEqual(seen.health["lateReads"], 1)

    async def test_no_heartbeat_replay_or_tamper(self):
        for data in (b"", reply(3), reply()[:-1], reply()[:-1]+bytes([reply()[-1]^1]),
                     usb.packet(KEY, 6, 4, bytes(64), b"U4")):
            with self.subTest(size=len(data)):
                seen = await self.step(data)
                self.assertEqual(seen.events, ["lost"])
                self.assertFalse(seen.online)
                self.assertEqual(seen.health["reason"], "heartbeat")

    async def test_suspended_past_device_lease(self):
        seen = await self.step(reply(), gap=2)
        self.assertEqual(seen.events, ["lost"])
        self.assertEqual(seen.health["reason"], "leaseExpired")

    async def test_new_challenge_does_not_replace_current_session(self):
        nonce = b"z"*16
        new_key = hmac.digest(SESSION, nonce, "sha256")
        hello = usb.packet(new_key, 0, 1, nonce, b"U4")
        seen = await self.step(hello, gap=.4)
        self.assertTrue(seen.online)
        seen = await self.step(hello)
        self.assertEqual(seen.events, ["lost"])
        self.assertEqual(seen.health["reason"], "newChallenge")
        seen = await self.step(hello[:-1]+bytes([hello[-1]^1]))
        self.assertEqual(seen.health["reason"], "heartbeat")

    async def test_port_diagnostics_exclude_exception_and_payload(self):
        for data, write, why in ((OSError("private path"), None, "readError"),
                                 (b"", lambda _: 1, "shortWrite")):
            seen = await self.step(data, gap=.4, write=write)
            self.assertEqual(seen.events, ["lost"])
            self.assertEqual(seen.health["reason"], why)
            self.assertEqual(seen.health["drops"], 1)
            self.assertNotIn("private", str(seen.health))
