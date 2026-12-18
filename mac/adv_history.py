"""Opt-in transcription for completed ADV utterances. Never publish text on the status bus."""
import asyncio
from collections import deque
import hmac
import json
import re
import os
from pathlib import Path
import secrets
import sqlite3
import stat
import time
import weakref

from adv_audio import channel_tool, private_root

ROOT = Path.home() / "Library/Application Support/com.fovea.adv/Dictation"
LOCALES = ("zh_CN", "zh_TW", "en_US", "en_GB")
MAX_BYTES = 300 * 16000 * 2


async def run_helper(option, data=b""):
    proc = await asyncio.create_subprocess_exec(
        channel_tool().with_name("adv-transcribe"), option,
        stdin=asyncio.subprocess.PIPE, stdout=asyncio.subprocess.PIPE, stderr=asyncio.subprocess.DEVNULL)
    try:
        output, _ = await asyncio.wait_for(proc.communicate(data), 60 if data else 10)
        if proc.returncode:
            raise RuntimeError("recognition unavailable")
        return output.decode("utf-8").strip()
    finally:
        if proc.returncode is None:
            try:
                proc.kill()
            except ProcessLookupError:
                pass
            await proc.wait()


class Capture:
    """Scoped to one verified BEGIN and one uninterrupted consent period."""
    def __init__(self, owner, reader, receipt):
        self.owner, self.reader, self.receipt = owner, reader, receipt
        self.epoch = owner.epoch
        self.pcm = bytearray()
        self.device = reader.snapshot.get("name") or "ADV"
        self.mode = (reader.snapshot.get("desk") or {}).get("mode")
        self.locale = owner.locale

    def valid(self):
        s = self.reader.snapshot
        return (self.owner.enabled and self.epoch == self.owner.epoch
                and not self.reader.closed.is_set() and self.reader.client.is_connected
                and s.get("binding") == "local" and s.get("verified") and s.get("voiceReady")
                and hmac.compare_digest(self.reader.receipt or b"", self.receipt))

    def append(self, pcm):
        if self.pcm is None:
            return
        if not self.valid() or len(self.pcm) + len(pcm)*2 > MAX_BYTES:
            self.pcm = None
            self.owner.problem("skipped")
            return
        try:
            self.pcm.extend((pcm * 32768).clip(-32768, 32767).astype("<i2").tobytes())
        except (MemoryError, ValueError, ArithmeticError):
            # The real-time audio pipeline must survive a failed optional copy.
            self.pcm = None
            self.owner.problem("skipped")

    def drained(self):
        # A duplicate ACK, disabled session or late callback cannot start another job.
        pcm, self.pcm = self.pcm, None
        if not pcm or not self.valid():
            return
        owner = self.owner
        if len(owner.jobs) >= 3:
            owner.problem("skipped")
            return
        task = asyncio.create_task(owner.finish(self, pcm, time.time()))
        owner.jobs.add(task)
        task.add_done_callback(owner.completed)
        owner.notify()


