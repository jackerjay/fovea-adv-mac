"""Offline UI checks against the built app. The desktop bridge is replaced only here."""
from pathlib import Path
import time
import sys

from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "mac"))
from adv_firmware import VERSION, BUILD, plans

APP = Path(sys.argv[1]).resolve() if len(sys.argv)>1 else ROOT / "outputs/Fovea ADV.app"
UI = APP / "Contents/Resources/ui/index.html"
OUT = ROOT / ".build/m42"
OUT.mkdir(exist_ok=True, parents=True)


def check_companions(page):
    """Follow actual controls. Never send a device write during a local preview."""
    page.evaluate("""() => {
        const initial=toB64(draft4),sentCount=sent.length, undoCount=undo4.length;
        const click=selector=>document.querySelector(selector).click();
        const lcd=$('previewLCD').getContext('2d');
        const pixel=(x,y)=>{
            const [r,g,b]=lcd.getImageData(x,y,1,1).data;
            return (r&224)|(g>>3&28)|(b>>6);
        };
        const color=hex=>{
            const rgb=parseInt(hex.slice(1),16);
            return (rgb>>16&224)|(rgb>>11&28)|(rgb>>6&3);
        };
        let first;
        for(let n=0;n<13;n++){
            const pet=draft4[2],theme=AdvTheme.pets[pet];
            const current=document.querySelector('#themes button[aria-pressed=true]');
            const pos=['previewDevice','petKinds','themes','viewer'].map(id=>$(id).getBoundingClientRect().y);
            first??=pos;
            if(current.hidden||Number(current.dataset.pet)!==pet||pos.some((y,i)=>Math.abs(y-first[i])>.5))
                throw Error('Companion layout changed '+pet+' '+pos+' expected '+first);
            const checkFrame=()=>{
                if(pixel(0,58)!==color(theme.bg)||pixel(0,0)!==color(AdvTheme.bar.bg)
                    ||pixel(0,134)!==color(AdvTheme.bar.bg))throw Error('Mixed palette '+pet+' '+$('zoomTitle').textContent);
            };
            checkFrame();
            for(let view=1;view<=3;view++){
                click('[data-screen="'+view+'"]');checkFrame();
                if(view===3 && pixel(7,25)!==color(theme.accent))throw Error('Wrong menu highlight '+pet);
                click('[data-dir=Enter]');checkFrame();
                click('[data-dir=Escape]');
            }
            click('[data-screen="0"]');click('[data-dir=ArrowDown]');
        }
        if(initial!==toB64(draft4)||sent.length!==sentCount)throw Error('Preview changed the device');
        for(let n=undo4.length-undoCount;n>0;n--)document.querySelector('#screenActions .plain').click();
        if(undo4.length!==undoCount || initial!==toB64(draft4))throw Error('Companion undo');
    }""")


