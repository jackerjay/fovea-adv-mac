"""Minimal Codex adapter. No stdout, file history, arguments, commands or prompts."""
import json
import os
from pathlib import Path
import re
import socket
import sys

HOME = Path.home()
BASE = HOME / "Library/Application Support/com.fovea.adv"
CACHE = HOME / "Library/Caches/com.fovea.adv"
EVENTS = {"UserPromptSubmit": 1, "PreToolUse": 1, "PermissionRequest": 2,
          "PostToolUse": 1, "Interrupt": 3, "Stop": 4}
TOOLS = ("Shell", "Read", "Edit", "Search", "Web", "Agent", "Tool", "")


def category(name):
    name = str(name).lower()
    for tag, aliases in (("Shell", ("bash", "shell", "exec_command")), ("Read", ("read", "view")),
                         ("Edit", ("edit", "patch", "write_file")), ("Search", ("search", "grep")),
                         ("Web", ("browser", "web")), ("Agent", ("agent",))):
        if any(a in name for a in aliases):
            return tag
    return "Tool" if name else ""


def clean(text):
    if not isinstance(text, str):
        return ""
    line = " ".join(text.split())[:96]
    if re.search(r"(password|secret|bearer|token|api.key|sk-|/Users/|https?://|密码|密钥)", line, re.I):
        return ""
    return "".join(c for c in line if c.isprintable())[:64]


def event(item, excerpts):
    name = item.get("hook_event_name")
    state = EVENTS.get(name)
    if not state:
        return
    result = item.get("tool_response")
    if name == "PostToolUse" and isinstance(result, dict) and (
            result.get("success") is False or result.get("is_error") is True or result.get("isError") is True):
        state = 5
    return dict(source=1, state=state, tool=category(item.get("tool_name", "")),
                text=clean(item.get("last_assistant_message")) if excerpts and name == "Stop" else "")


def main():
    try:
        if CACHE.lstat().st_uid != os.getuid() or CACHE.lstat().st_mode & 0o077:
            return
        with socket.socket(socket.AF_UNIX) as s:
            s.settimeout(.18)
            s.connect(str(CACHE / "observer.sock"))
            raw = sys.stdin.buffer.read(1024*1024+1)
            if len(raw) > 1024*1024:
                return
            e = event(json.loads(raw), (BASE / "excerpts").is_file())
            if e:
                s.sendall(b"event:" + json.dumps(e).encode("ascii") + b"\n")
                # Give the service time to consume the command before it closes the subscriber.
                s.recv(32)
    except Exception:
        pass


if __name__ == "__main__":
    main()
