import asyncio
import json
import os
from pathlib import Path
import stat
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import adv_service as ipc


class Monitor:
    """No sensors or system Bluetooth permission needed for these tests."""
    def __init__(self, emit):
        self.emit = emit
        self.events = []

    async def run(self):
        self.emit(dict(ipc.empty("online"), choices=[], generation=1, battery=0))
        await asyncio.Event().wait()

    def request(self, command):
        self.events.append(command)
        self.emit(dict(ipc.empty("online"), choices=[], generation=1, battery=42))


class ServiceTests(unittest.IsolatedAsyncioTestCase):
    def setUp(self):
        self.root = Path(self.enterContext(TemporaryDirectory()))
        self.instances = []

    def factory(self, publish):
        monitor = Monitor(publish)
        self.instances.append(monitor)
        return monitor

    async def connect(self):
        reader, writer = await ipc.attach(self.root)
        self.addCleanup(writer.close)
        return reader, writer

    async def read(self, reader):
        while True:
            data = json.loads(await asyncio.wait_for(reader.readline(), 2))
            if data["phase"] != "searching":
                return data

    async def test_lock_and_refresh_are_shared(self):
        async with ipc.owner(self.root, self.factory) as owner:
            self.assertTrue(owner)
            self.assertEqual(stat.S_IMODE((self.root / ipc.SOCKET).stat().st_mode), 0o600)
            async with ipc.owner(self.root, self.factory) as another:
                self.assertFalse(another)
            with self.assertRaisesRegex(RuntimeError, "已有设备服务"):
                await ipc.observe("serve", asyncio.Event(), self.root, self.factory)
            a, sender = await self.connect()
            b, _ = await self.connect()
            for reader in (a, b):
                self.assertEqual((await self.read(reader))["battery"], 0)
            sender.write(b"bind\nselect:DOT-FFFFFF\nflash\nfirmware:inspect\nfirmware:update\n"
                         b"firmware:install\nfirmware:rollback\nfirmware:restore\nrefresh\n")
            await sender.drain()
            for reader in (a, b):
                self.assertEqual((await self.read(reader))["battery"], 42)
            self.assertEqual(len(self.instances), 1)
            self.assertEqual(self.instances[0].events, ["refresh"])
        self.assertFalse((self.root / ipc.SOCKET).exists())
        self.assertEqual(await asyncio.wait_for(a.readline(), 2), b"")

    async def test_no_public_socket_or_symlink(self):
        self.root.chmod(0o755)
        with self.assertRaises(RuntimeError):
            ipc.private_root(self.root)
        self.root.chmod(0o700)
        link = self.root / "alias"
        link.symlink_to(self.root)
        with self.assertRaises(RuntimeError):
            ipc.private_root(link)

    async def test_client_continues_after_short_lived_owner_exits(self):
        stop, joined = asyncio.Event(), asyncio.Event()
        async def client(mode, stopping, directory):
            reader, writer = await ipc.attach(directory)
            try:
                await self.read(reader)
                if joined.is_set():
                    stopping.set()
                    return
                joined.set()
                self.assertEqual(await asyncio.wait_for(reader.readline(), 2), b"")
                raise ipc.Detached()
            finally:
                writer.close()
        with patch.object(ipc, "stream", client), patch("builtins.print"):
            async with ipc.owner(self.root, self.factory):
                task = asyncio.create_task(ipc.observe("app", stop, self.root, self.factory))
                await asyncio.wait_for(joined.wait(), 2)
            await asyncio.wait_for(task, 3)
        self.assertEqual(len(self.instances), 2)
        self.assertFalse(os.path.exists(self.root / ipc.SOCKET))
