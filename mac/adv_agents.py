"""Reversible, per-user installation and volatile local feed."""
import copy
import json
import os
from pathlib import Path
import shlex
import sys
import tempfile
import time

from adv_audio import private_root
from adv_hooks import BASE, EVENTS, TOOLS, clean


def atomic(path, data):
    f, name = tempfile.mkstemp(dir=path.parent)
    try:
        with os.fdopen(f, "wb") as dst:
            dst.write(data)
            dst.flush()
            os.fsync(dst.fileno())
        os.replace(name, path)
    finally:
        Path(name).unlink(missing_ok=True)


class Agents:
    def __init__(self, base=BASE, codex=None):
        self.base = base
        self.script = base / "codex.py"
        self.excerpts = base / "excerpts"
        home = Path(os.environ.get("CODEX_HOME") or Path.home()/".codex")
        self.path = (codex or home) / "hooks.json"
        self.group = {"hooks": [{"type": "command", "command": "/usr/bin/python3 -I " + shlex.quote(str(self.script)),
                                 "timeout": 2, "async": True}]}
        self.recent = []
        self.error = False
        self.installed = False
        self.check()

    def config(self):
        if self.path.is_symlink():
            raise ValueError()
        raw = self.path.read_bytes() if self.path.exists() else b'{"hooks":{}}'
        obj = json.loads(raw)
        hooks = obj.setdefault("hooks", {})
        if not isinstance(hooks, dict) or any(not isinstance(hooks.get(k, []), list) for k in EVENTS):
            raise ValueError()
        return raw, obj

    def check(self):
        try:
            _, obj = self.config()
            self.installed = self.script.is_file() and all(
                self.group in obj["hooks"].get(k, []) for k in EVENTS)
            self.error = False
        except Exception:
            self.error, self.installed = True, False

    def install(self, enable):
        private_root(self.base)
        raw, obj = self.config()
        old = copy.deepcopy(obj)
        if enable:
            source = Path(__file__).with_name("adv_hooks.py")
            if getattr(sys, "frozen", False):
                source = Path(sys._MEIPASS) / "adapter/adv_hooks.py"
            atomic(self.script, source.read_bytes())
        for kind in EVENTS:
            groups = obj["hooks"].get(kind, [])
            if enable and self.group not in groups:
                obj["hooks"].setdefault(kind, []).append(self.group)
            if not enable and self.group in groups:
                groups.remove(self.group)
                if not groups:
                    del obj["hooks"][kind]
        if old != obj:
            self.path.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
            data = (json.dumps(obj, ensure_ascii=False, indent=2)+"\n").encode()
            atomic(self.base / f"hooks-{time.time_ns()}.backup", raw)
            if self.config()[0] != raw:
                raise RuntimeError("Concurrent edit")
            atomic(self.path, data)
            if self.config()[1] != obj:
                raise RuntimeError("Update not confirmed")
        if not enable:
            self.excerpts.unlink(missing_ok=True)
            self.script.unlink(missing_ok=True)
        self.check()
        if self.installed != enable:
            raise RuntimeError("Adapter mismatch")

    def snapshot(self):
        return dict(installed=self.installed, error=self.error, excerpts=self.excerpts.is_file(),
                    feed=self.recent.copy())

    def request(self, action):
        try:
            if action in ("install", "remove"):
                self.install(action == "install")
            if action == "excerpts" and self.installed:
                atomic(self.excerpts, b"")
            if action in ("private", "remove"):
                self.excerpts.unlink(missing_ok=True)
            if action in ("clear", "remove", "private"):
                self.recent.clear()
                return dict(source=0, state=0)
            self.check()
        except Exception:
            self.error = True

    def receive(self, payload):
        if not self.installed:
            return
        try:
            msg = json.loads(payload)
            if not isinstance(msg, dict) or msg.get("source") != 1 or type(msg.get("state")) is not int:
                return
            if msg["state"] not in range(1,6) or msg.get("tool") not in TOOLS:
                return
            item = dict(source=1, tool=msg["tool"], state=msg["state"], at=time.time(),
                        text=clean(msg.get("text")) if msg["state"]==4 and self.excerpts.is_file() else "")
            if self.recent and item["state"]==1 and self.recent[0]["state"]==1 and self.recent[0]["tool"]==item["tool"]:
                self.recent.pop(0)
            self.recent = [item] + self.recent[:11]
            return item
        except (ValueError, TypeError):
            return
