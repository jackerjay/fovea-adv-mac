"""Exercise the real packaged history page with an isolated, text-only UI fixture."""
from pathlib import Path
import sys

from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parents[1]
ART = ROOT / ".build/m42"
APP = Path(sys.argv[1]).resolve() if len(sys.argv)>1 else ROOT / "outputs/Fovea ADV.app"


def check(page):
    errors = []
    page.on("pageerror", lambda e: errors.append(str(e)))
    page.add_init_script("""window.sent=[];window.webkit={messageHandlers:{adv:{postMessage:x=>sent.push(x)}}}""")
    page.goto((APP / "Contents/Resources/ui/index.html").as_uri())
    page.set_default_timeout(3000)
    page.click('nav [data-page=records]')
    assert page.is_disabled("#historySwitch")
    h = dict(enabled=False, locale="zh_CN", locales=["zh_CN", "zh_TW"], count=0, revision="abc", pending=0)

    def update(**values):
        h.update(values)
        page.evaluate("h=>receive({history:h,voice:{stage:'ready'},voiceReady:true,phase:'online'})",h)

    def last():
        return page.evaluate("sent.at(-1)")

    def reply(rows, number):
        page.evaluate("args=>receiveHistory(args[0],args[1],false)",[number,rows])

    update()
    assert page.is_visible("#historyLocale-trigger")
    assert page.inner_text("#logTitle") == "听写记录已关闭"
    assert not page.evaluate("sent.length")
    page.screenshot(path=ART/"history-off.png")
    page.click("#logAction")
    assert last()=="history:enable:zh_CN"
    assert page.get_attribute("#historySwitch","aria-checked")=="false"
    update(enabled=True)
    assert page.get_attribute("#voiceHistorySwitch","aria-checked")=="true"
    page.click("nav [data-page=voice]")
    page.click("#voiceHistorySwitch")
    assert last()=="history:off"
    update(enabled=False,count=22,revision="def")
    assert last()=="history:off"
    page.click(".voiceHistory [data-page=records]")
    assert last().startswith("history:page:") and last().endswith(":0:")
    n=int(last().split(":")[2])
    rows=[dict(id=f"{i:032x}",text="明天下午三点，我们一起讨论键盘快捷键。" if i!=2 else "<b>仅作文本展示</b>",
               device="DOT-TEST",time=1784264400-i*600,duration=4300,mode=i%2,locale="zh_CN") for i in range(21)]
    reply(rows,n)
    assert page.locator(".logEntry").count()==20 and not page.locator(".textBody b").count()
    assert "本地转写" in page.inner_text("#historyRows") and "Typeless" in page.inner_text("#historyRows")
    page.screenshot(path=ART/"history-rows.png")
    paragraph = page.locator(".textBody").first
    paragraph.scroll_into_view_if_needed()
    rect = paragraph.bounding_box()
    page.mouse.move(rect["x"] + 1, rect["y"] + 10)
    page.mouse.down()
    page.mouse.move(rect["x"] + 119, rect["y"] + 10, steps=8)
    page.mouse.up()
    page.wait_for_function("getSelection().toString().includes('明天')")
    page.click("#logNext")
    assert last().endswith(":20:")
    reply(rows[:2],int(last().split(":")[2]))
    assert page.locator(".logEntry").count()==2
    page.fill("#findRecord","键盘:快捷键")
    page.press("#findRecord","Meta+a")
    assert page.eval_on_selector("#findRecord", "e=>e.selectionStart===0 && e.selectionEnd===e.value.length")
    for _ in range(30):
        if last().endswith(":0:键盘:快捷键"):
            break
        page.wait_for_timeout(50)
    assert last().endswith(":0:键盘:快捷键")
    ticket = int(last().split(":")[2])
    reply([],n)
    assert page.locator(".logEntry").count()==2
    reply(rows[:1],ticket)
    page.click(".logAction button:first-child")
    assert last()=="history:copy:"+rows[0]["id"]
    page.click(".logAction button:last-child")
    assert last()=="history:delete:"+rows[0]["id"]
    page.click("#clearLogs")
    assert last()=="history:clear:def"
    page.click("nav [data-page=keys]")
    reply(rows,ticket)
    assert not page.locator(".logEntry").count() and not page.input_value("#findRecord")
    assert not errors,errors
    print("history: opt-in, model, shared switches, paging, literal text, search, stale results and action scope PASS")


if __name__=="__main__":
    ART.mkdir(exist_ok=True,parents=True)
    with sync_playwright() as p:
        b=p.chromium.launch(channel="chrome",headless=True)
        try:
            check(b.new_page(viewport={"width":1128,"height":685}))
        finally:
            b.close()
