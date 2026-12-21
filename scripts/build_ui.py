"""Assemble the same offline production UI for Tauri and the 0.4.x host."""
import json
from pathlib import Path
import re
import shutil
import sys

ROOT = Path(__file__).resolve().parents[1]
APP = ROOT / "mac/app"
PROTO = ROOT / "prototype"


def build_ui(ui, version, app_version, app_build):
    """Share offline drawing code and media, keeping the demo's device model out of the app."""
    ui.mkdir()
    for source in (ROOT / "themes/mac.css", PROTO / "mac-history.css", APP / "live.css", APP / "screen.css", APP / "map.css",
                   PROTO / "mac-picker.js", PROTO / "mac-picker.css", PROTO / "references/05.webp", PROTO / "references/11.webp",
                   PROTO / "references/02.webp", PROTO / "references/06.webp",
                   PROTO / "brand/fovea.png", PROTO / "brand/fovea-wordmark.png"):
        shutil.copyfile(source, ui / source.name)
    shutil.copyfile(ROOT / "desktop/icons/icon.png", ui / "app-icon.png")
    demo = (PROTO / "mac-demo.html").read_text()
    style = demo.split("<style>", 1)[1].split("</style>", 1)[0]

    def section(start, end):
        pos = style.index(start)
        return style[pos:style.index(end, pos)]

    shared = (section("*{box-sizing", ".wallpaper{") + section("#window{", ".section{")
              + section(".mapping button.value{", ".section h2+p") + section(".deviceOverview{", ".setup{")
              + section(".hero{margin:0", ".hero .muted{") + section(".toggle{width:", ".switcher{position:"))
    # Scope the demo's dialog rules to the key editor, leaving the pixel viewer alone.
    shared += section("dialog{width:min(430px", "#toast{").replace("dialog", "#mapDialog")
    (ui / "shared.css").write_text(shared)
    paths = demo.split("const iconPaths={", 1)[1].split("\n}", 1)[0]
    icons = dict(re.findall(r"^\s*(\w+):'([^']+)'", paths, re.M))
    html = (APP / "index.html").read_text()
    html = html.replace("__APP_VERSION__", app_version).replace("__APP_BUILD__", app_build)
    drawing = (PROTO / "mac-history.js").read_text().split("function historyArt(){", 1)[1].split("`", 2)[1]
    (ui / "index.html").write_text(html.replace("<!-- HISTORY_ART -->", drawing))
    js = "\n".join((APP / name).read_text() for name in (
        "live.js", "voice.js", "desk.js", "map.js", "history.js", "preview-menus.js", "screen.js", "firmware.js", "drive.js"))
    import base64
    sys.path.insert(0, str(ROOT / "scripts"))
    from tiles import graphics
    lcd = (PROTO / "adv-lcd.js").read_text().replace(
        "ADV_FONT_BYTES", base64.b64encode((PROTO / "references/adv-fonts.bin").read_bytes()).decode())
    for notice in (PROTO / "references/ADV-FONT-LICENSE.txt", PROTO / "theme-art/ICON-LICENSE.txt",
                   ROOT / "outputs/ADV-Theme-Credits.md"):
        shutil.copyfile(notice, ui / notice.name)
    tasks = (PROTO / "agent-tasks.js").read_text()
    factory = (PROTO / "factory.js").read_text()
    js = js.replace("__FIRMWARE_VERSION__", version)
    origin = re.search(r'githubDirectory = "https://([^"]+)"', (APP / "FirmwareChannel.swift").read_text())[1]
    js = js.replace("__GITHUB_ORIGIN__", origin)
    js = js.replace("/* USER_DEMO */{}", (PROTO / "references/user-demo.json").read_text())
    translations = json.loads((PROTO / "en.json").read_text()) | json.loads((APP / "en.json").read_text())
    labels = set(re.findall('data-t="([^"]+)"', html) + re.findall(r"\bt\('([^']+)'\)", js))
    # Include names and hints selected by index, as well as translated literals.
    for source in (factory, tasks, (PROTO / "adv-os.js").read_text(), (PROTO / "adv-art.js").read_text(),
                   (APP / "screen.js").read_text()):
        labels.update(key for key in translations if key and key in source)
    used = set(re.findall('data-icon="([^"]+)"', html) + re.findall(r"^\s*\['([a-z]\w*)',", js, re.M))
    used.update(re.findall(r"\bicon\('([a-z]\w*)'\)", js))
    for name, keys, table in [("ICONS", used, icons), ("COPY", labels, translations)]:
        marker = "/* " + name + " */{}"
        if js.count(marker) != 1:
            raise ValueError("Missing live.js template marker " + name)
        js = js.replace(marker, json.dumps({k: table[k] for k in sorted(keys)}, ensure_ascii=False))
    (ui / "live.js").write_text(lcd + ";\n" + graphics() + ";\n" + tasks + ";\n" + factory + ";\n" + js)
