#!/usr/bin/env python3
"""Build a local or Developer ID disk image without installing it or writing to the device."""
import argparse
from contextlib import contextmanager
import hashlib
import importlib.metadata as metadata
import json
import os
from pathlib import Path
import platform
import plistlib
import re
import subprocess
import sys
from tempfile import TemporaryDirectory

import build_mac as mac

TARGET = "14.0"
VERSION = f"{mac.APP_VERSION}-{mac.APP_BUILD}"
ICONS = {mac.OUT.name: (144, 213), "Applications": (480, 213)}
DIST = mac.ROOT / "outputs/macos"


def output(*args):
    return subprocess.check_output(args, text=True, timeout=90).strip()


def require(condition, message):
    if not condition:
        raise ValueError(message)


def check_identity(identity, listing):
    accepted = re.findall(r'^\s*\d+\)\s+([0-9A-F]{40})\s+"Developer ID Application: [^"]+"',
                          listing, re.MULTILINE)
    require(identity in accepted, "需要本机有效的 Developer ID Application 证书指纹。")


def notices(work):
    lib = mac.ROOT / "mac"
    require(platform.python_version() == "3.14.11", "请使用发行环境中的 CPython 3.14.11。")
    chunks = ["Fovea ADV · Build and runtime dependencies\nSee ui/ for art and font credits.",
              "Python " + platform.python_version(), (Path(sys.base_prefix) / "lib/python3.14/LICENSE.txt").read_text(),
              "PortAudio", (lib / "licenses/PortAudio.txt").read_text()]
    for line in (lib / "requirements-dist.txt").read_text().splitlines():
        name, version = line.split("==")
        dist = metadata.distribution(name)
        require(dist.version == version, f"需要 {line}")
        chunks.append(line)
        if name == "pyserial":
            chunks.append((lib / "licenses/pyserial.txt").read_text())
            continue
        if name in {"pyobjc-core", "pyobjc-framework-libdispatch"}:
            chunks.append("See the PyObjC MIT license under pyobjc-framework-Cocoa.")
            continue
        files = [f for f in dist.files or [] if f.name.lower().startswith(("license", "copying", "notice"))]
        require(files, f"缺少 {name} 许可")
        chunks.extend(f.read_text(encoding="utf-8") for f in files)
    path = work / "ThirdPartyNotices.txt"
    path.write_text("\n\n".join(chunks))
    return path


def make_app(work, identity):
    app = work / mac.OUT.name
    mac.build(app, target=TARGET, identity=identity, notices=notices(work))
    return app


def check_load_commands(commands, count, app):
    floors = re.findall(r"^\s*minos ([\d.]+)$", commands, re.MULTILINE)
    require(len(floors) == count, "有组件缺少 macOS 部署版本。")
    limit = tuple(map(int, TARGET.split("."))) + (0,)
    for floor in floors:
        require(tuple(map(int, floor.split("."))) <= limit, f"组件要求 macOS {floor}")
    for section in re.split(r"(?=^/)", commands, flags=re.MULTILINE):
        if not section:
            continue
        loader = Path(section.splitlines()[0].removesuffix(":")).parent
        for link in re.findall(r"^\s*(?:name|path) (.+?) \(offset \d+\)$", section, re.MULTILINE):
            if link.startswith("@loader_path/"):
                path = loader / link.removeprefix("@loader_path/")
                require(path.resolve().is_relative_to(app), f"包外加载路径 {link}")
            else:
                require(link.startswith(("/System/Library/", "/usr/lib/", "@rpath/", "@executable_path/"))
                        and ".." not in Path(link).parts, f"包外依赖 {link}")


def binaries(app):
    found = []
    images = {app / "Contents/Resources/firmware" / spec[0] for spec in mac.FILES.values()}
    for f in app.rglob("*"):
        require(f.suffix.lower() not in {".key", ".pem", ".p12", ".mobileprovision", ".db", ".sqlite",
                                         ".sqlite3", ".log", ".wav", ".pcm", ".m4a", ".dll", ".driver"}
                and f.name not in {".env", "hooks.json"}, f"意外文件 {f.name}")
        if f.is_symlink():
            require(not os.path.isabs(os.readlink(f)) and f.resolve(strict=True).is_relative_to(app),
                    "应用包含指向外部的链接")
            continue
        if not f.is_file():
            continue
        if f.suffix == ".bin":
            require(f in images, "包内有未列入清单的镜像")
        with f.open("rb") as fp:
            header = fp.read(8)
        if header[:4] == b"\xcf\xfa\xed\xfe":
            require(header[4:] == b"\x0c\x00\x00\x01", f"不是 arm64 组件 {f.name}")
            found.append(f)
        else:
            require(header[:4] not in (b"\xca\xfe\xba\xbe", b"\xca\xfe\xba\xbf", b"\xce\xfa\xed\xfe")
                    and f.suffix not in {".so", ".dylib"}, f"意外二进制格式 {f.name}")
    return found


