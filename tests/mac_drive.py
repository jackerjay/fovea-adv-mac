"""Isolated Mac connection panels. No service, file URLs or credentials."""
from mac_desktop_preview import STAGE, sample
from playwright.sync_api import sync_playwright

def check(page):
    errors = []
    page.on('pageerror', lambda err: errors.append(str(err)))
    page.set_default_timeout(4000)
    page.add_init_script("""window.mock={revision:1,snapshot:{phase:'stopped'}};
    window.jobs=[];
    window.__TAURI__={core:{invoke:async (cmd,args)=>{
      if(cmd==='observe')return structuredClone(mock);
      if(cmd!=='drive')return;
      const j=args.job;jobs.push(j);
      if(j.action==='mount'){
        if(window.noCard)throw 'missing';
        return {token:27,free:10*1024**3,total:32*1024**3};
      }
      if(j.action==='list')return {rows:j.path?[]:[
        {name:'FOVEA',folder:true,size:0},{name:'记录 2026-12-01.txt',folder:false,size:1936},
        {name:'Notes & images',folder:true,size:0},{name:window.safeNames?'setup.txt':'<svg onload=alert(1)>.txt',folder:false,size:1}
      ],more:false};
      if(j.action==='scan')return [{name:'Office',dbm:-48},{name:'家里 Wi-Fi',dbm:-64}];
      if(['join','status','channel'].includes(j.action))
        return {up:true,saved:true,ssid:'Office',mode:j.action==='channel'?1:0,ip:'192.168.1.60',server:'updates.example/adv'};
      if(j.action==='export'||j.action==='import')return {name:'file.bin',bytes:5312};
      return true;
    }}}""")
    page.goto((STAGE/'ui/index.html').as_uri())
    data=sample()
    data['desk']['configProtocol']='F4/1'
    page.evaluate("(s)=>{mock.snapshot=s;mock.revision++}",data)
    page.click('button.item[data-page=link]')
    page.click('[data-drive-tab=wifi]')
    page.wait_for_function("!$('driveUpgrade').hidden")
    assert not page.evaluate("jobs.length")
    page.evaluate("""()=>{Object.assign(mock.snapshot.desk,{drive:true,wifiUpdate:true,usbSession:123});
      mock.snapshot.firmware='0.4.9';mock.revision++}""")
    page.click('#wifiScan')
    page.click('#wifiList button:first-child')
    assert page.locator('#lanAddress').input_value()=='192.168.1.60'
    assert not page.locator('input[type=password]').count()
    page.click('#wifiEnable')
    assert page.inner_text('#wifiMode')=='下载后询问'
    page.click('#lanLink')
    assert '已验证' in page.inner_text('#driveFeedback')
    out=STAGE/'screens'
    out.mkdir(exist_ok=True)
    page.screenshot(path=out/'drive-wifi.png')
    page.click('[data-drive-tab=sd]')
    assert page.locator('#driveUSB').get_attribute('aria-pressed')=='true'
    page.evaluate('window.noCard=true')
    page.click('#sdRefresh')
    assert '未找到' in page.inner_text('#driveFeedback') and page.is_hidden('#sdContents')
    page.evaluate('window.noCard=false')
    page.click('#driveLAN')
    page.click('#sdRefresh')
    assert '10 GiB' in page.inner_text('#sdCapacity')
    assert not page.locator('#sdRows svg[onload]').count()
    assert page.evaluate("jobs.at(-1).ip==='192.168.1.60'&&jobs.at(-1).token===27")
    page.evaluate("window.safeNames=true")
    page.click('#sdRefresh')
    page.screenshot(path=out/'drive-sd.png')
    page.click('#sdRows .sdName:first-child')
    assert 'FOVEA' in page.inner_text('#sdPath')
    page.click('#newFolder')
    page.fill('#fileTarget','测试')
    page.click('#fileOK')
    assert page.evaluate("jobs.some(j=>j.action==='mkdir'&&j.path==='FOVEA/测试')")
    page.click('#sdImport')
    assert page.evaluate("jobs.some(j=>j.action==='import'&&j.path==='FOVEA')")
    page.click('#sdUp')
    page.get_by_text('导出',exact=True).first.click()
    assert '已导出' in page.inner_text('#driveFeedback')
    page.get_by_text('重命名或移动',exact=True).first.click()
    page.fill('#fileTarget','backup')
    page.click('#fileOK')
    assert page.evaluate("jobs.some(j=>j.action==='move'&&j.path==='FOVEA'&&j.arg==='backup')")
    page.locator('#sdRows .sdRemove').first.click()
    assert page.evaluate("jobs.some(j=>j.action==='delete')")
    page.click('#sdEject')
    assert page.is_hidden('#sdContents') and '可以拔卡' in page.inner_text('#driveFeedback')
    page.set_viewport_size({'width':940,'height':640})
    page.evaluate("prefs('en','menu')")
    page.click('#sdRefresh')
    assert page.evaluate("$('page').scrollWidth<=$('page').clientWidth+1")
    page.click('[data-drive-tab=wifi]')
    assert page.evaluate("$('page').scrollWidth<=$('page').clientWidth+1")
    page.evaluate("mock.snapshot.desk.usbSession=null;mock.snapshot.desk.wired=false;mock.revision++")
    page.wait_for_function("$('wifiJoin').hidden&&$('lanAddress').value===''")
    page.fill('#lanAddress','192.168.1.60')
    page.click('#lanLink')
    page.click('[data-drive-tab=sd]')
    page.click('#sdRefresh')
    assert page.evaluate("jobs.at(-1).ip==='192.168.1.60' && !jobs.at(-1).session")
    page.evaluate("mock.snapshot.generation++;mock.revision++")
    page.wait_for_function("$('sdContents').hidden&&$('sdRows').childElementCount===0")
    assert not errors, errors
    print('PASS Mac Drive: legacy gate, credentials off-WebView, Wi-Fi, LAN-only files, card errors, stale session, bilingual layout')

if __name__=='__main__':
    with sync_playwright() as driver:
        browser=driver.chromium.launch(channel='chrome',headless=True)
        check(browser.new_page(viewport={'width':1128,'height':700}))
        browser.close()
