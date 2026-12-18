"""Compare the staged Tauri or packaged legacy editor with the approved HTML."""
import argparse
import base64
from html import escape
from pathlib import Path
import plistlib

from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parents[1]


def geometry(page):
    return page.evaluate("""() => {
        const desktop=document.getElementById('desktopDemo')?.contentDocument||document;
        const anchor=document.getElementById('window').getBoundingClientRect();
        const coords=el=>{
            const {x,y,width,height}=el.getBoundingClientRect();
            return el.ownerDocument===document?[x-anchor.x,y-anchor.y,width,height]:[x,y,width,height];
        };
        const results={};
        for(const selector of ['#side','#side .brand','#side .navLabel','#side nav .item:nth-child(2)',
          '#side nav .item:nth-child(4)','#side nav .item:nth-child(7)','#header','.mapToolbar','.layerTabs','#toggleTest','#stage',
          '.mapHint','.inspector','.cap','.inspector h3','#mapType-trigger','#outKey-trigger',
          '#stage .hardware','#stage .diagram']){
            const node=(selector.startsWith('#side')?document:desktop).querySelector(selector);
            if(node&&node.offsetWidth)results[selector]=coords(node);
        }
        for (const [index,node] of desktop.querySelectorAll('#stage button').entries())
            results['key'+index]=coords(node);
        return results;
    }""")


def report():
    """Keep the exact rendered screenshots embedded for side-by-side inspection."""
    pictures = []
    for mode, label in [('photo','实机'), ('grid','键位图'), ('fn','Fn 层')]:
        pictures.append(f'<section id="{mode}"'+(' hidden' if mode!='photo' else '')+'>')
        for source, caption in [('design','设计稿'), ('app',CAPTION)]:
            data = base64.b64encode((ART/f'map-{mode}-{source}.png').read_bytes()).decode()
            pictures.append(f'<figure><figcaption>{caption}</figcaption><img alt="{caption} · {label}" src="data:image/png;base64,{data}"></figure>')
        pictures.append('</section>')
    html = """<!doctype html><html lang="zh-CN"><meta charset="utf-8">
    <meta name="viewport" content="width=device-width,initial-scale=1">
    <title>Fovea ADV · 键盘映射对照</title>
    <style>
    *{box-sizing:border-box}body{background:#f6f5f1;color:#191815;font:14px/1.5 -apple-system,sans-serif;margin:0 auto;padding:3vw;max-width:1960px}
    header,nav{display:flex;align-items:center;gap:6px}header{justify-content:space-between;flex-wrap:wrap}
    b{background:#ffc800;border-radius:5px;padding:3px 6px;font-size:13px}h1{font-size:20px;margin:0}
    nav{background:#e6e9ec;padding:4px;border-radius:10px}button{background:none;font:inherit;border:0;padding:5px 12px;border-radius:7px;cursor:pointer}
    [aria-pressed=true]{background:white;box-shadow:0 1px 3px #0002;font-weight:600}
    section{display:grid;grid-template-columns:1fr 1fr;gap:2vw}section[hidden]{display:none}
    figure{margin:0}figcaption{font-weight:600;margin:24px 0 10px}img{display:block;width:100%;border-radius:12px;border:1px solid #deddd8}
    p{font-size:13px;color:#605e58}@media(max-width:950px){section{grid-template-columns:1fr}}
    </style><header><h1>Fovea <b>ADV</b>　键盘映射</h1>
    <nav aria-label="视图"><button data-view="photo" aria-pressed="true">实机</button><button data-view="grid" aria-pressed="false">键位图</button><button data-view="fn" aria-pressed="false">Fn 层</button></nav></header>
    """ + ''.join(pictures) + """
    <p>两侧均截取 1128 × 685 窗口。应用截图使用测试数据，机身小屏的时间和连接提示会随状态变化。</p>
    <script>
    for (const button of document.querySelectorAll('button')) button.onclick=()=>{
      for(const section of document.querySelectorAll('section')) section.hidden=section.id!==button.dataset.view
      for(const other of document.querySelectorAll('button')) other.setAttribute('aria-pressed',button===other)
    }
    </script></html>"""
    (ART/'keyboard-comparison.html').write_text(html)