def check_app(app, identity):
    contents = app / "Contents"
    res = contents / "Resources"
    info = plistlib.loads((contents / "Info.plist").read_bytes())
    expected = {"CFBundleIdentifier": mac.BUNDLE_ID, "CFBundleShortVersionString": mac.APP_VERSION,
                "CFBundleVersion": mac.APP_BUILD, "LSMinimumSystemVersion": TARGET,
                "CFBundleIconFile": "FoveaADV.icns", "FoveaLocalBuild": identity == "-"}
    require(expected.items() <= info.items(), "应用版本、图标或签名渠道不符")
    for relative in ["FoveaADV.icns", "ui/index.html", "ui/ADV-FONT-LICENSE.txt", "ui/ICON-LICENSE.txt",
                     "ui/ADV-Theme-Credits.md", "ThirdPartyNotices.txt"]:
        require((res / relative).stat().st_size, f"资源为空 {relative}")
    service = res / "FoveaDeviceService/FoveaDeviceService"
    files = binaries(app)
    helpers = [contents / "MacOS" / name for name in ("FoveaADV", "adv-channel", "adv-transcribe")]
    require({*helpers, service}.issubset(files), "主程序或服务缺失")
    check_load_commands(output("otool", "-arch", "arm64", "-l", *files), len(files), app)
    output("codesign", "--verify", "--deep", "--strict", app)
    for code in (service, *helpers):
        output("codesign", "--verify", "--strict", code)
    if identity != "-":
        for code in files:
            output("codesign", "--verify", "--strict", "-R", f'=anchor apple generic and certificate leaf = H"{identity}"', code)
    check = json.loads(output(service, "--self-check"))
    require(check["images"] == len(mac.FILES) and check["portAudio"] > 0 and check["sampleBytes"] == 2,
            "打包后的服务自检失败")
    return {"machO": len(files), "pinnedImages": check["images"]}


@contextmanager
def mount_readonly(image, directory):
    directory.mkdir()
    subprocess.run(["hdiutil", "attach", "-quiet", "-nobrowse", "-readonly", "-noautoopen",
                    "-mountpoint", directory, image], check=True)
    try:
        yield directory
    finally:
        subprocess.run(["hdiutil", "detach", "-quiet", directory], check=True)


def copy_from_image(image, work, *, name=mac.OUT.name, icons=ICONS):
    from ds_store import DSStore
    output("hdiutil", "verify", "-quiet", image)
    output("codesign", "--verify", "--strict", image)
    copy = work / "安装验证 Applications" / name
    copy.parent.mkdir()
    with mount_readonly(image, work / "mounted") as volume:
        require(os.readlink(volume / "Applications") == "/Applications", "安装链接不符")
        require((volume / ".background.tiff").stat().st_size > 0, "缺少安装背景")
        with DSStore.open(str(volume / ".DS_Store"), "r") as layout:
            for item, location in icons.items():
                require(tuple(layout[item]["Iloc"]) == location, "Finder 图标位置不符")
            require(layout["."]["icvp"]["backgroundType"] == 2, "缺少 Finder 背景设置")
        output("codesign", "--verify", "--deep", "--strict", volume / name)
        subprocess.run(["ditto", volume / name, copy], check=True)
    return copy


def package(work, app, identity):
    from dmgbuild import build_dmg
    channel = "local" if identity == "-" else "developer-id"
    result = work / "result"
    result.mkdir()
    dmg = result / f"Fovea-ADV-{VERSION}-arm64-{channel}.dmg"
    build_dmg(str(dmg), "Fovea ADV", settings={
        "files": [str(app)], "symlinks": {"Applications": "/Applications"},
        "icon": str(work / "FoveaADV.icns"), "background": str(work / "Install.png"),
        "window_rect": ((150, 140), (624, 360)), "icon_locations": ICONS,
        # SetFile on the signed bundle invalidates strict verification.
        "icon_size": 106, "text_size": 14,
    })
    mac.sign(dmg, identity, image=True)
    copy = copy_from_image(dmg, work)
    verified = check_app(copy, identity)
    sha = hashlib.sha256(dmg.read_bytes()).hexdigest()
    manifest = {"name": dmg.name, "version": mac.APP_VERSION, "build": mac.APP_BUILD,
                "arch": "arm64", "minimumOS": TARGET, "signing": channel, "notarized": False,
                "bytes": dmg.stat().st_size, "sha256": sha, **verified}
    (result / "SHA256SUMS").write_text(f"{sha}  {dmg.name}\n")
    (result / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--identity", type=str.upper, help="Developer ID Application certificate SHA-1")
    args = parser.parse_args()
    require(sys.platform == "darwin" and platform.machine() == "arm64", "需要 Apple Silicon Mac")
    if args.identity is not None:
        check_identity(args.identity, output("security", "find-identity", "-v", "-p", "codesigning"))
    name = VERSION + ("-developer-id" if args.identity else "-local")
    destination = DIST / name
    require(not os.path.lexists(destination), f"已有构建 {name}，请先留存或移走。")
    mac.catalog(mac.ROOT / "outputs")
    DIST.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(dir=DIST) as directory:
        work = Path(directory)
        app = make_app(work, args.identity or "-")
        result = package(work, app, args.identity or "-")
        result.rename(destination)
    print(destination.relative_to(mac.ROOT))


if __name__ == "__main__":
    main()
