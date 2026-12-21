"""Exercise the staged UI with synthetic metadata only. No app or service required."""
import base64
from pathlib import Path
import struct
import time

STAGE = Path(__file__).resolve().parents[1] / ".build/desktop"


def sample():
    raw = struct.pack("<4B3I", 1, 1, 12, 0, 7, 0xd2000000, 0xd2000519) + b"\xff" * 448
    desk = dict(layer=0, config=base64.b64encode(raw).decode(), revision=7, keyboard="USB",
                pet=12, mode=1, sync="ready", routes=["USB"]*4, wired=True, recording=0,
                screen=True, slot="app1", direct=True, shortcutRoute="USB")
    now = time.time()
    return dict(phase="online", name="DOT-31A7D2", tag="M-4D5E6F", keyboard=True, protocol="DOT2",
                binding="local", verified=True, voiceReady=True, battery=86, batterySource="notify",
                batteryAt=now, statusAt=now, subscribed=True, mtu=247, stale=False, firmware="0.4.3",
                firmwareBuild=2026121606, generation=88, desk=desk, voice=dict(stage="ready", audio="ready"),
                agents=dict(installed=True, feed=[]), history=dict(enabled=False, count=0, locales=["zh_CN"]))


def check(page):
    out = STAGE / "screens"
    out.mkdir(exist_ok=True)
    errors = []
    page.on("pageerror", lambda e: errors.append(str(e)))
    page.add_init_script("""window.mock={revision:1,snapshot:{phase:'stopped'}};
        window.calls=[];
        window.__TAURI__={core:{invoke:async (cmd,args)=>{
            calls.push([cmd,args]);
            if(cmd==='service'){
              if(mock.serviceError)throw mock.serviceError;
              if(!mock.acceptService)return null;
              return {stop:0,app:933,independent:811}[args.action];
            }
            if(cmd==='audio')return mock.audio;
            if(cmd==='history'){
              if(args.action==='page')return mock.rows.filter(r=>r.text.includes(args.value)).slice(args.offset,args.offset+21);
              return args.action==='copy';
            }
            if(cmd==='bridge')return;
            if(cmd==='codex')return mock.confirmHook===true;
            if(cmd==='excerpts')return args.action==='read'?mock.excerptRows:mock.confirmExcerpt===true;
            if(cmd==='configure')return new Promise(resolve=>window.finishSave=resolve);
            if(cmd==='observe')return args.since===mock.revision?{revision:mock.revision,channel:structuredClone(mock.channel),recovery:structuredClone(mock.recovery),service:structuredClone(mock.service)}:structuredClone(mock);
        }}};""")
    page.goto((STAGE / "ui/index.html").as_uri())
    page.wait_for_function("document.querySelector('#guide').textContent.includes('自动重新连接')", timeout=5500)
    page.evaluate("(sample)=>{mock={revision:2,snapshot:sample}}", sample())
    page.wait_for_function("document.querySelector('#percent').textContent==='86%'", timeout=3000)
    assert page.locator('#guide').text_content() == '激活键通过 USB 发送'
    page.screenshot(path=out / "Overview-sample.png")
    page.click('button.item[data-page=link]')
    assert '本次 USB 中断' not in page.inner_text('#linkFacts')
    page.evaluate("""()=>{mock.snapshot.desk.usbHealth={drops:0,lateReads:0}; mock.revision++}""")
    page.wait_for_function("$('linkFacts').textContent.includes('本次 USB 中断')")
    assert page.locator('#linkFacts strong').all_text_contents()[-2:]==['0','0']
    page.screenshot(path=out/'USB-sample.png')
    page.evaluate("""()=>{mock.snapshot.desk.usbHealth={drops:1,reason:'heartbeat',ackAgeMs:1356,pollGapMs:19,lateReads:3};mock.revision++}""")
    page.wait_for_function("$('linkFacts').textContent.includes('心跳超时')")
    assert page.locator('#linkFacts strong').all_text_contents()[-4:]==['1','3','心跳超时','1356 ms']
    page.evaluate("prefs('en',closeMode)")
    assert 'Heartbeat timed out' in page.inner_text('#linkFacts')
    assert page.evaluate("Array.from($('linkFacts').children).every(x=>x.scrollWidth<=x.clientWidth+1)")
    page.screenshot(path=out/'USB-drop-en-sample.png')
    page.evaluate("""()=>{prefs('zh-CN',closeMode);delete mock.snapshot.desk.usbHealth;mock.revision++}""")
    page.wait_for_function("!$('linkFacts').textContent.includes('本次 USB 中断')")
    assert '心跳超时' not in page.inner_text('#linkFacts')
    print('PASS USB health session counts, reason, zero, language switch and removal on missing counters')
    page.click("button.item[data-page=keys]")
    assert page.locator("#board button").count() == 56
    page.screenshot(path=out / "Keymap-sample.png")
    page.click("button.item[data-page=screen]")
    page.wait_for_function("calls.some(([c,v])=>c==='observe'&&v.screen?.[0]===88)", timeout=2600)
    page.evaluate("()=>{Object.assign(mock.snapshot.desk,{wifiUpdate:true,privateScreen:true,wifiBusy:true});mock.revision++}")
    page.wait_for_function("state.desk?.privateScreen && $('sourceCaption').textContent.includes('回传暂停') && calls.at(-1)[1].screen===null",timeout=3000)
    page.wait_for_function("$('previewStatus').textContent.includes('网络设置')")
    page.screenshot(path=out/'Wireless-private-sample.png')
    page.click("button.item[data-page=firmware]")
    page.click("#fwNormal")
    page.wait_for_function("$('normalHint').textContent.includes('Wi-Fi') && $('normalChoose').disabled",timeout=2300)
    page.click("button.item[data-page=screen]")
    page.evaluate("()=>{Object.assign(mock.snapshot.desk,{privateScreen:false,wifiBusy:false});mock.revision++}")
    page.wait_for_function("!state.desk.privateScreen && calls.at(-1)[1].screen?.[0]===88",timeout=3000)
    page.click('[data-mirror="0"]')
    page.click('[data-screen="3"]')
    page.evaluate("openFromTray('about')")
    before = page.get_attribute('#previewLCD','aria-label')
    page.keyboard.press('ArrowDown')
    page.keyboard.press('Escape')
    assert page.evaluate("page==='screen' && !$('aboutDialog').open")
    assert page.get_attribute('#previewLCD','aria-label') == before
    page.click('[data-dir="ArrowUp"]')
    page.wait_for_function("$('previewLCD').getAttribute('aria-label').includes('固件更新')",timeout=2000)
    page.screenshot(path=out/'Wireless-menu-sample.png')
    page.click('[data-dir="Enter"]')
    page.wait_for_function("$('previewLCD').getAttribute('aria-label').includes('更新方式')",timeout=2000)
    page.screenshot(path=out/'Wireless-setup-sample.png')
    page.click('[data-dir="ArrowDown"]')
    page.wait_for_function("$('previewLCD').getAttribute('aria-label').includes('网络名称')",timeout=2000)
    page.click('[data-dir="Escape"]')
    page.evaluate("()=>{delete mock.snapshot.desk.wifiUpdate;mock.revision++}")
    page.wait_for_function("!state.desk.wifiUpdate && !$('previewLCD').getAttribute('aria-label').includes('固件更新')",timeout=2500)
    page.click('[data-mirror="3"]')
    print('PASS Wi-Fi firmware capability, five rows, private view, stream stop/resume and legacy fallback')
    page.click("button.item[data-page=voice]")
    page.wait_for_function("calls.at(-1)[1].screen===null", timeout=3000)
    assert page.locator("#voiceAction").is_disabled()
    page.evaluate("openFromTray('profile',0,88,7)")
    assert page.evaluate("!changed4() && draft4[1]===1")
    assert page.locator("#voice .configActions .primary").is_disabled()
    page.click("button.item[data-page=firmware]")
    for button in ("fwNormal", "fwRescue", "fwFirst"):
        page.click("#" + button)
        assert page.locator("#fwProbe").is_disabled() and page.locator("#onlineAction").is_disabled()
    assert not errors, errors
    assert page.evaluate("calls.every(([c])=>c==='observe')")
    print("PASS fixture UI: stopped guidance, recovery, 56 keys, screen lease, draft and firmware guards")

    page.set_default_timeout(4500)
    page.click('button.item[data-page=home]')
    drags = "calls.filter(([c,a])=>c==='control'&&a.action==='drag').length"
    page.locator('#heading').click()
    page.locator('#side .brand').click()
    assert page.evaluate(drags)==2
    page.mouse.click(22, 14)
    page.locator('#refresh').click()
    page.locator('#heading').click(button='right')
    page.locator('button.item[data-page=home]').click()
    assert page.evaluate(drags)==2
    assert page.evaluate("getComputedStyle($('heading')).userSelect==='none'")
    print('PASS title and brand request dragging, controls, secondary click and traffic lights excluded')
    page.evaluate("""()=>{mock.snapshot.desk.configProtocol='F4/1';mock.revision++;}""")
    page.wait_for_function("window.foveaHost.configSupported()")
    page.click('button.item[data-page=voice]')
    page.locator('#micEditor button', has_text='普通长按').first.click()
    page.wait_for_function("calls.some(([cmd,args])=>cmd==='observe' && args.editing===true)")
    page.locator('#micEditor button', has_text='Fn + Space').click()
    page.click('button.item[data-page=keys]')
    page.click('#board button[data-index="15"]')
    page.click('#mapType-trigger')
    page.get_by_role("option",name="无动作",exact=True).click()
    page.click('#keyActions .primary')
    page.wait_for_function("!!window.finishSave")
    assert page.locator('#keyActions .primary').is_disabled()
    assert "正在写入" in page.locator('#keyActions .sync4').inner_text()
    save = page.evaluate("calls.find(([c])=>c==='configure')[1]")
    assert save['generation']==88 and save['base']==sample()['desk']['config']
    raw=bytearray(base64.b64decode(save['draft']))
    assert len(raw)==464 and raw[1]==0 and raw[10]==1 and raw[46:48]==bytes(2)
    page.evaluate("finishSave('saved')")
    assert page.evaluate("changed4() && rev4()===7")
    assert page.locator('#keyActions .primary').is_disabled()
    raw[4]=8
    page.evaluate("""(config)=>{Object.assign(mock.snapshot.desk,{config,revision:8,sync:'saved',mode:0});
                         mock.revision++;}""",base64.b64encode(raw).decode())
    page.wait_for_function("!changed4() && rev4()===8")
    assert "回读一致" in page.locator('#keyActions .sync4').inner_text()
    page.screenshot(path=out / "Config-verified-sample.png")
    page.click('#resetKey')
    page.click('#keyActions .primary')
    page.wait_for_function("calls.filter(([c])=>c==='configure').length===2")
    page.evaluate("""()=>{mock.snapshot.desk.sync='mismatch';delete mock.snapshot.desk.config;
                         mock.revision++;finishSave('mismatch')}""")
    page.wait_for_function("live4.sync==='mismatch' && !live4.config")
    assert "回读不一致" in page.locator('#keyActions .sync4').inner_text()
    assert page.evaluate("changed4()")
    page.locator('#keyActions button',has_text="重新载入").click()
    page.wait_for_function("calls.filter(([c])=>c==='configure').length===3")
    assert page.evaluate("calls.filter(([c])=>c==='configure').at(-1)[1]")==dict(generation=88)
    raw[4]=9
    page.evaluate("""(config)=>{Object.assign(mock.snapshot.desk,{config,revision:9,sync:'ready'});
                         mock.revision++;finishSave('ready')}""",base64.b64encode(raw).decode())
    page.wait_for_function("!changed4() && rev4()===9")
    page.click('#resetKey')
    page.evaluate("""()=>{mock.snapshot.generation++;mock.revision++}""")
    page.wait_for_function("state.generation===89")
    assert page.locator('#keyActions .primary').is_disabled() and page.evaluate('changed4()'), page.evaluate(
        "[state.generation,owner4,changed4(),rev4(),$('keyActions').textContent]")
    assert not errors, errors
    print("PASS config capability, voice + key draft, receipt vs full readback, mismatch, reload, stale owner")

    page.click('button.item[data-page=agents]')
    feed=[dict(source=1,state=s,tool=t,at=time.time()-i*18) for i,(s,t) in enumerate(
        [(2,'Shell'),(1,'Edit'),(4,'Read'),(3,''),(5,'Search')])]
    page.evaluate("(feed)=>{mock.snapshot.agents.feed=feed;mock.revision++}",feed)
    page.wait_for_function("$('agentStatus').textContent==='待确认'")
    assert page.locator('#clearEvents').is_disabled()
    page.evaluate("()=>{mock.snapshot.agents.protocol='A1';mock.revision++}")
    page.wait_for_function("!$('clearEvents').disabled")
    assert page.locator('#connectAgent').is_disabled() and page.locator('#excerpts').is_disabled()
    assert page.locator('#agentLog .event4').count()==5
    assert 'Shell' in page.locator('#agentLog').inner_text()
    assert '回复正文' in page.locator('#agentPrivacy').inner_text()
    page.screenshot(path=out / "Codex-sample.png")
    preserved=page.evaluate("[toB64(draft4),changed4(),calls.filter(([c])=>c!=='observe').length]")
    keyed=[dict(e,task=task) for e,task in zip(feed,[0x1357,0x1587,0x1357,0x1587,0x2146])]
    page.evaluate("(feed)=>{mock.snapshot.agents.feed=feed;mock.snapshot.desk.agentTasks=true;mock.revision++}",keyed)
    page.wait_for_function("$('agentCounts').textContent==='1 运行中 · 1 待确认'")
    assert page.locator('#agentLog details').count()==3
    assert page.locator('#agentLog details').first.locator('.event4').count()==2
    page.click('#agentLog details:nth-child(2) summary')
    assert '请在 Codex' in page.inner_text('#agentLog')
    page.screenshot(path=out / "Codex-tasks-sample.png")
    page.click("button.item[data-page=screen]")
    page.click('[data-mirror="0"]')
    page.click('[data-screen="1"]')
    def lcd(): return page.get_attribute('#previewLCD','aria-label')
    assert 'Codex 1 运行中' in lcd(), lcd()
    page.click('[data-dir="Enter"]')
    assert '#1587' in lcd(),lcd()
    page.click('[data-dir="ArrowDown"]')
    page.click('[data-dir="Enter"]')
    assert '#1357' in lcd() and 'Shell' in lcd() and 'Codex' in page.inner_text('#osHelp')
    page.click('[data-dir="Enter"]')
    assert '#1357' in lcd(),lcd()
    assert preserved==page.evaluate("[toB64(draft4),changed4(),calls.filter(([c])=>c!=='observe').length]")
    page.click('[data-dir="ArrowDown"]')
    assert 'Read' in lcd()
    page.click('[data-dir="Escape"]')
    assert '#1357' in lcd()
    page.click('[data-dir="Escape"]')
    assert 'Codex 1 运行中' in lcd()
    page.click('[data-screen="2"]')
    page.click('[data-dir="Enter"]')
    assert '→' in lcd(),lcd()
    assert page.evaluate("$('previewLCD').toDataURL()===$('deviceLCD').toDataURL()")
    page.click('[data-dir="Escape"]')
    page.click("button.item[data-page=agents]")
    page.evaluate("(feed)=>{mock.snapshot.agents.feed=feed;delete mock.snapshot.desk.agentTasks;mock.revision++}",feed)
    page.wait_for_function("!$('agentCounts').textContent")
    print("PASS task counts, running first, task log, read-only question, back stack, keyboard and mirrored LCD")
    page.click('#clearEvents')
    assert page.evaluate("calls.filter(([c])=>c==='clear_agents')")==[['clear_agents',{'generation':89}]]
    assert page.locator('#agentLog .event4').count()==5
    page.evaluate("()=>{mock.snapshot.agents.feed=[];mock.revision++}")
    page.wait_for_function("$('clearEvents').disabled && !$('agentLog').querySelector('.event4')")
    assert not errors,errors
    print("PASS Codex activity, five states, read-only legacy, cleared only on observed snapshot")
    page.evaluate("""()=>{Object.assign(mock.snapshot.agents,{adapter:'legacy',canManage:true,error:false});mock.revision++}""")
    page.wait_for_function("!$('migrateAgent').hidden && !$('connectAgent').disabled")
    page.screenshot(path=out / 'Codex-migrate-sample.png')
    page.click('#migrateAgent')
    assert page.evaluate("calls.filter(([c])=>c==='codex').at(-1)[1]")==dict(action='migrate',adapter='legacy')
    assert page.evaluate("!$('migrateAgent').disabled && state.agents.adapter==='legacy'")
    page.evaluate("mock.confirmHook=true")
    page.click('#migrateAgent')
    page.evaluate("window.foveaHost.send('agents:migrate')")
    assert page.evaluate("calls.filter(([c])=>c==='codex').length===2 && $('connectAgent').disabled")
    page.evaluate("()=>{mock.snapshot.agents.adapter='native';mock.revision++}")
    page.wait_for_function("$('migrateAgent').hidden && !$('connectAgent').disabled")
    page.click('#connectAgent')
    assert page.evaluate("calls.filter(([c])=>c==='codex').at(-1)[1]")==dict(action='remove',adapter='native')
    page.evaluate("()=>{Object.assign(mock.snapshot.agents,{adapter:'off',installed:false});mock.revision++}")
    page.wait_for_function("$('connectAgent').textContent.includes('接入 Codex') && !$('connectAgent').disabled")
    page.click('#connectAgent')
    assert page.evaluate("calls.filter(([c])=>c==='codex').at(-1)[1]")==dict(action='install',adapter='off')
    page.evaluate("()=>{Object.assign(mock.snapshot.agents,{adapter:'invalid',error:true});mock.revision++}")
    page.wait_for_function("$('connectAgent').disabled && $('agentStatus').textContent.includes('配置')")
    page.evaluate("window.foveaHost.send('agents:install')")
    assert page.evaluate("calls.filter(([c])=>c==='codex').length===4")
    page.evaluate("()=>{Object.assign(mock.snapshot.agents,{adapter:'native',error:false,installed:true,canManage:false});mock.revision++}")
    page.wait_for_function("state.agents.canManage===false")
    assert page.locator('#connectAgent').is_disabled()
    assert not errors,errors
    print("PASS Codex registration: explicit install, migrate, remove, cancellation, stale and mismatched service")
    page.evaluate("""()=>{Object.assign(mock.snapshot.agents,{canManage:true,canExcerpt:true,excerpts:false,
          revision:32,feed:[{source:1,state:4,tool:'',at:Date.now()/1000}]});mock.revision++}""")
    page.wait_for_function("!$('excerpts').disabled")
    page.click('#excerpts')
    assert page.evaluate("calls.filter(([c])=>c==='excerpts').at(-1)[1].action==='on' && !state.agents.excerpts")
    page.evaluate("mock.confirmExcerpt=true")
    page.click('#excerpts')
    assert page.locator('#excerpts').is_disabled()
    page.evaluate("""()=>{mock.excerptRows=['<b>合成回复</b>'];mock.snapshot.agents.excerpts=true;mock.revision++}""")
    page.wait_for_function("$('agentLog').textContent.includes('<b>合成回复</b>')")
    assert not page.locator('#agentLog b').count()
    page.click('button.item[data-page=home]')
    assert '合成回复' not in page.locator('#agentLog').text_content()
    page.click('button.item[data-page=agents]')
    page.wait_for_function("$('agentLog').textContent.includes('合成回复')")
    page.click('#excerpts')
    assert page.evaluate("calls.filter(([c])=>c==='excerpts').at(-1)[1].action==='off'")
    page.evaluate("""()=>{Object.assign(mock.snapshot.agents,{excerpts:false,revision:33,feed:[]});mock.revision++}""")
    page.wait_for_function("!state.agents.excerpts && !$('agentLog').textContent.includes('合成回复')")
    assert not errors,errors
    print('PASS excerpt consent, cancellation, visible page only, literal text, cleanup and revocation')

    page.click('button.item[data-page=firmware]')
    page.click('#fwNormal')
    page.evaluate("""()=>{mock.channel={stage:'idle',track:'preview',configured:false}}""")
    page.wait_for_function("window.foveaHost.downloads() && !$('onlineAction').disabled")
    page.click('#onlineAction')
    page.evaluate("mock.channel.configured=true")
    page.wait_for_function("$('onlineAction').dataset.action==='check'")
    # The native poll normally trails a click by up to 300 ms. Leaving
    # during that gap must revoke the check, even while the UI says idle.
    for next_page in ["goPage('home')","$('fwRescue').click()"]:
        result=page.evaluate("""()=>{const start=calls.length;
            $('onlineAction').click();""" + next_page + """;
            return calls.slice(start).filter(([c])=>c==='channel').map(([,v])=>v.action)}""")
        assert result==['check','cancel'],result
        page.click('button.item[data-page=firmware]')
        page.click('#fwNormal')
    print('PASS leaving firmware or switching mode cancels a check before the first observer refresh')
    page.click('#onlineAction')
    page.evaluate("Object.assign(mock.channel,{stage:'found',version:'0.4.4',build:2026121607,bytes:1218176})")
    page.wait_for_function("$('onlineAction').dataset.action==='download'")
    page.click('#onlineAction')
    page.evaluate("Object.assign(mock.channel,{stage:'downloading',progress:42})")
    page.wait_for_function("$('normalProgress').value===42")
    assert page.locator('#normalChoose').is_disabled()
    sources_y=page.locator('.fwSources').bounding_box()['y']
    page.screenshot(path=out / 'Firmware-download-sample.png')
    page.evaluate("Object.assign(mock.channel,{stage:'verified',progress:100})")
    page.wait_for_function("$('onlineAction').dataset.action==='export'")
    assert '不会写入' in page.locator('#normalHint').inner_text()
    assert page.locator('.fwSources').bounding_box()['y']==sources_y
    print('PASS source controls stay at y =',sources_y,'during download and after verification')
    page.screenshot(path=out / 'Firmware-verified-sample.png')
    page.click('#onlineAction')
    page.click('#normalChoose')
    page.evaluate("window.foveaHost.send('update:review')")
    page.evaluate("window.foveaHost.send('firmware:install')")
    page.click('#fwRescue')
    assert page.locator('#fwProbe').is_disabled()
    expected=['source','check','cancel','check','cancel','check','download','export','choose','cancel']
    assert page.evaluate("calls.filter(([c])=>c==='channel').map(([,v])=>v.action)")==expected
    assert not errors,errors
    print('PASS source, manual check, explicit download, progress, export, local check, cancel, no install')

    page.click('#fwNormal')
    page.evaluate("""()=>{Object.assign(mock.snapshot.desk,{updateProtocol:'U1',usbSession:8309});
                        mock.revision++}""")
    page.wait_for_function("$('onlineAction').dataset.action==='review'")
    page.click('#onlineAction')
    assert page.evaluate("calls.filter(([c])=>c==='channel').at(-1)")==['channel',dict(action='review')]
    page.evaluate("""()=>{mock.channel.stage='idle'; mock.snapshot.update={
        version:'0.4.4', build:2026121607, stage:'confirm', total:1218048}; mock.revision++}""")
    page.wait_for_function("$('normalStatus').textContent.includes('按回车')")
    assert not page.evaluate("window.foveaHost.configSupported()")
    assert all(page.locator('#'+b).is_disabled() for b in ['fwFirst','fwRescue','normalChoose','onlineAction','onlineSource'])
    page.screenshot(path=out / 'Firmware-confirm-sample.png')
    for stage, count, percent in [('write', 511680, 42), ('verify', 860160, 70)]:
        page.evaluate("""(params)=>{Object.assign(mock.snapshot.update,params);mock.revision++}""",
                      dict(stage=stage, bytes=count, percent=percent))
        page.wait_for_function("pct=>$('normalProgress').value===pct", arg=percent)
        assert f'{count:,} / 1,218,048' in page.locator('#normalHint').inner_text()
        assert page.locator('.fwSources').bounding_box()['y']==sources_y
        page.screenshot(path=out / f'Firmware-{stage}-sample.png')
    page.evaluate("""()=>{mock.snapshot.update.stage='restart';mock.snapshot.phase='searching';
        window.connected=mock.snapshot.desk; delete mock.snapshot.desk; mock.revision++}""")
    page.wait_for_function("$('normalStatus').textContent.includes('等待重启')")
    assert page.locator('#fwRescue').is_disabled()
    page.evaluate("""()=>{Object.assign(mock.snapshot,{phase:'online',desk:connected,generation:90,
        firmware:'0.4.4',firmwareBuild:2026121607}); Object.assign(connected,{slot:'app0',usbSession:8310}); mock.revision++}""")
    page.wait_for_function("state.generation===90")
    assert '等待重启' in page.locator('#normalStatus').inner_text()
    page.evaluate("""()=>{Object.assign(mock.snapshot.update,{stage:'error',reason:'configuration'}); mock.revision++}""")
    page.wait_for_function("$('normalHint').textContent.includes('配置与更新前不一致')")
    page.evaluate("""()=>{mock.snapshot.update.reason='busy';mock.snapshot.desk.wifiBusy=true;mock.revision++}""")
    page.wait_for_function("$('normalHint').textContent.includes('Wi-Fi') && $('normalChoose').disabled")
    page.evaluate("""()=>{delete mock.snapshot.desk.wifiBusy;mock.snapshot.update.stage='complete';mock.revision++}""")
    page.wait_for_function("$('normalStatus').textContent==='更新完成'")
    assert page.locator('#normalFlow .done').count()==4
    assert page.evaluate("window.foveaHost.configSupported()")
    assert not errors,errors
    page.screenshot(path=out / 'Firmware-complete-sample.png')
    print('PASS U1 review, transfer interlocks, byte progress, reconnect waits for owner, config mismatch and verified completion')

    page.click('button.item[data-page=voice]')
    page.evaluate("""(desk)=>{delete mock.snapshot.update;mock.snapshot.voiceReady=false;
        mock.snapshot.desk={...desk,configProtocol:'F4/1'};syncDraft4(mock.snapshot.desk,true);
        mock.snapshot.voice={protocol:'V1',enabled:false,capacity:true,stage:'idle',audio:'missingDriver'};
        mock.audio='missingDriver';mock.revision++}""",sample()['desk'])
    page.wait_for_function("!$('driver').hidden&&!$('driver').disabled")
    assert 'BlackHole' in page.locator('#driver').inner_text()
    assert page.locator('#voiceAction').is_disabled()
    page.screenshot(path=out / 'Voice-driver-sample.png')
    page.click('#driver')
    page.evaluate("mock.audio='conflict'")
    page.click('#recheck')
    page.wait_for_function("$('driver').hidden && $('audioHint').textContent.includes('冲突')")
    page.evaluate("window.foveaHost.send('audio:create')")
    assert page.evaluate("calls.filter(([c])=>c==='audio').length")==2
    page.evaluate("mock.audio='missingChannel'")
    page.click('#recheck')
    page.wait_for_function("!$('driver').hidden && $('driver').textContent.includes('创建')")
    page.evaluate("mock.audio='ready'")
    page.click('#driver')
    page.wait_for_function("$('driver').hidden && !$('channelName').hidden")
    assert page.evaluate("calls.filter(([c])=>c==='audio').map(([,a])=>a.action)")==['install','check','check','create']
    assert page.locator('#voiceAction').is_disabled()
    page.evaluate("()=>{mock.snapshot.voice.audio='ready';mock.revision++}")
    page.wait_for_function("!$('voiceAction').disabled")
    for error, hint in [('output','无法启动音频输出'), ('stream','音频输出已中断'), ('mtu','蓝牙数据包太小')]:
        page.evaluate("""error=>{Object.assign(mock.snapshot.voice,{error,capacity:error!=='mtu'});mock.revision++}""",error)
        page.wait_for_function("hint=>$('bridgeHint').textContent.includes(hint)",arg=hint)
        assert page.locator('#voiceAction').is_disabled() == (error=='mtu')
        assert page.evaluate("calls.every(([c])=>c!=='bridge')")
        if error=='output':
            page.screenshot(path=out / "Voice-retry-sample.png")
    page.evaluate("()=>{delete mock.snapshot.voice.error;mock.snapshot.voice.capacity=true;mock.revision++}")
    page.wait_for_function("!$('voiceAction').disabled")
    page.click('#voiceAction')
    page.evaluate("window.foveaHost.send('voice:start')")
    assert page.locator('#voiceAction').is_disabled()
    assert page.evaluate("calls.filter(([c])=>c==='bridge')")==[['bridge',dict(enable=True,generation=90)]]
    page.evaluate("""()=>{mock.snapshot.generation++;mock.snapshot.voiceReady=true;
        Object.assign(mock.snapshot.voice,{enabled:true,stage:'speaking'});mock.revision++}""")
    page.wait_for_function("$('bridgeState').textContent.includes('传输语音')")
    assert page.locator('#voiceAction').is_disabled() and page.locator('#recheck').is_disabled()
    page.evaluate("()=>{mock.snapshot.voice.stage='draining';mock.revision++}")
    page.wait_for_function("$('bridgeState').textContent.includes('收尾')")
    assert page.locator('#voiceAction').is_disabled()
    page.evaluate("()=>{mock.snapshot.voice.stage='ready';mock.revision++}")
    page.wait_for_function("!$('voiceAction').disabled && $('voiceAction').textContent.includes('暂停')")
    for route, hint in [('unavailable','请检查键盘连接'), ('checking','正在核对激活键路径'),
                        ('audioOnly','仅音频'), ('BLE','激活键通过蓝牙发送'), ('USB','激活键通过 USB 发送')]:
        page.evaluate("route=>{mock.snapshot.desk.shortcutRoute=route;mock.revision++}",route)
        page.wait_for_function("hint=>$('voiceHint').textContent.includes(hint)",arg=hint)
        assert not page.locator('#voiceAction').is_disabled()
        assert page.locator('#voiceDot').is_hidden() == (route in ('checking','unavailable'))
    print('PASS confirmed shortcut routes, audio-only, output retry and MTU block')
    page.screenshot(path=out / 'Voice-ready-sample.png')
    page.click('#voiceAction')
    assert page.evaluate("calls.filter(([c])=>c==='bridge').at(-1)")==['bridge',dict(enable=False,generation=91)]
    page.evaluate("""()=>{mock.snapshot.generation++;mock.snapshot.voiceReady=false;
        Object.assign(mock.snapshot.voice,{enabled:false,stage:'idle'});mock.revision++}""")
    page.wait_for_function("!$('voiceAction').disabled && $('voiceAction').textContent.includes('启用')")
    assert not errors,errors
    print('PASS Core Audio checks, driver setup, conflict, creation, service refresh, V1 start/pause, duplicate and active speech guards')
    page.click('button.item[data-page=records]')
    assert page.locator('#historySwitch').is_disabled()
    assert not page.evaluate("calls.some(([c])=>c==='history')")
    page.evaluate("""()=>{mock.snapshot.history={protocol:'H1',enabled:false,count:0,locales:[],
        revision:'0123456789abcdef'};mock.revision++}""")
    page.wait_for_function("state.history?.protocol==='H1' && $('recognizerMenu').textContent.includes('重新检测')")
    assert page.locator('#historySwitch').is_disabled()
    page.click('#recognizerMenu button')
    assert page.evaluate("calls.filter(([c])=>c==='history').at(-1)[1].action")=='check'
    page.evaluate("""()=>{mock.snapshot.history.locales=['zh_CN','zh_TW'];mock.revision++}""")
    page.wait_for_function("!$('historySwitch').disabled")
    page.click('#historySwitch')
    assert page.evaluate("calls.filter(([c])=>c==='history').at(-1)[1]")==dict(action='enable',revision='0123456789abcdef',value='zh_CN',offset=0)
    assert page.locator('#historySwitch').get_attribute('aria-checked')=='false'
    page.evaluate("""()=>{mock.rows=['今天天气很好，我们一起去公园散步。','周五下午三点，检查键盘的四层映射。','测试一二三。'].map((text,i)=>({
        id:(i+1).toString().padStart(32,'0'),device:'DOT-31A7D2',time:1797486330-i*1170,duration:[3952,5100,1980][i],
        mode:i===1?0:1,locale:'zh_CN',text}));
        Object.assign(mock.snapshot.history,{count:3,enabled:true,locale:'zh_CN',revision:'abcdef0123456789'});mock.revision++}""")
    page.wait_for_function("$('historyRows').children.length===3")
    page.evaluate("Promise.all($('historySwitch').getAnimations({subtree:true}).map(a=>a.finished))")
    page.screenshot(path=out / 'History-sample.png')
    assert page.locator('#cardRow').is_hidden()
    card=lambda status: page.evaluate("status=>{mock.snapshot.history.card=status;mock.revision++}",status)
    for status in ['unsupported','cable']:
        card(status)
        page.wait_for_function("s=>state.history.card===s && $('cardSwitch').disabled",arg=status)
        assert page.locator('#cardRow').is_visible()
        assert '不会移除' in page.locator('#logStatus').inner_text()
    page.evaluate("""()=>{mock.snapshot.verified=false;mock.snapshot.history.card='unsupported';mock.revision++}""")
    page.wait_for_function("!state.verified && state.history.card==='unsupported'")
    assert '连接并验证' in page.locator('#cardHint').inner_text()
    assert '不会移除' in page.locator('#logStatus').inner_text()
    page.evaluate("""()=>{mock.snapshot.verified=true;mock.revision++}""")
    card('off')
    page.wait_for_function("!$('cardSwitch').disabled")
    page.click('#cardSwitch')
    assert page.evaluate("calls.filter(([c])=>c==='history').at(-1)[1]")==dict(action='cardOn',revision='abcdef0123456789',value='',offset=0)
    assert page.locator('#cardSwitch').get_attribute('aria-checked')=='false'
    for status in ['checking','ready','sending','saved']:
        card(status)
        page.wait_for_function("""s=>state.history.card===s && $('cardSwitch').getAttribute('aria-checked')==='true'""",arg=status)
        assert page.locator('#cardSwitch').get_attribute('aria-busy')==str(status=='checking').lower()
    assert 'FOVEA' in page.locator('#cardHint').inner_text()
    assert '不会移除' in page.locator('#logStatus').inner_text()
    page.evaluate("Promise.all($('cardSwitch').getAnimations({subtree:true}).map(a=>a.finished))")
    page.screenshot(path=out/'Card-sample.png')
    page.click('button.item[data-page=voice]')
    page.evaluate("window.beforeCard=calls.filter(([c])=>c==='history').length")
    for status,note in [('checking','正在检查'),('ready','同时保存'),('sending','正在写入'),
                        ('saved','副本已校验'),('full','复制已停止'),('cable','重启设备服务')]:
        card(status)
        page.wait_for_function("s=>state.history.card===s",arg=status)
        assert note in page.locator('#voiceLogHint').inner_text()
    card('saved')
    page.wait_for_function("state.history.card==='saved'")
    assert page.evaluate("!$('historyRows').children.length && calls.filter(([c])=>c==='history').length===beforeCard")
    page.click('button.item[data-page=records]')
    page.wait_for_function("$('historyRows').children.length===3")
    print('PASS H1 storage hint follows C1 without reading history, disconnected ADV keeps deletion scope')
    page.click('#cardSwitch')
    assert page.evaluate("calls.filter(([c])=>c==='history').at(-1)[1].action")=='cardOff'
    for status,hint in [('missing','无法读取'),('readOnly','不可写'),('changed','已更换'),('full','空间不足'),('failed','未能确认'),('busy','繁忙'),('interrupted','中断')]:
        card(status)
        page.wait_for_function("s=>state.history.card===s && $('cardSwitch').getAttribute('aria-checked')==='false'",arg=status)
        assert hint in page.locator('#cardHint').inner_text()
        assert not page.locator('#cardSwitch').is_disabled()
    page.set_viewport_size({'width':940, 'height':640})
    page.evaluate("prefs('en',closeMode)")
    card('changed')
    page.wait_for_function("$('cardHint').textContent.includes('Card changed')")
    assert page.evaluate("$('records').scrollWidth<=$('records').clientWidth")
    page.screenshot(path=out/'Card-en-sample.png')
    page.click('button.item[data-page=voice]')
    assert 'SD card copies stopped' in page.locator('#voiceLogHint').inner_text()
    card('sending')
    page.wait_for_function("$('voiceLogHint').textContent.includes('Writing to the SD card')")
    assert page.evaluate("$('voice').scrollWidth<=$('voice').clientWidth")
    page.locator('#voiceLogHint').scroll_into_view_if_needed()
    page.screenshot(path=out/'Voice-card-en-sample.png')
    page.click('button.item[data-page=records]')
    page.evaluate("prefs('zh-CN',closeMode)")
    page.set_viewport_size({'width':1128,'height':700})
    card('off')
    print('PASS C1 SD opt-in, cancel, disable, receipt, old firmware, USB, seven faults and bilingual layouts')
    page.fill('#findRecord','公园')
    page.wait_for_function("$('historyRows').children.length===1")
    page.click('#historyRows .logAction button:first-child')
    page.wait_for_function("$('logStatus').textContent.includes('已复制')")
    page.click('#historyRows .logAction button:last-child')
    page.click('#clearLogs')
    assert page.evaluate("calls.filter(([c])=>c==='history').slice(-3).map(([,v])=>v.action)")==['copy','delete','clear']
    assert page.evaluate("calls.filter(([c])=>c==='history').at(-3)[1].value")==('0'*31+'1')
    assert page.locator('#historyRows .logEntry').count()==1
    page.click('button.item[data-page=voice]')
    assert page.evaluate("!$('historyRows').children.length && !$('findRecord').value")
    page.click('#voiceHistorySwitch')
    assert page.evaluate("calls.filter(([c])=>c==='history').at(-1)[1].action")=='off'
    page.evaluate("""()=>{Object.assign(mock.snapshot.history,{enabled:false,revision:'abcdef012345678a'});
        mock.rows[0].text='<b>只显示文字</b>';mock.revision++}""")
    page.wait_for_function("!state.history.enabled")
    page.click('button.item[data-page=records]')
    page.wait_for_function("$('historyRows').textContent.includes('<b>只显示文字</b>')")
    assert page.locator('#cardSwitch').is_disabled()
    assert '先开启' in page.locator('#cardHint').inner_text()
    assert page.locator('#historyRows b').count()==0
    page.evaluate("""()=>{delete mock.snapshot.history.protocol;mock.revision++}""")
    page.wait_for_function("!$('historyRows').children.length && $('historySwitch').disabled")
    assert not errors,errors
    print('PASS H1 opt-in, locale check, readback, search, copy by ID, cancellation, clearing on exit, legacy lock')
    page.click('button.item[data-page=link]')
    page.evaluate("""()=>{mock.snapshot={phase:'online',name:'DOT-31A7D2',generation:107,verified:false,
        protocol:'DOT2',binding:'window',statusAt:Date.now()/1000,voiceReady:false,voice:{stage:'idle'}};mock.revision++}""")
    page.wait_for_function("state.generation===107 && $('pairAction').disabled")
    page.evaluate("send('voice:bind')")
    assert not page.evaluate("calls.some(([c])=>c==='pair')")
    page.evaluate("()=>{Object.assign(mock.snapshot.voice,{pairProtocol:'B1',pairTicket:42});mock.revision++}")
    page.wait_for_function("!$('pairAction').disabled")
    page.click('#pairAction')
    page.evaluate("send('voice:bind')")
    assert page.evaluate("calls.filter(([c])=>c==='pair')")==[['pair',dict(generation=107,ticket=42,cancel=False)]]
    assert page.locator('#pairAction').is_disabled()
    page.evaluate("""()=>{mock.snapshot.binding='pending';
      Object.assign(mock.snapshot.voice,{stage:'pairing',pairTag:'M-4D5E6F',remaining:51});mock.revision++}""")
    page.wait_for_function("$('pairTitle').textContent.includes('M-4D5E6F') && !$('pairAction').disabled")
    assert page.evaluate("!$('linkFacts').textContent.match(/undefined|NaN|定时读取/) && !$('pairTitle').textContent.includes('51')")
    assert 'M-4D5E6F · 待确认' in page.locator('#linkFacts').text_content()
    assert not page.evaluate("window.foveaHost.configSupported()")
    page.screenshot(path=out / 'Pairing-sample.png')
    page.click('#pairAction')
    assert page.evaluate("calls.filter(([c])=>c==='pair').at(-1)[1]")==dict(generation=107,ticket=42,cancel=True)
    page.evaluate("""()=>{mock.snapshot.voice={pairProtocol:'B1',stage:'idle'};mock.revision++}""")
    page.wait_for_function("!$('link').textContent.includes('M-4D5E6F') && $('pairHint').textContent.includes('Esc') && $('pairAction').disabled")
    page.evaluate("""()=>{mock.snapshot={phase:'offline'};mock.revision++}""")
    page.wait_for_function("$('pairRow').hidden")
    assert not errors,errors
    print('PASS B1 explicit pairing, legacy guard, request debounce, pending ID, stop waiting, Esc and disconnect')
    assert not page.evaluate("calls.some(([c])=>c==='rom')")
    page.evaluate("mock.recovery={stage:'idle',session:0}")
    page.click('button.item[data-page=firmware]')
    page.click('#fwFirst')
    page.wait_for_function("!$('fwProbe').disabled")
    page.click('#fwProbe')
    assert page.evaluate("calls.filter(([c])=>c==='rom').at(-1)[1]")==dict(action='first',session=0)
    page.evaluate("mock.recovery={stage:'inspect',session:1,mode:'first'}")
    page.wait_for_function("$('fwProbe').textContent==='取消检查' && !$('fwProbe').disabled")
    page.click('#fwRescue')
    assert page.evaluate("calls.filter(([c])=>c==='rom').at(-1)[1]")==dict(action='cancel',session=1)
    page.evaluate("mock.recovery.stage='cancelled'")
    page.wait_for_function("!$('fwProbe').disabled")
    page.click('#fwProbe')
    assert page.evaluate("calls.filter(([c])=>c==='rom').at(-1)[1]")==dict(action='inspect',session=1)
    page.evaluate("""mock.recovery={stage:'review',mode:'rescue',session:2,source:'app',
      current:'Fovea ADV 0.4.3',port:'/dev/cu.usbmodem101',chip:'ABCD0123',slot:'app1',options:[
      {action:'update',target:'Fovea ADV 0.4.3 · 2026121606',parts:[{range:'0x340000–0x48DFFF',size:1366768,
      sha:'4f034d3c04d9b999ba839ba1550a235d7aa8b77c08b77b8ab77967661855cc3d'}]},
      {action:'rollback',target:'DOT ADV R2',parts:[{range:'0x340000–0x46CFFF',size:1231040,
      sha:'2bda25dd91b180b3082177958b57b2a1c86d47bb907b9842e17fdd780b3a88ac'}]},
      {action:'restore',target:'M5Stack User Demo V0.3',parts:[{range:'0x0000–0x290FFF',size:2690480,
      sha:'7bb1532427c875445b16186b6139afa371f67ddbdc83ae5bfe4a9089c7883b74'}]}]}""")
    page.wait_for_function("!$('fwConfirm').disabled && $('fwRisk').textContent.includes('app1')")
    assert page.locator('#sideLink').inner_text()=='USB ROM'
    assert page.locator('#fwDevice').is_hidden()
    page.screenshot(path=out / 'Rescue-sample.png')
    page.click('#fwOptions button:last-child')
    page.wait_for_timeout(410)
    assert '覆盖配对' in page.locator('#fwRisk').inner_text()
    assert page.locator('#fwParts code').inner_text().startswith('7bb15324')
    page.evaluate("send('firmware:install');send('firmware:update');send('firmware:write')")
    assert len(page.evaluate("calls.filter(([c])=>c==='rom')"))==3
    page.click('#fwConfirm')
    page.evaluate("send('firmware:restore')")
    assert page.evaluate("calls.filter(([c])=>c==='rom').slice(3)")==[['rom',dict(action='restore',session=2)]]
    page.evaluate("mock.recovery={stage:'write',mode:'rescue',percent:72,session:2}")
    page.wait_for_function("$('fwProgress').value===72 && $('fwFirst').disabled")
    page.click('button.item[data-page=home]')
    assert page.locator('#firmware').is_visible()
    page.evaluate("mock.recovery={stage:'verified',mode:'rescue',action:'restore',target:'M5Stack User Demo V0.3',session:2,reset:false}")
    page.wait_for_function("$('fwNote').textContent.includes('SCAN') && $('fwNote').textContent.includes('RST')")
    assert page.locator('#sideLink').inner_text()!='USB ROM'
    assert not errors,errors
    print('PASS ROM mode separation, session cancellation, immutable plan, no raw writes, progress and manual RST')

    # The app may still be observing a previous version or a command-line owner.
    assert page.locator('#serviceManager').is_hidden()
    page.click('button.item[data-page=home]')
    page.evaluate("""()=>{mock.snapshot={phase:'stopped'};mock.revision++;
      mock.service={protocol:'S1',mode:'stopped',installed:true,ticket:7,busy:false,changing:false}}""")
    page.wait_for_function("!$('toService').hidden && $('toVoice').hidden && $('guide').textContent.includes('偏好设置')")
    page.evaluate("openFromTray('prefs',-1,-1,-1)")
    assert page.locator('#serviceLifetime').is_visible() and not page.evaluate("calls.some(([c])=>c==='service')")
    page.click('button.item[data-page=home]')
    page.click('#toService')
    page.wait_for_function("!$('prefs').hidden && !$('serviceAction').disabled")
    assert page.locator('#serviceApp').get_attribute('aria-pressed')=='true'
    page.click('#serviceIndependent')
    assert page.locator('#serviceIndependent').get_attribute('aria-pressed')=='true'
    assert '重新打开' in page.locator('#lifetimeNote').inner_text()
    page.screenshot(path=out / 'Service-sample.png')
    page.set_viewport_size({'width':940, 'height':640})
    page.click('button[data-lang=en]')
    page.wait_for_function("$('serviceAction').textContent==='Start service'")
    assert page.evaluate("$('prefs').scrollWidth<=$('prefs').clientWidth")
    assert page.evaluate("$('quit').getBoundingClientRect().bottom<=innerHeight")
    page.screenshot(path=out / 'Service-en-sample.png')
    page.click('button[data-lang="zh-CN"]')
    page.set_viewport_size({'width':1128,'height':700})
    requests = "calls.filter(([c])=>c==='service').map(([,a])=>a)"
    assert not page.evaluate(requests)
    page.click('#serviceAction')  # cancel
    assert page.evaluate(requests)==[dict(action='independent',ticket=7)]
    assert page.locator('#serviceState').inner_text()=='未运行'
    page.evaluate("mock.serviceError='occupied'")
    page.click('#serviceAction')
    page.wait_for_function("$('serviceNote').textContent.includes('其他程序')")
    page.evaluate("delete mock.serviceError;mock.acceptService=true")
    page.click('#serviceAction')
    page.wait_for_timeout(380)
    assert page.locator('#serviceAction').is_disabled() and page.locator('#quit').is_disabled()
    assert page.locator('#serviceState').inner_text()=='正在启动'
    page.evaluate("$('serviceAction').click()")
    assert len(page.evaluate(requests))==3
    page.evaluate("""()=>{mock.service.mode='independent';mock.service.ticket=811;
      mock.snapshot={phase:'searching'};mock.revision++}""")
    page.wait_for_function("$('serviceAction').textContent==='停止服务' && !$('serviceAction').disabled")
    assert page.locator('#serviceLifetime').is_hidden() and page.locator('#quit').is_enabled()
    assert page.locator('#serviceState').inner_text()=='独立运行'
    page.screenshot(path=out / 'Service-running-sample.png')
    page.evaluate('mock.service.busy=true')
    page.wait_for_function("$('serviceAction').disabled && $('serviceNote').textContent.includes('设备正在工作')")
    page.evaluate("$('serviceAction').click();mock.service.busy=false")
    page.wait_for_function("!$('serviceAction').disabled")
    assert len(page.evaluate(requests))==3
    page.click('#serviceAction')
    assert page.evaluate(requests)[-1]==dict(action='stop',ticket=811)
    assert page.locator('#serviceState').inner_text()=='正在停止'
    page.evaluate("mock.service.mode='stopped';mock.service.ticket=9;mock.snapshot={phase:'stopped'};mock.revision++")
    page.wait_for_function("!$('serviceApp').disabled && !$('serviceLifetime').hidden")
    page.click('#serviceApp')
    page.click('#serviceAction')
    assert page.evaluate(requests)[-1]==dict(action='app',ticket=9)
    page.evaluate("mock.service.mode='app';mock.service.ticket=933")
    page.wait_for_function("$('serviceState').textContent==='随应用运行' && !$('serviceAction').disabled")
    assert '当前操作结束' in page.locator('#quitTitle + p').inner_text()
    page.evaluate("mock.service.mode='stopped';mock.service.ticket=12")
    page.wait_for_function("!$('serviceApp').disabled")
    page.click('#serviceAction')
    page.evaluate("mock.service.mode='app';mock.service.ticket=934")
    page.wait_for_function("$('serviceNote').textContent.includes('服务已更换')")
    page.evaluate("mock.service.mode='external';mock.service.ticket=13")
    page.wait_for_function("$('serviceAction').hidden && $('serviceAction').disabled")
    assert '原程序' in page.locator('#serviceNote').inner_text()
    page.evaluate("mock.service.installed=false;mock.service.mode='stopped'")
    page.wait_for_function("$('serviceAction').disabled && $('serviceNote').textContent.includes('完整应用包')")
    page.evaluate("mock.service.protocol='S2'")
    page.wait_for_function("$('serviceManager').hidden && $('toService').hidden")
    assert len(page.evaluate(requests))==6
    assert not errors,errors
    print('PASS S1 opt-in startup, bilingual preferences, cancellation, busy owner, observed start/stop and external isolation')