def check(page):
    errors = []
    page.on("pageerror", lambda error: errors.append(str(error)))
    page.add_init_script("""
        window.sent=[];
        window.webkit={messageHandlers:{adv:{postMessage:msg=>window.sent.push(msg)},
                                      titleStrip:{postMessage:bounds=>window.strip=bounds}}};
    """)
    page.goto(UI.as_uri())
    now = time.time()
    sample = dict(phase="online", name="DOT-A1B2C3", tag="M-4D5E6F", keyboard=True, protocol="DOT2",
                  binding="local", verified=False, voiceReady=False, battery=86, batterySource="notify",
                  batteryAt=now, statusAt=now, subscribed=True, mtu=247, stale=False)
    def feed(**changes):
        page.evaluate("s=>receive(s)", sample | changes)

    def text(selector):
        return page.locator(selector).inner_text()

    def shot(name):
        page.screenshot(path=OUT / (name + ".png"))

    info = dict(stage="idle", audio="ready")
    feed(voice=info)
    assert text("#connection") == "蓝牙已连接"
    assert text("#percent") == "86%" and text("#sidePercent") == "86%"
    assert "未就绪" in text("#homeFacts") and "已连接" in text("#homeFacts")
    assert text("#homeFacts").count("未上报") == 2
    assert page.evaluate("""Array.from(document.images).every(i=>i.naturalWidth>0) &&
        Array.from(document.querySelectorAll('.i path')).every(p=>p.getAttribute('d').startsWith('M'))""")
    shot("overview")
    page.keyboard.press("Meta+a")
    assert page.evaluate("getSelection().isCollapsed")
    page.mouse.move(246, 90)
    page.mouse.down()
    page.mouse.move(800, 475, steps=12)
    page.mouse.up()
    assert page.evaluate("getSelection().isCollapsed")
    def check_strip():
        page.wait_for_function("""() => {
            const [end, h, side, logo] = window.strip;
            const box = selector => document.querySelector(selector).getBoundingClientRect();
            const buttons = [...document.querySelectorAll('#header button')].map(b=>b.getBoundingClientRect());
            return end >= box('#heading').right && h === box('#header').bottom &&
                logo >= box('.brand').bottom && logo <= box('nav').top && side === box('#side').width &&
                buttons.every(b=>!b.width || end < b.left);
        }""", timeout=2500)
    check_strip()
    assert page.evaluate("strip[0] >= document.querySelector('#updateTime').getBoundingClientRect().right")
    assert not page.evaluate("sent.length")
    feed(battery=0)
    assert text("#percent") == "0%"
    feed(battery=None)
    assert text("#percent") == "—" and text("#batteryText") == "电量未知"
    feed(batteryAt=now-100)
    assert text("#batteryText") == "上次读数" and text("#sidePercent") == "—"
    feed(voiceReady=True, verified=True, keyboard=False)
    assert "未连接" in text("#homeFacts") and "未就绪" not in text("#homeFacts")
    page.click("#refresh")
    page.click('.overActions [data-page="link"]')
    assert "设备推送" in text("#linkFacts") and "247 B" in text("#linkFacts")
    page.click("#settings")
    page.evaluate("receive({phase:'offline'})")
    assert "DOT-A1B2C3" not in text("body") and "M-4D5E6F" not in text("body")
    assert text("#sidePercent") == "—"
    page.evaluate("receive({phase:'authorizing'})")
    assert page.locator("#refresh").is_disabled()
    page.evaluate("receive({phase:'denied'})")
    assert "隐私与安全性" in text("#help")
    page.evaluate("receive({phase:'poweredOff'})")
    assert "打开蓝牙" in text("#help")
    page.evaluate("receive({phase:'select',choices:['DOT-ABCDEF', 'DOT-123456']})")
    page.locator("#choices button").first.click()
    page.click('[data-page="prefs"]')
    page.click('[data-mode="background"]')
    page.click('[data-lang="en"]')
    assert text("#heading") == "Settings"
    assert page.evaluate("sent") == ["refresh","settings","select:DOT-ABCDEF","mode:background","lang:en"]
    page.evaluate("prefs('zh-CN','menu')")
    page.click('nav [data-page="voice"]')
    feed(voice=info | dict(audio="missingDriver"))
    assert "BlackHole" in text("#driver") and page.is_disabled("#voiceAction")
    shot("driver")
    page.click("#driver")
    feed(voice=info | dict(audio="missingChannel"))
    page.click("#driver")
    page.click("#recheck")
    feed(voice=info | dict(audio="conflict"))
    assert page.is_hidden("#driver") and page.is_disabled("#voiceAction")
    feed(voice=info)
    shot("voice-idle")
    page.click("#voiceAction")
    stats = dict(rate=48000, completed=2, aborted=1, failed=0, lost=0, discarded=0)
    active = dict(audio="ready", stage="ready", stats=stats)
    feed(voice=active, voiceReady=True, verified=True)
    shot("voice")
    assert "48 kHz" in text("#metrics") and "暂停语音" in text("#voiceAction")
    feed(voice=active | dict(stage="speaking"), voiceReady=True, verified=True)
    assert text("#voiceTitle") == "正在收音"
    page.click("#voiceAction")
    feed(voice=active | dict(stage="pausing"))
    assert page.is_disabled("#voiceAction")
    feed(voice=info, binding="window", tag=None)
    page.click("#voiceAction")
    page.click("#pairAction")
    feed(voice=info | dict(stage="pairing", pairTag="M-ABCDE0", remaining=33),binding="pending",tag=None)
    assert "M-ABCDE0" in text("#pairTitle")
    page.click("#pairAction")
    assert page.evaluate("sent.slice(5)") == ["audio:install", "audio:create", "audio:check",
            "voice:start", "voice:pause", "voice:bind", "voice:cancel"]
    page.click('nav [data-page="home"]')
    feed(firmware=VERSION, verified=True, firmwareBuild=BUILD, voice=active, voiceReady=True)
    assert text('#homeFacts button#toFirmware strong')=='v'+VERSION
    assert page.locator('#home .datum').count()==6 and not page.locator('#home .fwHome').count()
    assert '固件管理' in page.get_attribute('#toFirmware','aria-label')
    page.focus('#toFirmware')
    feed(firmware=VERSION, verified=True, firmwareBuild=BUILD, voice=active, voiceReady=True, battery=72)
    assert page.evaluate("document.activeElement === $('toFirmware')")
    page.keyboard.press('Enter')
    assert page.is_visible('#normalPanel') and page.is_hidden('#fwProbe')
    assert page.is_disabled('#normalChoose')
    original_size = page.viewport_size
    for language in ("zh-CN", "en"):
        page.evaluate("lang=>prefs(lang,'menu')", language)
        for width in (875, 1128):
            page.set_viewport_size({"width":width, "height":685})
            positions = []
            for button in ("fwNormal", "fwRescue", "fwFirst", "fwNormal"):
                page.click("#" + button)
                positions.append(page.evaluate("""() => {
                    const panel = document.querySelector('#normalPanel:not([hidden]),#rescuePanel:not([hidden])');
                    const rect = el => {
                        const {x,y,width,height} = el.getBoundingClientRect();
                        return [x,y,width,height];
                    };
                    return ['.fwLead','.fwLead h2','.fwLead p','.fwLead button','.fwFlow','[role=status] h3']
                        .map(s => rect(panel.querySelector(s)).filter((_,i) => i !== 2 || s === '.fwLead button'))
                        .concat([...panel.querySelectorAll('.fwFlow b')].map(rect));
                }"""))
            assert all(p == positions[0] for p in positions), (language, width, positions)
    page.set_viewport_size(original_size)
    page.evaluate("prefs('zh-CN','menu')")
    before = page.evaluate("sent.length")
    wire = dict(sync="ready", wired=True, direct=False)
    direct = dict(firmware="0.4.0", firmwareBuild=2026121603, verified=True, voice=active, generation=9)
    feed(**direct, desk=wire)
    assert "不支持直连" in text("#normalStatus") and page.is_disabled('#normalChoose')
    shot('fw-legacy')
    direct.update(firmware=VERSION, firmwareBuild=BUILD)
    wire.update(direct=True, sync='saved')
    feed(**direct, desk=wire | dict(wired=False))
    assert page.is_disabled('#normalChoose')
    feed(**direct, desk=wire | dict(recording=1))
    assert page.is_disabled('#normalChoose')
    feed(**(direct | dict(firmware="0.4.3",firmwareBuild=2026121606)),desk=wire)
    assert page.is_disabled("#normalChoose") and "启动分区" in text("#normalStatus")
    feed(**direct, desk=wire)
    assert not page.is_disabled("#normalChoose") and "USB 已验证" in text("#fwDevice")
    # The web page can request one action at a time. It never supplies an
    # endpoint, device token, file path, partition or install command.
    feed(**direct, desk=wire | dict(slot='app1'))
    assert text('#onlineAction') == '设置更新源…'
    page.click('#onlineAction')
    def channel(stage, **kw):
        model = dict(stage=stage,configured=True,track="preview",version="0.4.4",build=2026121607,bytes=1218176)
        page.evaluate('m=>receiveChannel(m)',model | kw)
    channel('idle')
    page.click('#onlineAction')
    channel('checking')
    assert page.is_disabled('#normalChoose')
    channel('found')
    assert 'v0.4.4' in text('#normalStatus') and '1.22 MB' in text('#normalHint')
    shot('online-found')
    page.click('#onlineAction')
    channel('downloading',progress=48)
    assert page.locator('#normalProgress').evaluate('(e)=>e.value')==48
    assert text('#onlineAction')=='取消下载' and page.is_disabled('#normalChoose')
    page.click('#onlineAction')
    channel('idle')
    page.click('#onlineAction')
    channel('found')
    page.click('#onlineAction')
    channel('verified',progress=100)
    assert text('#onlineAction')=='确认安装…' and page.is_hidden('#normalProgress')
    assert page.evaluate("sent.slice("+str(before)+")")==[
        'update:source','update:check','update:download','update:cancel','update:check','update:download']
    shot('online-review')
    for lang in ['en','zh-CN']:
        page.evaluate("lang=>prefs(lang,'menu')",lang)
        for width in (875,1128):
            page.set_viewport_size({'width':width,'height':685})
            assert page.evaluate("""() => ['#normalPanel','#onlineAction','.fwSources','#normalChoose']
               .every(s=>document.querySelector(s).scrollWidth<=document.querySelector(s).clientWidth+1)""")
    page.set_viewport_size(original_size)
    page.click('#onlineAction')
    assert page.evaluate("sent.at(-1)")=='update:review'
    for stage in ('invalid','network','replay','size','current','ahead'):
        channel(stage)
        assert text('#onlineAction')=='检查更新'
    channel('downloading',progress=15)
    page.click('#fwRescue')
    assert page.evaluate('sent.at(-1)')=='update:cancel'
    channel('idle')
    page.click('#fwNormal')
    before=page.evaluate('sent.length')
    page.click('#normalChoose')
    assert page.evaluate("sent.slice("+str(before)+")") == ["update:choose"]
    feed(**direct, desk=wire | dict(upgrade=dict(stage='write', percent=56)))
    assert "56%" in text("#normalStatus") and page.is_disabled('#fwRescue')
    shot('fw-normal')
    feed(**direct, desk=wire | dict(upgrade=dict(stage='restart', build=BUILD+1, version='0.4.3')),tag='M-ABCDEF')
    assert "等待重启" in text("#normalStatus")
    next_board = dict(generation=10,firmware='0.4.3',firmwareBuild=BUILD+1,verified=True,voice=active)
    feed(**next_board,tag='M-OTHER',desk=wire)
    assert "等待重启" in text("#normalStatus") and page.is_disabled('#normalChoose')
    feed(generation=10,firmware=VERSION,firmwareBuild=BUILD,verified=True,voice=active,tag='M-ABCDEF',desk=wire)
    assert "启动版本与目标不符" in text("#normalStatus")
    feed(**next_board,tag='M-ABCDEF',desk=wire | dict(slot='app1'))
    assert "更新完成" in text("#normalStatus") and 'app1' in text('#normalSource')
    # A newer receiver reports the slot. Wait for its STATE instead of
    # declaring success just because the version characteristic arrived.
    feed(**next_board,tag='M-ABCDEF',desk=wire | dict(slot='app1',upgrade=dict(stage='confirm')))
    feed(**next_board,tag='M-ABCDEF',desk=wire | dict(slot='app1',upgrade=dict(stage='restart',build=BUILD+2,version='0.4.4')))
    later = dict(next_board,generation=11,firmware='0.4.4',firmwareBuild=BUILD+2,tag='M-ABCDEF')
    feed(**later,desk=wire)
    assert "等待重启" in text("#normalStatus")
    feed(**later,desk=wire | dict(slot='app1'))
    assert "仍在原分区" in text("#normalStatus")
    feed(**later,desk=wire | dict(slot='app0'))
    assert "更新完成" in text("#normalStatus") and 'app0' in text('#normalSource')
    feed(**next_board,tag='M-ABCDEF',desk=wire)
    page.click('#fwRescue')
    assert page.is_disabled('#fwProbe') and str(BUILD+1) in text('#fwDetail')
    page.evaluate("receive({phase:'offline'})")
    shot("fw-start")
    page.click('#fwProbe')
    assert page.evaluate("sent.at(-1)") == "firmware:inspect"
    def flash(**fields):
        page.evaluate("m=>receiveFirmware(m)",fields)
    flash(stage='review',source='m3',current='Fovea ADV 0.3.0',port='/dev/cu.usbmodemTEST',
          chip='01020304',options=plans(['update','rollback','restore']))
    assert 'app0' in text('#fwRisk')
    shot("fw-review")
    page.click('#fwOptions button:last-child')
    assert '原厂' in text('#fwRisk') and '0x0000' in text('#fwParts')
    page.click('#fwCancel')
    assert page.evaluate("sent.at(-1)") == 'firmware:cancel'
    flash(stage='cancelled')
    page.click('#fwFirst')
    page.click('#fwProbe')
    assert page.evaluate("sent.at(-1)") == "firmware:first"
    flash(stage='review',source='stock',current='M5Stack User Demo ADV-V0.3',
          port='/dev/cu.usbmodemTEST',chip='01020304',options=plans(['install']))
    assert page.locator('#fwParts code').count() == 4 and '首次安装' in text('#fwOptions')
    page.click('#fwConfirm')
    assert page.evaluate("sent.at(-1)") == 'firmware:install'
    flash(stage='write',percent=24)
    assert page.is_hidden('#fwCancel') and page.is_hidden('#fwProbe') and '24%' in text('#fwStatus')
    flash(stage='error',reason='verify',failedAt='verify')
    assert '未通过' in text('#fwStatus')
    flash(stage='verified',action='update',reset=True,target='Fovea ADV '+VERSION)
    assert '读回一致' in text('#fwStatus')
    flash(stage='idle')
    import base64, struct
    config = struct.pack("<4B3I",1,1,12,0,7,0xd2000000,0xd2000519)+b"\xff"*448
    desk = dict(layer=1, config=base64.b64encode(config).decode(), revision=7, keyboard="USB",
                pet=12, mode=1, sync="ready", routes=["USB"]*4, wired=True)
    event = dict(source=1, state=1, at=now, tool="Shell", text="")
    model = dict(voice=active, voiceReady=True, verified=True, generation=13, desk=desk,
                 agents=dict(installed=True, feed=[event]))
    feed(**model)
    page.evaluate("AdvArt.ready.then(()=>true)")
    # Menu bar selections must go through the existing draft, never a service write.
    assert page.evaluate("""() => {
        const sentCount=sent.length, saved=base4;
        for(const section of ['home','prefs','records','voice']){
            openFromTray(section,-1,13,7);
            if(page!==section)throw Error('Tray navigation '+section);
        }
        openFromTray('shortcut',-1,13,7);
        if(!document.activeElement.matches('#micEditor .dot-trigger'))throw Error('Tray shortcut');
        openFromTray('profile',0,12,7);
        openFromTray('profile',0,13,6);
        if(changed4())throw Error('Stale tray command');
        openFromTray('profile',0,13,7);
        if(page!=='voice'||draft4[1]!==0||base4!==saved||!changed4())throw Error('Tray mode');
        document.querySelector('#voice .configActions button').click();
        return !changed4()&&draft4[1]===1&&sent.length===sentCount;
    }""")
    page.click('nav [data-page="keys"]')
    assert "L1" in text('#actualLayer') and "L0" in text('#actualLayer')
    assert page.locator('#board button').count()==56
    assert page.is_visible('#mapHardware') and page.locator('#layers [data-layer]').count()==2
    assert page.get_attribute('#board [aria-pressed=true]', 'data-index')=='44'
    assert 'Alt 键' in page.text_content('#keyEdit') and 'Command' in text('#outKey-trigger')
    assert page.is_disabled('#keyActions .primary') and page.is_disabled('#resetKey')
    check_strip()
    page.click('#board button[data-index="28"]')
    assert not page.locator('#keyEdit .dot-trigger').count()
    assert page.get_attribute('[data-layer="1"]','aria-pressed')=='true'
    page.click('#board button[data-index="41"]')
    assert 'Fn + Enter' in page.text_content('#keyEdit') and not page.locator('#keyEdit .dot-trigger').count()
    page.click('#board button[data-index="28"]')
    page.click('#mapView button:nth-child(2)')
    assert page.locator('#board.diagram button').count()==56 and not page.is_visible('#mapHardware')
    page.click('#toggleTest')
    page.click('#board button[data-index="28"]')
    page.click('#board button[data-index="16"]')
    assert '↑' in page.text_content('#keyEdit') and page.get_attribute('[data-layer="0"]','aria-pressed')=='true'
    page.click('#keyEdit .primary')
    page.click('#mapView button:first-child')
    page.click('#board button[data-index="15"]')
    page.click('#mapType-trigger')
    assert page.locator('#mapType-list [role=option]').all_inner_texts()==['单键','快捷键','设备功能','无动作']
    page.locator('#mapType-list [role=option]').nth(1).click()
    assert page.is_visible('#mapDialog') and not page.locator('#mapDialog select:not([inert])').count()
    page.wait_for_function("strip.every(x=>x===0)",timeout=2000)
    page.click('#mapDialog .plain')
    check_strip()
    assert page.is_disabled('#keyActions .primary') and text('#mapType-trigger')=='单键'
    page.click('#mapType-trigger')
    page.locator('#mapType-list [role=option]').nth(1).click()
    page.click('#hotKey-trigger')
    page.locator('#hotKey-list [role=option]').get_by_text('C',exact=True).click()
    page.click('#mapDialog .primary')
    page.click('#keyEdit button.value')
    page.click('#hotKey-trigger')
    page.locator('#hotKey-list [role=option]').get_by_text('V',exact=True).click()
    page.click('#mapDialog .plain')
    assert not page.locator('select:not([inert])').count()
    assert '⌘C' in page.text_content('#keyEdit')
    feed(**(model|dict(desk=desk|dict(layer=0))))
    assert '⌘C' in page.text_content('#keyEdit')
    shot("keys")
    page.click('#keyActions .primary')
    assert page.evaluate("sent.at(-1)").startswith("desk:save:13:")
    saved = base64.b64decode(page.evaluate("sent.at(-1).split(':').at(-1)"))
    assert saved == config[:46]+b'\6\10'+config[48:]
    feed(**(model|dict(desk=desk|dict(revision=8))))
    assert page.is_disabled('#keyActions .primary')
    feed(**model)
    page.click('#keyActions .iconBtn')
    assert page.is_disabled('#keyActions .primary')
    before = page.evaluate("sent.length")
    for n in [2,3]:
        page.click('[aria-label="添加键盘层"]')
        page.fill('#layerName',f'Test{n}')
        page.press('#layerName','Meta+a')
        assert page.eval_on_selector('#layerName','e=>e.selectionStart===0 && e.selectionEnd===e.value.length')
        page.click('#mapDialog .primary')
        assert text('#mapType-trigger')=='继承基础层'
        assert page.get_attribute(f'#layers [data-layer="{n}"]','aria-pressed')=='true'
    assert not page.locator('[aria-label="添加键盘层"]').count()
    page.click('#layers [data-layer="0"]')
    page.click('#mapType-trigger')
    page.get_by_role('option',name='切换层').click()
    page.click('#outKey-trigger')
    page.get_by_role('option',name='按住进入 Test3').click()
    assert page.evaluate('mapped(0,15)')==0x3f1
    page.click('#layers [data-layer="2"]')
    page.click('[aria-label="编辑当前层"]')
    page.get_by_role('button',name='删除此层').click()
    assert page.evaluate('mapped(0,15)')==0x2f1
    page.click('#keyActions .iconBtn')
    assert page.evaluate('mapped(0,15)')==0x3f1
    for _ in range(4):
        page.click('#keyActions .iconBtn')
    assert page.is_disabled('#keyActions .primary') and page.locator('#layers [data-layer]').count()==2
    page.click('nav [data-page="screen"]')
    assert text('#heading') == '屏幕预览' and text('#zoomTitle') == '伙伴桌面'
    assert page.locator('#desktops button').all_inner_texts() == ['伙伴桌面','Agent 监控','键盘配置','系统设置']
    assert page.locator('#previewKeys button').count() == 56
    assert page.locator('#themes button').count() == 13
    assert page.locator('#themes button:visible').count() == 7
    assert '本地预览' in text('#previewStatus') and not page.locator('[data-mirror="3"]').count()
    assert 'USB' in text('#previewStatus') and 'Typeless' in text('#previewStatus')
    assert '86%' in page.get_attribute('#previewLCD','aria-label')
    assert page.evaluate("""()=>{
        const lcd=$('previewLCD'), r=lcd.getBoundingClientRect()
        return lcd.width===240 && lcd.height===135 && r.width*devicePixelRatio===480 &&
          r.height*devicePixelRatio===270 && lcd.toDataURL()===$('deviceLCD').toDataURL()
    }""")
    shot('screen')
    assert page.evaluate("""bindingName(2048,true)==='Cmd' && bindingName(0x519,true)==='Ctrl+Opt+V'
        && bindingName(0x806,true)==='Cmd+C' && bindingName(0x806)==='⌘C'""")
    check_companions(page)
    page.keyboard.press('ArrowRight')
    assert text('#zoomTitle')=='Agent 监控' and 'Shell' in page.get_attribute('#previewLCD','aria-label')
    page.keyboard.press('Enter')
    page.keyboard.press('Escape')
    page.click('[data-dir="ArrowRight"]')
    assert text('#zoomTitle')=='键盘配置'
    page.keyboard.press('Enter')
    page.locator('#previewKeys button').nth(28).click()
    page.keyboard.press('Enter')
    assert '保留' in text('#osHelp')
    page.locator('#previewKeys button').nth(15).click()
    for key in ['Enter','ArrowDown','Enter']:
        page.keyboard.press(key)
    assert not page.is_disabled('#screenActions .primary')
    check_strip()
    page.click('nav [data-page="keys"]')
    assert '⌘C' in page.text_content('#keyEdit')
    page.click('#keyActions .iconBtn')
    page.click('nav [data-page="screen"]')
    page.click('[data-screen="3"]')
    assert text('#zoomTitle')=='系统设置'
    for key in ['ArrowDown','ArrowDown','Enter','ArrowDown','Escape']:
        page.keyboard.press(key)
    assert '简体中文' in page.get_attribute('#previewLCD','aria-label')
    for key in ['Enter','ArrowDown','Enter']:
        page.keyboard.press(key)
    assert 'English' in page.get_attribute('#previewLCD','aria-label') and text('#heading')=='屏幕预览'
    for key in ['Enter','ArrowDown','Enter','ArrowRight']:
        page.keyboard.press(key)
    assert text('#zoomTitle')=='伙伴桌面'
    page.click('#keyboardMode')
    assert page.is_disabled('[data-dir="ArrowUp"]')
    page.locator('#previewKeys button').nth(28).click()
    page.locator('#previewKeys button').nth(41).click()
    assert not page.is_disabled('[data-dir="ArrowUp"]') and text('#zoomTitle')=='伙伴桌面'
    page.click('[data-screen="0"]')
    page.keyboard.down('F8')
    assert page.get_attribute('#previewLCD','aria-label')=='说话预览'
    page.keyboard.up('F8')
    page.click('[data-category="1"]')
    page.click('[data-category="2"]')
    page.click('[data-pet="11"]')
    assert page.is_visible('#petPose-trigger')
    page.click('#petPose-trigger')
    assert page.get_attribute('#petPose-trigger','aria-expanded')=='true'
    page.keyboard.press('ArrowDown')
    page.keyboard.press('Enter')
    assert page.evaluate("$('petPose').selectedIndex===1 && draft4[2]===11")
    page.click('#petPose-trigger')
    page.keyboard.press('Escape')
    assert page.get_attribute('#petPose-trigger','aria-expanded')=='false'
    assert page.is_visible('#themes [data-pet="11"][aria-pressed=true] .i')
    # All single-select menus share the Mac palette, even on a blue LCD theme.
    page.evaluate("""()=>{
        const style=(node,keys)=>keys.map(k=>getComputedStyle(node)[k]).join('/');
        const controls=['#mapView','#micEditor .options','#fwNormal','#mirror','#desktops',
                        '#petKinds','#scenes','#skins','#prefs .segments'];
        const rows=controls.map(key=>{
            const track=key==='#fwNormal'?$('fwNormal').parentElement:document.querySelector(key);
            const button=track.querySelector('[aria-pressed=true]');
            return style(track,['backgroundColor','borderRadius'])+
                style(button,['backgroundColor','color','borderRadius','boxShadow']);
        });
        if(new Set(rows).size!==1)throw Error('Inconsistent control styling: '+rows.join(' | '));
    }""")
    assert page.locator('[data-pet="11"] canvas').evaluate("el=>el.width===128")
    feed(**(model|dict(battery=74)))
    assert '74%' in page.get_attribute('#previewLCD','aria-label')
    for i, label in enumerate(['Shell','运行中','待确认','已终止','已完成','出错了','运行中']):
        page.click(f'[data-scene="{i}"]')
        assert label in page.get_attribute('#previewLCD','aria-label'), label
    page.click('[data-scene="1"]')
    shot('screen-theme')
    page.click('#expandLCD')
    for i,scale in enumerate([1,2,4]):
        page.click(f'#pixelTools [data-scale="{i}"]')
        assert page.evaluate("s=>$('nativeLCD').offsetWidth*devicePixelRatio===s*240",scale)
        assert page.evaluate("$('previewLCD').toDataURL()===$('nativeLCD').toDataURL()")
    page.keyboard.press('Escape')
    for skin in [1,2,0]:
        page.click(f'[data-skin="{skin}"]')
        assert page.is_visible('#osPanel') == (skin==0)
    page.click('[data-mirror="1"]')
    assert page.locator('#stockApps button').count()==13 and 'Record' in text('#stockTitle')
    page.keyboard.press('ArrowRight')
    assert 'Chat' in text('#stockTitle')
    for i in range(13):
        page.click(f'[data-app="{i}"]')
        page.keyboard.press('Escape')
    page.click('[data-mirror="2"]')
    for i,photo in enumerate(('05','11','06','02')):
        page.click(f'[data-angle="{i}"]')
        assert page.get_attribute('#previewPhoto','src')==photo+'.webp'
    page.click('[data-mirror="0"]')
    assert page.evaluate("sent.length")==before
    page.click('#screenActions .primary')
    assert page.evaluate("sent.at(-1)").startswith("desk:save:13:")
    saved=base64.b64decode(page.evaluate("sent.at(-1).split(':').at(-1)"))
    assert saved==config[:2]+bytes([11])+config[3:]
    feed(**(model|dict(generation=14)))
    assert page.is_disabled('#screenActions .primary')
    page.evaluate("receive({phase:'offline'})")
    assert page.is_disabled('#screenActions .primary')
    assert '电量未知' in page.get_attribute('#previewLCD','aria-label')
    live=model|dict(desk=desk|dict(screen=True))
    feed(**live)
    assert page.get_attribute('[data-mirror="3"]','aria-pressed')=='true'
    assert '等待实机' in text('#sourceCaption') and not page.is_visible('#osPanel')
    ticket=page.evaluate("Number(sent.at(-1).split(':').at(-1))")
    assert ticket>0 and page.evaluate("sent.at(-1)")==f'screen:13:{ticket}'
    frame=dict(generation=13,ticket=ticket,screen=dict(page=10,pet=12,sequence=1,route='USB',
               pixels=base64.b64encode(bytes([224])*32400).decode()))
    def display(data):
        page.evaluate('model=>screenPreview.display(model)',data)
    def pixel():
        return page.evaluate("Array.from($('previewLCD').getContext('2d').getImageData(0,0,1,1).data)")
    for bad in (frame|dict(generation=12),frame|dict(ticket=ticket+1),
                frame|dict(screen=frame['screen']|dict(page=5)),frame|dict(screen=frame['screen']|dict(pixels='AA=='))):
        display(bad)
        assert pixel()!=[255,0,0,255]
    display(frame)
    assert pixel()==[255,0,0,255] and text('#zoomTitle')=='伙伴桌面' and 'USB' in text('#sourceCaption')
    page.click('#expandLCD')
    assert page.evaluate("['nativeLCD','deviceLCD'].every(id=>$(id).toDataURL()===$('previewLCD').toDataURL())")
    page.click('#closePixels')
    feed(**(live|dict(desk=live['desk']|dict(recording=1))))
    assert page.evaluate("sent.at(-1)")=='screen:off' and '暂停' in text('#sourceCaption')
    display(frame)
    assert pixel()!=[255,0,0,255]
    feed(**live)
    assert page.evaluate("sent.at(-1)").startswith('screen:13:')
    display(frame)
    assert pixel()!=[255,0,0,255]
    page.click('[data-mirror="0"]')
    assert page.evaluate("sent.at(-1)")=='screen:off' and page.is_visible('#osPanel')
    page.click('[data-mirror="3"]')
    assert page.evaluate("sent.at(-1)").startswith('screen:13:')
    page.click('nav [data-page="keys"]')
    assert page.evaluate("sent.at(-1)")=='screen:off'
    before=page.evaluate("sent.length")
    page.wait_for_timeout(980)
    assert page.evaluate('sent.length')==before
    feed(**model)
    page.click('nav [data-page="agents"]')
    assert 'Shell' in text('#agentLog') and 'Codex' in text('#agents')
    shot('agents')
    page.click('nav [data-page="voice"]')
    assert 'Typeless' in text('#shortcutHint')
    page.click('#voiceShortcut-trigger')
    assert page.locator('#voiceShortcut-list [aria-selected=true] svg').is_visible()
    page.keyboard.press('Escape')
    assert page.get_attribute('#voiceShortcut-trigger','aria-expanded')=='false'
    shot('voice4')
    for width, height in [(875, 590), (1060, 686), (1320, 860)]:
        page.set_viewport_size(dict(width=width, height=height))
        for lang in ["en","zh-CN"]:
            page.evaluate("lang=>prefs(lang,'menu')",lang)
            for tab in ("home","link","voice","records","prefs","firmware","keys","screen","agents"):
                page.click(f'nav [data-page="{tab}"]')
                assert page.evaluate("""['#window','#side','#main','#page','.datum','.setting']
                    .every(s=>Array.from(document.querySelectorAll(s)).every(n=>n.scrollWidth<=n.clientWidth+1))"""), (width,lang,tab)
                if lang=="en":
                    assert not page.evaluate(r"/[\u4e00-\u9fa5]/.test(document.querySelector('main').innerText.replace('简体中文',''))"), tab
                    if width==875:
                        shot("en-"+tab)
    assert not errors, errors


if __name__ == "__main__":
    with sync_playwright() as p:
        browser = p.chromium.launch(channel="chrome", headless=True)
        try:
            check(browser.new_page(viewport={"width":1060, "height":686}))
            print("Live UI passed: status, actions, translations, layouts")
        finally:
            browser.close()
