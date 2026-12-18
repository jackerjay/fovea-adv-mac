#!/usr/bin/env python3
"""Build a self-contained Fovea ADV app with the current Mac architecture."""
import importlib.metadata
from pathlib import Path
import plistlib
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "mac"))
from adv_firmware import FILES, VERSION, RELEASE_KEY, catalog
APP = ROOT / "mac/app"
PROTO = ROOT / "prototype"
OUT = ROOT / "outputs/Fovea ADV.app"
BUNDLE_ID = "com.fovea.adv"
APP_VERSION = "0.4.5"
APP_BUILD = "20"


def build_ui(ui):
    if __package__:
        from .build_ui import build_ui as assemble
    else:
        from build_ui import build_ui as assemble
    assemble(ui, VERSION, APP_VERSION, APP_BUILD)


def build_firmware(resources):
    inputs = ROOT / "outputs"
    if not all((inputs / name).is_file() for name, _, _ in FILES.values()):
        print("缺少完整的发行镜像，跳过固件打包。应用将禁用写入。")
        return
    target = resources / "firmware"
    for key, blob in catalog(inputs).items():
        dest = target / FILES[key][0]
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_bytes(blob)
    catalog(target)


def build_service(resources, work, identity="-"):
    # Keep the Python runtime and BLE dependencies in the signed bundle. Launching
    # the project's venv from Finder would require access to the Documents folder.
    subprocess.run([
        sys.executable, "-m", "PyInstaller", "--noconfirm", "--onedir", "--log-level", "WARN",
        *([] if identity == "-" else ["--codesign-identity", identity]),
        "--distpath", resources, "--workpath", work, "--specpath", work,
        "--name", "FoveaDeviceService", "--collect-submodules", "bleak.backends.corebluetooth",
        "--collect-data", "esptool", "--collect-submodules", "esptool.targets",
        "--hidden-import", "serial.tools.list_ports_osx",
        "--add-data", str(ROOT / "mac/adv_hooks.py") + ":adapter",
        ROOT / "mac/adv_service.py",
    ], check=True)
    binaries = resources / "FoveaDeviceService/_internal/_sounddevice_data/portaudio-binaries"
    if not (binaries / "libportaudio.dylib").is_file():
        raise RuntimeError("缺少 Core Audio 所需的 PortAudio 动态库。")
    for windows_binary in binaries.glob("*.dll"):
        windows_binary.unlink()


def sign(path, identity, *, image=False):
    options = [] if image else ["--options", "runtime"]
    if identity != "-":
        options.append("--timestamp")
    subprocess.run(["codesign", "--force", "--sign", identity, *options, path], check=True)


def build_artwork(work, target=None, identity="-"):
    """Generate the same macOS icon for development builds and the drag-install image."""
    args = ["xcrun", "swift", ROOT / "scripts/MacInstaller.swift", work, PROTO / "brand"]
    if target:
        label = "本地测试" if identity == "-" else "Developer ID"
        args.extend([f"{APP_VERSION} ({APP_BUILD})   ·   {label}", target])
    subprocess.run(args, check=True)
    icon = work / "FoveaADV.icns"
    subprocess.run(["iconutil", "-c", "icns", work / "FoveaADV.iconset", "-o", icon], check=True)
    return icon


def build(bundle, *, target=None, identity="-", notices=None):
    contents = bundle / "Contents"
    exe = contents / "MacOS/FoveaADV"
    resources = contents / "Resources"
    exe.parent.mkdir(parents=True)
    resources.mkdir()
    artwork = build_artwork(bundle.parent, target, identity)
    shutil.copyfile(artwork, resources / artwork.name)
    build_ui(resources / "ui")
    build_firmware(resources)
    (resources / "release.der").write_bytes(RELEASE_KEY)
    build_service(resources, bundle.parent / "work", identity)
    if notices:
        shutil.copyfile(notices, resources / "ThirdPartyNotices.txt")
    description = "连接 Cardputer ADV，读取键盘与电量状态，并在启用语音后接收按键触发的音频。"
    info = dict(CFBundleIdentifier=BUNDLE_ID, CFBundleName="Fovea ADV", CFBundleDisplayName="Fovea ADV",
                CFBundleExecutable=exe.name, CFBundlePackageType="APPL", CFBundleVersion=APP_BUILD,
                CFBundleIconFile=artwork.name,
                CFBundleShortVersionString=APP_VERSION, NSBluetoothAlwaysUsageDescription=description,
                NSHighResolutionCapable=True,
                NSBluetoothPeripheralUsageDescription=description,
                FoveaLocalBuild=identity == "-")
    compiler_target = []
    if target:
        compiler_target = ["-target", "arm64-apple-macosx" + target]
        info["LSMinimumSystemVersion"] = target
    (contents / "Info.plist").write_bytes(plistlib.dumps(info))
    helper = exe.parent / "adv-channel"
    subprocess.run(["xcrun", "clang", *compiler_target, "-O2", "-fobjc-arc", "-framework", "Foundation", "-framework",
                    "CoreAudio", ROOT / "mac/adv_channel.m", "-o", helper], check=True)
    sign(helper, identity)
    speech = exe.parent / "adv-transcribe"
    subprocess.run(["xcrun", "swiftc", *compiler_target, "-swift-version", "5", "-O", "-parse-as-library",
                    "-framework", "Speech", "-framework", "AVFoundation",
                    APP / "Transcribe.swift", "-o", speech], check=True)
    sign(speech, identity)
    subprocess.run(["xcrun", "swiftc", *compiler_target, "-swift-version", "5", "-O", "-framework", "AppKit",
                    "-framework", "WebKit", APP / "Firmware.swift", APP / "UpdatePackage.swift", APP / "History.swift",
                    APP / "TrayState.swift", APP / "MenuBar.swift", APP / "FirmwareChannel.swift", APP / "UpdateSession.swift",
                    APP / "main.swift", "-o", exe], check=True)
    sign(bundle, identity)
    subprocess.run(["codesign", "--verify", "--deep", "--strict", bundle], check=True)


def main():
    for dependency in ("bleak", "pyinstaller", "numpy", "sounddevice", "esptool"):
        try:
            importlib.metadata.version(dependency)
        except importlib.metadata.PackageNotFoundError:
            raise SystemExit("请先在独立虚拟环境安装 mac/requirements-app.txt。") from None
    OUT.parent.mkdir(exist_ok=True)
    if OUT.exists():
        info = plistlib.loads((OUT / "Contents/Info.plist").read_bytes())
        if OUT.is_symlink() or info.get("CFBundleIdentifier") != BUNDLE_ID or not info.get("FoveaLocalBuild"):
            raise SystemExit("请先移走输出目录中的同名应用。")
    with TemporaryDirectory(dir=OUT.parent) as temp:
        bundle = Path(temp) / OUT.name
        build(bundle)
        old = Path(temp) / "previous.app"
        if OUT.exists():
            OUT.rename(old)
        try:
            bundle.rename(OUT)
        except OSError:
            if old.exists():
                old.rename(OUT)
            raise
    print(OUT.relative_to(ROOT))


if __name__ == "__main__":
    if sys.argv[1:] == ["--candidate"]:
        OUT = OUT.parent / "next" / OUT.name
    elif sys.argv[1:]:
        raise SystemExit("usage: build_mac.py [--candidate]")
    main()