def check_remote_updates(page):
    """Service-free checks cannot offer installation or invoke the USB command."""
    errors = []
    page.on("pageerror", lambda e: errors.append(str(e)))
    page.add_init_script("""window.mock={
        revision:1,snapshot:{phase:'stopped'},
        channel:{stage:'idle',track:'tested',configured:true,github:true},
        desktopChannel:{stage:'idle'}};
        window.actions=[];window.projects=[];
        window.__TAURI__={core:{invoke:async (cmd,args)=>{
          if(cmd==='channel')actions.push(args.action);
          if(cmd==='control')projects.push(args.action);
          if(cmd==='observe')return structuredClone(mock);
        }}};""")
    page.goto((STAGE / "ui/index.html").as_uri())
    page.wait_for_function("state.phase==='stopped' && window.foveaHost.downloads()")
    page.evaluate("""()=>{openFromTray('about');openFromTray('about');window.firstAbout=$('aboutDialog')}""")
    assert page.evaluate("page==='home' && firstAbout.open && document.querySelectorAll('dialog[open]').length===1")
    assert page.inner_text('#aboutFirmware')=='未连接'
    page.click('#aboutDialog [data-project=mac]')
    assert page.evaluate("projects")==['project:mac']
    page.keyboard.press('Escape')
    assert page.evaluate("!firstAbout.open && page==='home'")
    page.evaluate("openFromTray('about')")
    page.click('#aboutUpdates')
    page.wait_for_function("!$('remoteUpdates').hidden")
    assert page.evaluate("page==='prefs' && !firstAbout.open && document.activeElement===$('appUpdate')")
    assert page.evaluate("actions") == []
    page.click('#aboutOpen')
    assert page.evaluate("firstAbout===$('aboutDialog') && firstAbout.open")
    page.click('#aboutUpdates')
    page.click('#appUpdate')
    page.click('#fwUpdate')
    assert page.evaluate("actions") == ['desktopCheck','check']
    page.evaluate("""()=>{mock.desktopChannel={stage:'found',version:'0.5.0',build:52,bytes:7123456};
        Object.assign(mock.channel,{stage:'listed',version:'0.4.10',build:2026121803,bytes:1967680})}""")
    page.wait_for_function("$('appUpdate').dataset.action==='desktopDownload' && $('fwUpdateNote').textContent.includes('2026121803')")
    assert page.locator('#fwUpdate').inner_text()=='检查更新'
    page.click('#appUpdate')
    page.evaluate("Object.assign(mock.desktopChannel,{stage:'downloading',progress:36})")
    page.wait_for_function("$('appUpdateNote').textContent.includes('36%')")
    page.click('#appUpdate')
    page.evaluate("mock.desktopChannel.stage='verified'")
    page.wait_for_function("$('appUpdate').dataset.action==='desktopSave'")
    page.click('#appUpdate')
    assert page.evaluate("actions.slice(-3)")==['desktopDownload','desktopCancel','desktopSave']
    page.evaluate("mock.desktopChannel.stage='network'")
    page.click('[data-lang=en]')
    page.wait_for_function("$('appUpdate').textContent==='Retry'")
    page.evaluate("openFromTray('about')")
    assert page.inner_text('#aboutUpdates')=='View software updates'
    assert page.inner_text('#aboutFirmware')=='Not connected'
    page.click('#aboutClose')
    page.click('button.item[data-page=firmware]')
    page.wait_for_function("$('normalStatus').textContent.includes('2026121803')")
    assert page.locator('#normalChoose').is_disabled() and page.locator('#onlineAction').is_enabled()
    page.click('button.item[data-page=prefs]')
    page.evaluate("""(s)=>{mock.snapshot=s;mock.channel.stage='found';mock.desktopChannel.stage='current';mock.revision++}""",sample())
    page.wait_for_function("$('fwUpdate').dataset.action==='manage' && $('appUpdateNote').textContent.includes('Up to date')")
    start=page.evaluate("actions.length")
    page.click('#fwUpdate')
    page.wait_for_function("page==='firmware' && $('onlineAction').dataset.action==='download'")
    page.evaluate("openFromTray('about')")
    assert page.inner_text('#aboutFirmware')=='v0.4.3 · 2026121606'
    page.click('#aboutClose')
    assert page.evaluate("page==='firmware' && $('onlineAction').dataset.action==='download'")
    assert page.evaluate("actions.length")==start
    assert not errors,errors
    print('PASS independent Mac and firmware checks, no service, download, cancellation, errors and USB review boundary')


if __name__ == "__main__":
    from playwright.sync_api import sync_playwright
    with sync_playwright() as driver:
        browser = driver.chromium.launch(channel="chrome", headless=True)
        check_remote_updates(browser.new_page(viewport={"width": 940, "height": 640}))
        check(browser.new_page(viewport={"width": 1128, "height": 700}))
        browser.close()
