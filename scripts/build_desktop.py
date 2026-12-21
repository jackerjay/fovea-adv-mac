#!/usr/bin/env python3
"""Isolated, offline macOS preview. Never install, stop or start the device service."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import plistlib
import re
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory

from build_ui import ROOT, build_ui
from desktop_notices import notices
import desktop_recovery

DESKTOP = ROOT / "desktop"
STAGE = ROOT / ".build/desktop"
CONFIG = json.loads((DESKTOP / "tauri.conf.json").read_text())
BUILD = "54"


def prepare():
    STAGE.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(dir=STAGE) as tmp:
        ui = Path(tmp) / "ui"
        build_ui(ui, desktop_recovery.CATALOG['version'], CONFIG['version'], BUILD)
        index = ui / "index.html"
        html = index.read_text()
        # Tauri injects the packaged CSP, including its own local IPC scheme.
        html, count = re.subn(r'<meta http-equiv="Content-Security-Policy" [^>]+>', '', html)
        token = '<script src="live.js" defer></script>'
        if count != 1 or html.count(token) != 1 or not CONFIG["app"]["security"]["csp"]:
            raise ValueError("Unexpected CSP or entry point")
        index.write_text(html.replace(token, '<script src="host.js" defer></script>\n' + token))
        shutil.copyfile(DESKTOP / "ui/host.js", ui / "host.js")
        final = STAGE / "ui"
        if final.exists():
            if sorted(p.name for p in ui.iterdir()) == sorted(p.name for p in final.iterdir()) and all(
                    p.read_bytes() == (final / p.name).read_bytes() for p in ui.iterdir()):
                return
            final.rename(Path(tmp) / "previous")
        ui.rename(final)


def run(*args, **kw):
    subprocess.run(args, cwd=ROOT, check=True, **kw)


def package(debug, *, without_recovery=False):
    mode = "debug" if debug else "release"
    profile = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / ".build/cargo")) / mode
    run("cargo", "build", "--locked", "--offline", "-p", "fovea-adv-desktop",
        "-p", "fovea-adv-service", "-j", "4",
        *([] if debug else ["--release"]))
    appname = CONFIG["productName"]
    version = CONFIG["version"]
    destination = STAGE / mode if debug else ROOT / "outputs/macos" / f"{version}-{BUILD}-preview"
    if without_recovery:
        destination = destination.with_name(destination.name + "-standard")
    destination.mkdir(parents=True, exist_ok=True)
    final = destination / (appname + ".app")
    if CONFIG["identifier"] != "com.fovea.adv.preview" or final.is_symlink():
        raise ValueError("Expected an isolated preview bundle")
    if final.exists() and plistlib.loads((final / "Contents/Info.plist").read_bytes())["CFBundleIdentifier"] != CONFIG["identifier"]:
        raise ValueError("Refusing to replace another application")
    with TemporaryDirectory(dir=destination) as tmp:
        app = Path(tmp) / final.name
        contents = app / "Contents"
        exe = contents / "MacOS/FoveaADV"
        service = contents / "MacOS/FoveaService"
        speech = contents / "MacOS/FoveaSpeech"
        res = contents / "Resources"
        for folder in [exe.parent, res / "ui"]:
            folder.mkdir(parents=True)
        shutil.copy2(profile / "fovea-adv-desktop", exe)
        shutil.copy2(profile / "fovea-adv-service", service)
        arch = subprocess.check_output(["lipo", "-archs", service], text=True).strip()
        if arch not in {"arm64", "x86_64"}:
            raise ValueError("Unknown speech helper architecture")
        notices(res, arch, STAGE / "ui")
        if not without_recovery:
            desktop_recovery.prepare(res / "recovery", required=not debug)
        run("xcrun", "swiftc", "-parse-as-library", "-O", "-target", f"{arch}-apple-macosx14.0",
            ROOT / "mac/app/Transcribe.swift", "-o", speech)
        if not debug:
            run("xcrun", "strip", "-x", exe)
            run("xcrun", "strip", "-x", service)
            run("xcrun", "strip", "-x", speech)
        for name in ["fovea.png", "fovea-wordmark.png", "mac.css"]:
            shutil.copyfile(STAGE / "ui" / name, res / "ui" / name)
        shutil.copyfile(DESKTOP / "icons/FoveaADV.icns", res / "FoveaADV.icns")
        shutil.copyfile(ROOT / "core/src/release.der", res / "release.der")
        info = dict(CFBundleIdentifier=CONFIG["identifier"], CFBundleName=appname,
                    CFBundleDevelopmentRegion="en", CFBundleLocalizations=["zh-Hans", "en"],
                    CFBundleDisplayName=appname, CFBundlePackageType="APPL", CFBundleExecutable=exe.name,
                    CFBundleShortVersionString=version, CFBundleVersion=BUILD, CFBundleIconFile="FoveaADV.icns",
                    NSHighResolutionCapable=True, LSMinimumSystemVersion="14.0", NSPrincipalClass="NSApplication",
                    NSLocalNetworkUsageDescription="仅在选择 Wi-Fi 连接时，通过局域网与已匹配的 ADV 加密传输 SD 卡文件。",
                    NSSpeechRecognitionUsageDescription="仅在你开启听写记录后，用已安装的 Mac 语音模型转写 ADV 的语音。",
                    NSBluetoothAlwaysUsageDescription="仅在手动启动设备服务后，连接已匹配的 Cardputer ADV，接收语音和状态。")
        (contents / "Info.plist").write_bytes(plistlib.dumps(info))
        run("codesign", "--force", "--sign", "-", "--identifier", CONFIG["identifier"] + ".service",
            "--options", "runtime", "--timestamp=none", service)
        run("codesign", "--force", "--sign", "-", "--identifier", CONFIG["identifier"] + ".speech",
            "--options", "runtime", "--timestamp=none", speech)
        run("codesign", "--force", "--sign", "-", "--options", "runtime", "--timestamp=none", app)
        run("codesign", "--verify", "--deep", "--strict", app)
        old = Path(tmp) / "previous.app"
        if final.exists():
            final.rename(old)
        try:
            app.rename(final)
        except OSError:
            if old.exists():
                old.rename(final)
            raise
    print(final.relative_to(ROOT), flush=True)
    return final / "Contents/MacOS/FoveaADV"


def verify(binary, args):
    resources = binary.parents[1] / "Resources/recovery"
    if getattr(args, "without_recovery", False):
        if resources.is_symlink() or resources.exists():
            raise ValueError("Unexpected recovery payload in standard package")
    elif resources.exists() or not getattr(args, "debug", False):
        desktop_recovery.validate(resources)
        run(binary, "--verify-recovery", timeout=10)
    if args.verify_isolated:
        run(binary, "--verify-service", timeout=30)
        run("cargo", "test", "--locked", "--offline", "-p", "fovea-adv-service",
            "isolated_webview", "--", "--ignored", "--nocapture",
            env=dict(os.environ, FOVEA_AUDIT_APP=str(binary)))
    if args.verify_live:
        run(binary.with_name("FoveaService"), "--check", timeout=10)
        run(binary, "--verify-live", timeout=23)


def archive(binary, args, *, signer=None):
    app = binary.parents[2]
    arch = subprocess.check_output(["lipo", "-archs", binary], text=True).strip()
    if arch not in {"arm64", "x86_64"}:
        raise ValueError("Unknown preview architecture")
    channel = 'preview-developer-id' if signer and not signer.local else 'preview'
    if getattr(args, 'without_recovery', False):
        channel += '-standard'
    name = f"Fovea-ADV-{CONFIG['version']}-{BUILD}-{channel}-{arch}.zip"
    with TemporaryDirectory(dir=app.parent) as tmp:
        zipfile = Path(tmp) / name
        run("ditto", "-c", "-k", "--keepParent", app, zipfile)
        run("ditto", "-x", "-k", zipfile, Path(tmp) / "extract")
        restored = Path(tmp) / "extract" / app.name
        run("codesign", "--verify", "--strict", "--deep", restored)
        if signer:
            signer.verify_app(restored)
        for fname in ("FoveaADV", "FoveaService", "FoveaSpeech"):
            exe = restored / "Contents/MacOS" / fname
            run("codesign", "--verify", "--strict", exe)
            if exe.read_bytes() != binary.with_name(fname).read_bytes():
                raise ValueError("Archive executable changed")
            if b"python" in subprocess.check_output(["otool", "-L", exe]).lower():
                raise ValueError("Unexpected Python dependency")
        verify(restored / "Contents/MacOS/FoveaADV", args)
        digest = hashlib.sha256(zipfile.read_bytes()).hexdigest()
        checksum = Path(tmp) / (name + ".sha256")
        checksum.write_text(f"{digest}  {name}\n")
        zipfile.replace(app.parent / name)
        checksum.replace(app.parent / checksum.name)
        print(name, digest)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--assets-only", action="store_true")
    parser.add_argument("--debug", action="store_true")
    parser.add_argument("--without-recovery", action="store_true", help="standard package for devices already running Fovea ADV")
    parser.add_argument("--archive", action="store_true", help="zip, extract and revalidate the release build")
    parser.add_argument("--verify-isolated", action="store_true", help="hidden webview with a synthetic Rust peer in a disposable home")
    parser.add_argument("--verify-live", action="store_true", help="hidden read-only audit of an existing paired service")
    args = parser.parse_args()
    os.chdir(ROOT)
    prepare()
    if args.assets_only:
        sys.exit(0)
    if args.archive and args.debug:
        parser.error("Use --archive only for release builds")
    binary = package(args.debug, without_recovery=args.without_recovery)
    verify(binary, args)
    if args.archive:
        archive(binary, args)