def compare(browser):
    ART.mkdir(exist_ok=True, parents=True)
    design=browser.new_page(viewport={"width":1180, "height":805}, device_scale_factor=2)
    design.goto(DEMO.as_uri()+'?variant=A&page=map')
    pane=design.locator('#desktopDemo').element_handle().content_frame() if design.locator('#desktopDemo').count() else design
    pane.wait_for_selector('#mapType-trigger')
    size=design.locator('#window').bounding_box()
    # The demo vertically centers its entire mock window at y=26.5. Snap the
    # outer wallpaper to a CSS pixel, without changing any internal styles or sizes.
    design.evaluate("""dy => {document.querySelector('#desk').style.paddingTop=(24+dy*2)+'px'}""",
                    round(size["y"])-size["y"])
    assert design.locator("#window").bounding_box()["y"] == round(size["y"])
    viewport={k:round(size[k]) for k in ('width','height')}
    actual=browser.new_page(viewport=viewport, device_scale_factor=2)
    actual.add_init_script("window.sent=[];window.webkit={messageHandlers:{adv:{postMessage:v=>sent.push(v)}}}")
    actual.goto(EDITOR.as_uri())
    actual.evaluate("""async()=>{
        await AdvArt.ready;
        receive({phase:'online',verified:false,binding:'local',name:'DOT-A1B2C3',
          battery:86,batteryAt:Date.now()/1000,statusAt:Date.now()/1000,keyboard:true});
    }""")
    actual.click('nav [data-page=keys]')
    assert design.locator('#side .item').all_text_contents()==actual.locator('#side .item').all_text_contents()
    for variant in ('photo','grid'):
        if variant=='grid':
            pane.click('#mapView button:last-child' if pane!=design else '[data-action="view:map"]')
            actual.click('#mapView button:last-child')
        for owner,page in [(design,pane),(actual,actual)]:
            owner.mouse.move(5,5)
            page.wait_for_selector('#outKey-trigger')
            page.evaluate('document.fonts.ready.then(()=>true)')
            assert page.locator('#stage button').count()==56
            assert page.locator('#stage button[aria-pressed=true]').evaluate('el=>[...el.parentElement.children].indexOf(el)')==44
            assert page.locator('.inspector .cap').inner_text()=='Alt'
            assert 'Command' in page.locator('#outKey-trigger').inner_text()
            crop = owner.locator('#window').bounding_box()
            owner.screenshot(path=ART/f"map-{variant}-{'design' if owner==design else 'app'}.png",clip=crop,scale='css')
        ref,app=geometry(design),geometry(actual)
        assert ref.keys()==app.keys(),ref.keys()^app.keys()
        diffs={k:round(max(abs(a-b) for a,b in zip(ref[k],app[k])),2) for k in ref}
        print(variant,viewport,'largest rect deltas in CSS px',sorted(diffs.items(),key=lambda r:-r[1])[:5])
        assert max(diffs['key'+str(i)] for i in range(56))<=1
        assert max(diffs.values())<=1
        if variant=='grid':
            for layer in (0,1):
                if layer:
                    pane.click('#board button[data-index="28"]' if pane!=design else '[data-action="key:28"]')
                    actual.click('#board button[data-index="28"]')
                legends=[p.locator('#stage button').all_text_contents() for p in (pane,actual)]
                mismatch=[(i,ref,app) for i,(ref,app) in enumerate(zip(*legends)) if ref!=app]
                assert not mismatch, (layer,mismatch)
                print(f'L{layer} legends match on all 56 keys')
    for page, source in ((design, 'design'), (actual, 'app')):
        page.mouse.move(5,5)
        crop=page.locator('#window').bounding_box()
        page.screenshot(path=ART/f"map-fn-{source}.png",clip=crop,scale='css')
    assert not actual.evaluate("sent.length")
    report()
    actual.goto((ART/'keyboard-comparison.html').as_uri())
    for name in ('photo','grid','fn'):
        actual.click(f'[data-view="{name}"]')
        assert actual.locator(f'#{name} img:visible').count()==2
    assert actual.evaluate("Array.from(document.images).every(i=>i.naturalWidth>0)")
    actual.close()
    design.close()


if __name__=="__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group()
    source.add_argument("app", type=Path, nargs="?")
    source.add_argument("--staged", action="store_true", help="Use the assets from build_desktop.py")
    parser.add_argument("--design", type=Path, default=ROOT / "outputs/DOT-ADV-Mac-Demo.html")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    DEMO = args.design.resolve()
    if args.staged:
        EDITOR = ROOT / ".build/desktop/ui/index.html"
        ART = ROOT / ".build/desktop/map"
        CAPTION = "Mac 应用 · Tauri 构建资源"
    else:
        contents = (args.app or ROOT / "outputs/Fovea ADV.app").resolve() / "Contents"
        EDITOR = contents / "Resources/ui/index.html"
        ART = ROOT / ".build/m42"
        info = contents / "Info.plist"
        version = plistlib.loads(info.read_bytes()).get("CFBundleShortVersionString","") if info.exists() else ""
        CAPTION = f"Mac 应用 {escape(version)}".strip()
    if args.output:
        ART = args.output.resolve()
    with sync_playwright() as p:
        browser = p.chromium.launch(channel="chrome",headless=True)
        try:
            compare(browser)
        finally:
            browser.close()
