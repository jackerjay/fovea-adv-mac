import asyncio
import tempfile
from pathlib import Path
from types import SimpleNamespace
import unittest

import numpy as np

from adv_history import History


class LocalHistory(unittest.IsolatedAsyncioTestCase):
    async def asyncSetUp(self):
        self.directory = Path(self.enterContext(tempfile.TemporaryDirectory())) / "dictations"
        self.reader = SimpleNamespace(snapshot=dict(name="DOT-TEST", mode=1, binding="local", verified=True,
                                                   voiceReady=True, desk={"mode": 1}),
                                      receipt=b"verified", closed=asyncio.Event(),
                                      client=SimpleNamespace(is_connected=True))
        self.output = "  测试一二三  "
        self.calls = []
        self.store = History(lambda: None, self.directory, self.helper)
        self.addAsyncCleanup(self.store.close)
        await self.store.inspect()

    async def helper(self, locale, data=None):
        if locale == "--list":
            return '["zh_CN","zh_TW"]'
        self.calls.append((locale, len(data)))
        if self.output is None:
            raise OSError()
        return self.output

    def begin(self, sid=1):
        cap = self.store.begin(sid, self.reader, b"verified")
        if cap:
            cap.append(np.zeros(16000, dtype=np.float32))
        return cap

    async def settle(self):
        await asyncio.gather(*self.store.jobs, return_exceptions=True)

    async def test_disabled_model_missing_or_unverified(self):
        self.assertIsNone(self.begin())
        self.assertFalse(self.directory.exists())
        self.store.request("enable:en_US")
        self.assertFalse(self.store.enabled)
        self.store.request("enable:zh_CN")
        self.reader.snapshot["verified"] = False
        self.assertIsNone(self.begin())
        self.reader.snapshot["verified"] = True
        self.reader.receipt = b"other"
        self.assertIsNone(self.begin())
        self.assertFalse(self.calls)

    async def test_once_durable_private_off_still_readable(self):
        h = self.store
        h.request("enable:zh_TW")
        capture = self.begin()
        capture.drained()
        capture.drained()
        self.assertIsNone(self.begin())
        await self.settle()
        self.assertEqual(self.calls, [("zh_TW", 32000)])
        self.assertEqual(h.count, 1)
        self.assertNotIn("测试", str(h.snapshot()))
        self.assertEqual(h.path.stat().st_mode & 0o777, 0o600)
        self.assertEqual(self.directory.stat().st_mode & 0o777, 0o700)
        self.assertEqual(list(self.directory.iterdir()), [h.path])
        restarted = History(lambda: None, self.directory, self.helper)
        self.addAsyncCleanup(restarted.close)
        self.assertTrue(restarted.enabled)
        self.assertEqual(restarted.locale, "zh_TW")
        h.request("off")
        row = h.db.execute("SELECT id,body,device,mode,duration,locale,source FROM entries").fetchone()
        self.assertEqual(row[1:], ("测试一二三", "DOT-TEST", 1, 1000, "zh_TW", "local"))
        h.request("delete:../bad")
        self.assertEqual(h.count, 1)
        h.request("delete:"+row[0])
        self.assertEqual(h.count, 0)
        self.assertFalse(h.db.execute("SELECT 1 FROM entries").fetchone())

    async def test_off_and_on_during_capture(self):
        h = self.store
        h.request("enable:zh_CN")
        capture = self.begin()
        h.request("off")
        self.assertIsNone(capture.pcm)
        h.request("enable:zh_CN")
        capture.drained()
        self.assertFalse(h.jobs)
        self.assertFalse(self.calls)

    async def test_clear_and_disable_revoke_even_late_results(self):
        h = self.store
        h.request("enable:zh_CN")
        self.begin().drained()
        await self.settle()
        self.assertEqual(h.count, 1)
        for sid, command in enumerate(("off", "clear:"+h.revision), 2):
            started = asyncio.Event()
            async def late(locale, pcm):
                started.set()
                try:
                    await asyncio.sleep(10)
                except asyncio.CancelledError:
                    return "迟到"
            h.helper = late
            self.begin(sid).drained()
            await asyncio.wait_for(started.wait(), 2)
            h.request(command)
            if command == "off":
                h.request("enable:zh_CN")
            await self.settle()
            self.assertEqual(h.count, int(command == "off"))
        self.assertEqual(h.db.execute("SELECT count(*) FROM entries").fetchone()[0], 0)

    async def test_empty_error_and_disconnect(self):
        h = self.store
        h.request("enable:zh_CN")
        for sid, output in enumerate(("", "   ", None), 1):
            self.output = output
            self.begin(sid).drained()
            await self.settle()
        self.assertEqual(h.error, "recognition")
        self.output = "stale"
        self.begin(4).drained()
        self.reader.closed.set()
        await self.settle()
        self.assertEqual(h.count, 0)
        self.assertEqual(len(self.calls), 3)

    async def test_no_storage_on_unsafe_path(self):
        self.directory.symlink_to(self.directory.parent)
        self.store.request("enable:zh_CN")
        self.assertFalse(self.store.enabled)
        self.assertEqual(self.store.error, "storage")
        self.assertFalse((self.directory.parent / "history.sqlite3").exists())
