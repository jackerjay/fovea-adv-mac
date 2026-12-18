"""Render the current Mac LCD preview offline. No installed app or device needed."""
from html import escape
from pathlib import Path
from tempfile import TemporaryDirectory

from playwright.sync_api import sync_playwright

from build_mac import ROOT, build_ui


OUT = ROOT / "outputs/macos/Fovea-ADV-Themes.html"
VIEWS = ("伙伴桌面", "Agent 监控", "键盘配置", "系统设置", "语言选择")


def capture(page, ui):
    # Use a temporary browser context. The local sample controls supply all data.
    page.add_init_script("window.webkit={messageHandlers:{adv:{postMessage(){}}}}")
    page.goto((ui / "index.html").as_uri())
    page.evaluate("() => AdvArt.ready.then(() => true)")
    page.click('nav [data-page="screen"]')
    return page.evaluate("""() => {
        const lcd = $('previewLCD');
        if (lcd.width !== 240 || lcd.height !== 135) throw Error('Unexpected LCD size');
        const select = (key, value) => document.querySelector('[data-'+key+'="'+value+'"]').click();
        const press = key => select('dir', key);
        const snap = () => lcd.toDataURL();
        select('mirror', 0);
        return AdvTheme.pets.map(() => {
            select('scene', 1);
            const pet = document.querySelector('#themes [aria-pressed=true]');
            const row = [pet.dataset.pet, pet.innerText.trim(), snap()];
            select('screen', 1); row.push(snap());
            select('screen', 2); press('Enter'); row.push(snap());
            select('screen', 3); row.push(snap());
            press('ArrowDown'); press('ArrowDown'); press('Enter'); row.push(snap());
            press('Escape'); press('ArrowUp'); press('ArrowUp');
            select('screen', 0); press('ArrowDown');
            return row;
        });
    }""")


def gallery(rows):
    if sorted(int(row[0]) for row in rows) != list(range(13)):
        raise ValueError("Expected every companion exactly once")
    doc = ["""<!doctype html><html lang="zh-CN"><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Fovea ADV · 伙伴主题对照</title>
<style>
body{margin:0;background:#fcfbf9;color:#191815;font:15px/1.6 -apple-system,BlinkMacSystemFont,sans-serif}
main{max-width:1420px;margin:auto;padding:30px 3vw}h1{font-size:26px;margin:0}p{color:#605e58;margin:3px 0 22px}
a{color:#765200;text-underline-offset:3px}nav{display:flex;flex-wrap:wrap;gap:8px 18px}
section{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(240px,100%),1fr));gap:16px 8px;padding-bottom:24px}
h2{font-size:18px;margin:24px 0 10px;padding-top:14px;border-top:1px solid #d7d5ce}h2 a{float:right;font-weight:400;font-size:14px}
figure{margin:0}figcaption{font-size:14px;color:#605e58;margin-bottom:6px}img{display:block;max-width:100%;height:auto;image-rendering:pixelated}
</style><main id="top"><h1>Fovea ADV · 伙伴主题对照</h1>
<p>来自当前 Mac 源码的本地预览，每幅画面为 240 × 135 像素。使用内置示例，未连接实机。</p><nav>"""]
    for pid, name, *_ in rows:
        doc.append(f'<a href="#pet{pid}">{escape(name)}</a>')
    doc.append('</nav>')
    for pid, name, *frames in rows:
        doc.append(f'<h2 id="pet{pid}"><a href="#top">返回顶部</a>{escape(name)}</h2><section>')
        for title, src in zip(VIEWS, frames, strict=True):
            doc.append(f'<figure><figcaption>{title}</figcaption><img src="{src}" '
                       f'width="240" height="135" alt="{escape(name)} · {title}"></figure>')
        doc.append('</section>')
    doc.append('</main></html>')
    return "\n".join(doc)


if __name__ == "__main__":
    with TemporaryDirectory() as work, sync_playwright() as pw:
        ui = Path(work) / "ui"
        build_ui(ui)
        browser = pw.chromium.launch(channel="chrome")
        page = browser.new_page(reduced_motion="reduce", device_scale_factor=2)
        preview = gallery(capture(page, ui))
        browser.close()
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(preview)
    print(OUT)
