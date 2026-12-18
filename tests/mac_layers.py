"""Staged Mac editor → F4 request → optional Rust and C++ RAM peer → readback."""

import argparse
import base64
import json
import os
import re
import struct
import subprocess

from mac_desktop_preview import STAGE, sample

ROOT = STAGE.parents[1]


def roundtrip(save, peer):
    assert save["generation"] == 88 and save["base"] == sample()["desk"]["config"]
    raw = bytearray(base64.b64decode(save["base"]))
    for layer, index, value in [(0, 15, 0x816), (1, 15, 0x2F1), (2, 17, 0x819),
                                (2, 5, 0x3F1), (3, 17, 0x806)]:
        struct.pack_into("<H", raw, 16 + 2 * (56 * layer + index), value)
    assert len(raw) == 464 and raw == base64.b64decode(save["draft"])
    raw[4] = 8
    expected = base64.b64encode(raw).decode()
    if not peer:
        return expected

    # Integration checkout only. No transport handles or system configuration.
    subprocess.run(["clang++", "-std=c++17", "-Wall", "-Wextra", "-Werror", "-Ifirmware/DotADV",
                    "core/tests/config_peer.cpp", "-o", ".build/host-config"], cwd=ROOT, check=True)
    result = subprocess.run(
        ["cargo", "test", "--offline", "--locked", "-p", "fovea-adv-core", "--features", "firmware-tests",
         "--test", "firmware", "cpp_desktop_layers_after_reboot", "--", "--nocapture"],
        check=True, cwd=ROOT, text=True, stdout=subprocess.PIPE,
        env={**os.environ, "FOVEA_TEST_LAYER_REQUEST": json.dumps(save)})
    received = re.findall(r"verified-f4=([A-Za-z0-9+/=]+)", result.stdout)
    assert received == [expected, expected], "Both USB and BLE must return the exact map after reboot"
    print("PASS staged configure → Rust F4 USB + BLE → C++ RAM reboot → Cmd+S/V/C → 464 bytes r7 → r8")
    return received[0]


def check(page, peer):
    page.set_default_timeout(4500)
    errors = []
    page.on("pageerror", lambda error: errors.append(str(error)))
    page.add_init_script("""window.calls=[];
        window.mock={revision:1,snapshot:{phase:'stopped'}};
        window.__TAURI__={core:{invoke: async (cmd,args)=>{
            calls.push([cmd,args]);
            if(cmd==='observe')return args.since===mock.revision?{revision:mock.revision}:structuredClone(mock);
            if(cmd==='configure')return new Promise(resolve=>window.finishSave=resolve);
        }}};""")
    page.goto((STAGE / "ui/index.html").as_uri())
    snapshot = sample()
    snapshot["desk"]["configProtocol"] = "F4/1"
    page.evaluate("(data)=>{mock.snapshot=data;mock.revision++}", snapshot)
    page.wait_for_function("window.foveaHost.configSupported()")
    page.click("button.item[data-page=keys]")

    def key(index):
        page.click(f'#board button[data-index="{index}"]')

    def select(layer, index, chord=None):
        page.click(f'#layers [data-layer="{layer}"]')
        key(index)
        page.click("#mapType-trigger")
        page.get_by_role("option", name="快捷键" if chord else "切换层", exact=True).click()
        if chord:
            page.click("#hotKey-trigger")
            page.get_by_role("option", name=chord, exact=True).click()
            page.click("#mapDialog .primary")

    for title in ["剪辑", "工具"]:
        page.click('[aria-label="添加键盘层"]')
        page.fill("#layerName", title)
        page.click("#mapDialog .primary")
    select(1, 15)
    assert "0.4.8" in page.inner_text("#mapHint")
    page.evaluate("""()=>{Object.assign(mock.snapshot,{firmware:'0.4.8',firmwareBuild:2026121704});mock.revision++}""")
    page.wait_for_function("state.firmwareBuild===2026121704 && !$('mapHint').textContent.includes('0.4.8')")
    select(2, 17, "V")
    select(2, 5)
    select(3, 17, "C")
    select(0, 15, "S")
    page.click("#toggleTest")
    for sequence, expected in [
        ([28, 15, 17], "Fn + Q + E → ⌘V"),
        ([28, 15, 5, 28, 5, 17], "Q + E → ⌘V"),
        ([28, 15, 5, 17], "Fn + Q + 5 + E → ⌘C"),
    ]:
        for index in sequence:
            key(index)
        actual = page.inner_text("#keyEdit [role=status]")
        assert actual == expected, actual
        assert page.evaluate("layer4===0 && !mapState.path.length")
    out = STAGE / "screens"
    out.mkdir(exist_ok=True)
    page.screenshot(path=out / "Layers-sample.png")
    page.click("#keyEdit .primary")
    page.click("button.item[data-page=screen]")
    page.click('[data-mirror="0"]')
    page.click('[data-screen="2"]')
    page.click('[data-dir="Enter"]')
    preview = page.locator("#previewKeys button")
    preview.nth(15).click()
    before = page.evaluate("toB64(draft4)")
    page.click('[data-dir="Enter"]')
    page.click('[data-dir="Enter"]')
    assert page.evaluate("toB64(draft4)") == before
    page.click("#keyboardMode")
    for index in [28, 15, 5, 17]:
        preview.nth(index).click()
    status = " ".join(page.inner_text("#previewStatus").split())
    assert "Fn + Q + 5 + E → Cmd+C" in status, status
    page.click("button.item[data-page=keys]")
    assert not page.evaluate("calls.some(([c])=>c==='configure')")
    page.click("#keyActions .primary")
    page.wait_for_function("!!window.finishSave")
    save = page.evaluate("calls.find(([c])=>c==='configure')[1]")
    received = roundtrip(save, peer)
    page.evaluate("finishSave('saved')")
    assert page.evaluate("changed4() && rev4()===7")
    page.evaluate("""config=>{Object.assign(mock.snapshot.desk,{config,revision:8,sync:'saved'});mock.revision++}""",
                  received)
    page.wait_for_function("!changed4() && rev4()===8")
    assert page.is_disabled("#keyActions .primary")
    assert page.evaluate("mapped(3,17)===0x806 && mapped(0,15)===0x816")
    page.click("#toggleTest")
    key(28)
    key(15)
    assert page.evaluate("layer4===2")
    page.evaluate("""config=>{Object.assign(mock.snapshot.desk,{config,revision:7,sync:'ready'});mock.revision++}""",
                  save["base"])
    page.wait_for_function("rev4()===7 && !mapState.path.length && layer4===0")
    assert page.evaluate("calls.filter(([c])=>c==='configure').length===1")
    assert not errors, errors
    print("PASS version warning, four layers, release order, preview, preserve custom action, explicit save, clear on reload")


if __name__ == "__main__":
    from playwright.sync_api import sync_playwright

    parser = argparse.ArgumentParser()
    parser.add_argument("--peer", action="store_true", help="Exercise the Rust + C++ peer in the integration checkout")
    args = parser.parse_args()
    with sync_playwright() as driver:
        browser = driver.chromium.launch(channel="chrome", headless=True)
        check(browser.new_page(viewport={"width": 1128, "height": 700}), args.peer)
        browser.close()