class History:
    def __init__(self, notify, directory=ROOT, helper=run_helper):
        self.directory = directory
        self.path = directory / "history.sqlite3"
        self.notify, self.helper = notify, helper
        self.enabled, self.locale, self.locales = False, "", []
        self.db = self.error = self.probe = None
        self.epoch = self.count = 0
        self.revision = secrets.token_hex(8)
        self.jobs, self.captures = set(), weakref.WeakSet()
        self.recent = deque(maxlen=256)
        try:
            if self.path.exists():
                self.open()
                row = self.db.execute("SELECT enabled,locale FROM settings WHERE id=1").fetchone()
                if row and row[1] in LOCALES:
                    self.enabled, self.locale = row[0] == 1, row[1]
        except (OSError, RuntimeError, sqlite3.Error):
            self.error = "storage"

    def open(self):
        if self.db is not None:
            return
        private_root(self.directory)
        fd = os.open(self.path, os.O_RDWR | os.O_CREAT | os.O_NOFOLLOW, 0o600)
        try:
            st = os.fstat(fd)
            if not stat.S_ISREG(st.st_mode) or st.st_uid != os.getuid() or st.st_mode & 0o077:
                raise RuntimeError("unsafe database")
        finally:
            os.close(fd)
        db = sqlite3.connect(self.path, timeout=0.05)
        try:
            db.executescript("""
                PRAGMA secure_delete=ON;
                CREATE TABLE IF NOT EXISTS settings(id INTEGER PRIMARY KEY,enabled INTEGER,locale TEXT);
                CREATE TABLE IF NOT EXISTS entries(
                    id TEXT PRIMARY KEY, completed REAL, duration INTEGER, device TEXT,
                    mode INTEGER, locale TEXT, source TEXT, body TEXT);
                CREATE INDEX IF NOT EXISTS latest ON entries(completed DESC);
            """)
            self.count = db.execute("SELECT count(*) FROM entries").fetchone()[0]
        except Exception:
            db.close()
            raise
        self.db = db

    def check(self):
        if not self.probe or self.probe.done():
            self.probe = asyncio.create_task(self.inspect())

    async def inspect(self):
        try:
            installed = json.loads(await self.helper("--list"))
            self.locales = [key for key in LOCALES if key in installed]
            if not self.locale and self.locales:
                self.locale = self.locales[0]
        except Exception:
            self.locales = []
        self.notify()

    def snapshot(self):
        return dict(enabled=self.enabled, locale=self.locale, locales=self.locales,
                    count=self.count, pending=len(self.jobs), revision=self.revision, error=self.error)

    def problem(self, error):
        self.error = error
        self.notify()

    def invalidate(self):
        self.epoch += 1
        for capture in self.captures:
            capture.pcm = None
        for task in self.jobs:
            task.cancel()

    def request(self, command):
        action, _, value = command.partition(":")
        try:
            if command == "check":
                self.check()
                return
            if command == "off" or (action == "enable" and value in self.locales):
                if command == "off" and not self.enabled:
                    return
                self.invalidate()
                self.enabled = False
                self.open()
                locale = value or self.locale
                with self.db:
                    self.db.execute("INSERT OR REPLACE INTO settings VALUES(1,?,?)",
                                    (action == "enable", locale))
                self.enabled, self.locale = action == "enable", locale
            elif command == "clear:" + self.revision and self.db:
                self.invalidate()
                with self.db:
                    self.db.execute("DELETE FROM entries")
                self.count = 0
                self.revision = secrets.token_hex(8)
            elif action == "delete" and self.db and re.fullmatch(r"[a-f0-9]{32}", value):
                with self.db:
                    n = self.db.execute("DELETE FROM entries WHERE id=?", (value,)).rowcount
                self.count -= n
                self.revision = secrets.token_hex(8)
            else:
                return
            self.error = None
        except (OSError, RuntimeError, sqlite3.Error):
            self.error = "storage"
        self.notify()

    def begin(self, sid, reader, receipt):
        if not self.enabled or self.locale not in self.locales or not receipt:
            return None
        capture = Capture(self, reader, receipt)
        if not capture.valid() or (receipt, sid) in self.recent:
            return None
        self.recent.append((receipt, sid))
        self.captures.add(capture)
        return capture

    async def finish(self, capture, pcm, completed):
        try:
            if not capture.valid():
                return
            body = (await self.helper(capture.locale, pcm)).strip()
            if not capture.valid():
                return
            if not body:
                self.error = "empty"
                return
            with self.db:
                self.db.execute("INSERT INTO entries VALUES(?,?,?,?,?,?,?,?)",
                                (secrets.token_hex(16), completed, len(pcm)//32, capture.device,
                                 capture.mode, capture.locale, "local", body))
            self.count += 1
            self.revision = secrets.token_hex(8)
            self.error = None
        except sqlite3.Error:
            self.error = "storage"
        except Exception:
            self.error = "recognition"

    def completed(self, task):
        self.jobs.discard(task)
        self.notify()

    async def close(self):
        self.invalidate()
        tasks = list(self.jobs)
        if self.probe:
            self.probe.cancel()
            tasks.append(self.probe)
        await asyncio.gather(*tasks, return_exceptions=True)
        if self.db:
            self.db.close()
