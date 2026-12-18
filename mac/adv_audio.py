"""Core Audio preflight and a per-user lease shared with the original CLI."""
import contextlib
import fcntl
import os
from pathlib import Path
import stat
import subprocess
import sys

ROOT = Path.home() / "Library" / "Caches" / "com.fovea.adv"


def private_root(directory):
    directory.mkdir(mode=0o700, parents=True, exist_ok=True)
    meta = directory.lstat()
    if not stat.S_ISDIR(meta.st_mode) or meta.st_uid != os.getuid() or meta.st_mode & 0o077:
        raise RuntimeError("Fovea ADV 运行目录必须是当前账户的私有目录。")


class VoiceBusy(RuntimeError):
    pass


@contextlib.contextmanager
def voice_lease(directory=ROOT):
    private_root(directory)
    fd = os.open(directory / "voice.lock", os.O_RDWR | os.O_CREAT | os.O_NOFOLLOW, 0o600)
    try:
        try:
            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            raise VoiceBusy("已有语音桥在运行，请先暂停它。") from None
        yield
    finally:
        os.close(fd)


def channel_tool():
    if getattr(sys, "frozen", False):
        return Path(sys.executable).parents[2] / "MacOS/adv-channel"
    return Path(__file__).resolve().parents[1] / ".build/adv-channel"


def inspect_audio():
    try:
        raw = subprocess.check_output([channel_tool(), "inspect"], timeout=4,
                                      stderr=subprocess.DEVNULL, text=True).strip()
    except (OSError, subprocess.SubprocessError):
        return "unavailable"
    return raw if raw in ("ready", "missingDriver", "missingChannel", "conflict") else "unavailable"
