"use strict";
const $ = id => document.getElementById(id);
const githubOrigin = '__GITHUB_ORIGIN__';
const txt = (id, text) => { $(id).textContent = text; };
const icons = /* ICONS */{};
const copy = /* COPY */{};
let language = 'zh-CN', closeMode = 'menu', page = 'home';
let state = {phase:'searching'}, received = Date.now();
const t = cn => language === 'en' ? (copy[cn] || cn) : cn;
const phrase = (cn,en) => language === 'en' ? en : cn;
const send = msg => window.foveaHost ? window.foveaHost.send(msg) : window.webkit.messageHandlers.adv.postMessage(msg);
// Keep native drag areas out of the header controls, including localized actions.
function installTitleStrip(bridge) {
  if (!bridge) return;
  const header = $('header'), side = $('side');
  function measure() {
    if (document.querySelector('dialog[open]')) {
      bridge.postMessage([0, 0, 0, 0]);
      return;
    }
    let end = window.innerWidth;
    for (const control of header.querySelectorAll('button,input,select,a,[role=button]')) {
      const box = control.getBoundingClientRect();
      if (box.width) end = Math.min(end, box.left - 4);
    }
    bridge.postMessage([end, header.getBoundingClientRect().bottom,
      side.getBoundingClientRect().width, side.querySelector('.navLabel').getBoundingClientRect().top]);
  }
  const resize = new ResizeObserver(measure);
  for (const node of [header, side, $('keyActions'), $('screenActions'), $('controls'), $('refresh'), $('aboutOpen')]) resize.observe(node);
  const dialogs = new MutationObserver(measure);
  for (const dialog of document.querySelectorAll('dialog')) dialogs.observe(dialog, {attributeFilter:['open']});
  measure();
}
installTitleStrip(window.webkit?.messageHandlers?.titleStrip);
// A native Edit > Select All can bypass keydown. Never keep a document-wide selection.
document.addEventListener('selectionchange', () => {
  const selection = window.getSelection();
  if (!selection || selection.isCollapsed || document.activeElement?.matches('input,textarea,[contenteditable="true"]')) return;
  const anchor = selection.anchorNode;
  const entry = (anchor?.nodeType === Node.TEXT_NODE ? anchor.parentElement : anchor)?.closest?.('#records .textBody');
  if (!entry?.contains(selection.focusNode)) selection.removeAllRanges();
});
const clock = sec => new Date(sec * 1000).toLocaleTimeString(language, {hour12:false});
const title = {records:'听写记录',keys:'键盘映射',screen:'屏幕预览',agents:'Agent 监控',home:'设备概览',voice:'语音输入',link:'连接与匹配',firmware:'固件管理',prefs:'偏好设置'};
function icon(name) {
  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  svg.setAttribute('viewBox', '0 0 24 24');
  svg.setAttribute('class','i');
  svg.setAttribute('aria-hidden','true');
  const path = document.createElementNS(svg.namespaceURI, 'path');
  path.setAttribute('d',icons[name]);
  svg.append(path);
  return svg;
}
document.querySelectorAll('[data-icon]').forEach(node=>node.replaceWith(icon(node.dataset.icon)));
function facts(id, lines) {
  const list = $(id);
  // Keep the action focused across battery and connection updates.
  lines.forEach(([symbol,cn,en,value,positive,action],index)=>{
    const row = list.children[index] || document.createElement(action?'button':'div');
    const label=document.createElement('span');
    const text = document.createElement('strong');
    row.className='datum';
    label.className='flex caption';
    label.append(icon(symbol), phrase(cn,en));
    if (positive === true || positive === false) {
      const dot = document.createElement('i');
      dot.className = positive ? 'dot up' : 'dot';
      text.append(dot);
    }
    if (value == null) text.className='dim';
    text.append(value ?? (state.phase === 'online' ? t('未上报') : '—'));
    if(action){
      row.id=action.id;
      row.title=t(title[action.page]);
      row.setAttribute('aria-label',[phrase(cn,en),text.textContent,row.title].join(' · '));
      row.onclick=()=>goPage(action.page);
      text.append(icon('right'));
    }
    row.replaceChildren(label,text);
    if(!row.parentNode) list.append(row);
  });
  while(list.children.length>lines.length)list.lastElementChild.remove();
}
function usbFacts(health) {
  const count=n=>Number.isInteger(n)&&n>=0&&n<=0xffffffff;
  if(!health||!count(health.drops)||!count(health.lateReads))return [];
  const rows=[
    ['link','本次 USB 中断','USB drops this session',health.drops],
    ['service','延迟收到的心跳','Late heartbeats',health.lateReads]
  ];
  if(!health.drops)return rows;
  const reasons={
    readError:['读取中断','Read failed'],writeError:['写入中断','Write failed'],
    shortWrite:['写入不完整','Partial write'],requestError:['请求失败','Request failed'],
    replyTimeout:['响应超时','Reply timed out'],leaseExpired:['连接超时','Lease expired'],
    heartbeat:['心跳超时','Heartbeat timed out'],newChallenge:['设备重新验证','New challenge']
  };
  const reason=Object.hasOwn(reasons,health.reason)?phrase(...reasons[health.reason]):null;
  const delay=count(health.ackAgeMs)?health.ackAgeMs+' ms':null;
  rows.push(['info','最近中断原因','Last USB drop',reason],
    ['history','中断时距上次应答','Time since reply at drop',delay]);
  return rows;
}
function paintLCD(online) {
  // Reset the file-based idle logo before switching to the RGB332 pixel buffer.
  $('lcd').width=240;
  if(online&&state.desk?.pet!=null&&art4){panel4('lcd',state.desk.pet);return}
  const ctx = $('lcd').getContext('2d');
  ctx.fillStyle='#101827';ctx.fillRect(0,0,240,135);
  ctx.fillStyle=online?'#ffc800':'#9da9bb';
  ctx.beginPath();ctx.arc(120,58,36,0,Math.PI*2);ctx.fill();
  const mark=document.querySelector('.logo');
  if(mark.naturalWidth)ctx.drawImage(mark,91,33,58,46);
  ctx.fillStyle='#f6f6f4';ctx.font='bold 19px Menlo, monospace';ctx.textAlign='center';
  ctx.fillText('Fovea ADV',120,119);
}
function render(){
  const s=state, online=s.phase==='online', busy=['connecting','searching','authorizing'].includes(s.phase);
  const pct=online && Number.isInteger(s.battery) && s.battery>=0 && s.battery<=100 ? s.battery : null;
  const stale=pct!==null && (s.stale || Date.now()/1000-s.batteryAt>45);
  const unknown=phrase('未知','Unknown');
  const phase={
    online:phrase('蓝牙已连接','Bluetooth connected'),
    offline:phrase('未连接','Disconnected'),
    connecting:phrase('正在读取设备','Reading device'),
    searching:phrase('正在查找设备','Looking for device'),
    authorizing:phrase('等待蓝牙授权','Waiting for Bluetooth'),
    denied:phrase('没有蓝牙权限','Bluetooth access denied'),
    poweredOff:phrase('蓝牙已关闭','Bluetooth is off'),
    select:phrase('请选择目标设备','Select a device'),
    unavailable:phrase('无法读取设备','Device unavailable'),
    incompatible:phrase('协议不兼容','Unsupported protocol'),
    changed:phrase('设备标识已变化','Device identity changed'),
    stopped:phrase('设备服务已停止','Service stopped')
  }[s.phase] || unknown;
  const local=s.binding==='local';
  const binding={
    local:phrase('本机编号一致','Local ID matches'),
    pending:phrase('等待机身确认','Awaiting confirmation'),
    window:phrase('匹配窗口已打开','Pairing window open'),
    noKey:phrase('本机无可用凭据','No local credential'),
    other:phrase('本机编号不符','Pairing ID mismatch'),
    unbound:phrase('尚未绑定','Not paired')
  }[s.binding];
  const help={
    authorizing:phrase('请在 macOS 提示中选择是否允许蓝牙访问。授权后即可读取已连接的 ADV。','Respond to the macOS Bluetooth request to read your connected ADV.'),
    denied:phrase('请前往「系统设置 → 隐私与安全性 → 蓝牙」，允许提供设备服务的应用访问蓝牙，再重新打开应用。','Open System Settings → Privacy & Security → Bluetooth. Allow Bluetooth for the app running the service and reopen it.'),
    poweredOff:phrase('请在 Mac 上打开蓝牙。连接恢复后会自动读取。','Turn on Bluetooth on your Mac. Readings resume automatically.'),
    offline:phrase('请检查 ADV 电源和 Mac 蓝牙连接。连接恢复后会自动重新读取。','Check ADV power and Bluetooth. Readings resume automatically on reconnect.'),
    select:phrase('请选择要查看的 ADV。若两台设备同名，请在蓝牙设置中先断开其中一台。','Select the ADV to inspect. Disconnect duplicate names in Bluetooth settings.'),
    unavailable:phrase('请检查蓝牙权限和设备连接。服务将自动重试。','Check Bluetooth permission and the device connection. The service will retry.'),
    incompatible:phrase('当前固件没有报告兼容的 DOT2 协议，请核对设备。','Check the device. The firmware did not report a compatible DOT2 protocol.'),
    changed:phrase('重新连接的设备与原设备不符，已停止读取。','Readings stopped because the reconnected device has a different identity.'),
    stopped:window.foveaHost ?
      phrase('请打开原版 Fovea ADV 或独立设备服务。预览会自动重新连接。','Open Fovea ADV or its standalone device service. The preview will reconnect automatically.') :
      phrase('请刷新以重新启动设备服务。','Refresh to restart the device service.'),
    searching:phrase('正在查找 Mac 已连接的 ADV。','Looking for an ADV already connected to this Mac.'),
    connecting:phrase('正在读取设备标识、配对状态和电量。','Reading the device ID, pairing status and battery.')
  }[s.phase] || (local ?
      (s.voiceReady ? phrase('设备报告语音桥就绪。请在听写应用中确认麦克风和激活快捷键。','The voice bridge is ready. Check the microphone and shortcut in your dictation app.')
      : phrase('本机匹配编号一致，语音桥尚未就绪。键盘可独立使用。','The pairing ID matches. The voice bridge is not ready. The keyboard works independently.')) :
      phrase('请核对机身和 Mac 上的匹配标识。键盘配对与语音匹配分别进行。','Compare the pairing IDs on the Mac and ADV. Keyboard pairing and voice linking are separate.'));
  for(const [id,label] of Object.entries(title)) $(id).hidden=id!==page;
  document.querySelectorAll('[data-page].item').forEach(b=>b.setAttribute('aria-current',b.dataset.page===page?'page':'false'));
  txt('heading',t(title[page]));
  $('aboutOpen').hidden=page!=='prefs';
  if(page==='prefs'||$('aboutDialog').open)window.foveaHost?.renderUpdates?.();
  if($('aboutDialog').open)renderAbout();
  $('controls').hidden=['prefs','firmware','screen','keys','records'].includes(page);
  $('keyActions').hidden=page!=='keys';
  $('screenActions').hidden=page!=='screen';
  $('refresh').disabled=busy;
  txt('updateTime',online?phrase('状态更新 ','Updated ')+clock(s.statusAt):'');
  const d=online&&s.verified?s.desk:null;
  txt('connection',d?.wired?phrase('USB 已验证 · 蓝牙在线','USB verified · BLE online'):phase);
  $('top').classList.toggle('good',online);
  $('top').firstElementChild.classList.toggle('up',online);
  const romConnected=window.foveaHost?.romConnected?.();
  $('linkDot').classList.toggle('up',online||!!romConnected);
  txt('name',online?s.name:'');
  txt('shortName',online?s.name:'Cardputer ADV');
  txt('source',online?phrase('实时读取','Live readings'):phrase('蓝牙设备','Bluetooth device'));
  txt('sideLink',romConnected?'USB ROM':d?.wired?'USB + BLE':online?'BLE':phase);
  txt('percent',pct===null?'—':pct+'%');
  txt('sidePercent',pct===null||stale?'—':pct+'%');
  txt('batteryText',pct===null?t('电量未知'):stale?phrase('上次读数','Last reading'):t('剩余电量'));
  document.documentElement.style.setProperty('--level',(pct??0)+'%');
  document.documentElement.style.setProperty('--power',stale?'#939393':pct<16?'#c56125':'#209669');
  txt('sourceTime',pct===null?'':phrase('电量采样 ','Battery sample ')+clock(s.batteryAt));
  const shortcut=shortcutStatus(s);
  txt('guide',bridgeFailure(s)||(s.voiceReady&&shortcut?shortcut:help));
  txt('help',help);
  const voice = !online ? null : s.voiceReady?t('就绪'):t('未就绪');
  const kbd = !online ? null : s.keyboard==null?unknown:s.keyboard?t('已连接'):t('未连接');
  const proposed=s.voice?.stage==='pairing'&&s.voice?.pairTag;
  const tag=!online?null:proposed?proposed+phrase(' · 待确认',' · Pending'):
    s.tag||(s.voice?.pairProtocol==='B1'?null:binding);
  facts('homeFacts',[
    ['keyboard','键盘','Keyboard',d?routeLabel(d.keyboard):kbd,s.keyboard],
    ['mic','语音桥','Voice bridge',voice,s.voiceReady],
    ['link','匹配标识','Pairing ID',tag],
    ['bluetooth','通信协议','Protocol',s.protocol],
    ['chip','固件版本','Firmware version',online && s.verified && s.firmware ? 'v'+s.firmware : null,
      null,{id:'toFirmware',page:'firmware'}],
    ['layout','当前键盘层','Active layer',d?.layer!=null?'L'+d.layer:null]
  ]);
  const sample=pct===null?unknown:s.batterySource==='notify'?phrase('设备推送','Notification'):phrase('主动读取','Read');
  facts('linkFacts',[
    ['device','设备编号','Device ID',s.name],
    ['link','匹配标识','Pairing ID',tag],
    ['bluetooth','本机匹配','Local pairing',binding],
    ['service','语音会话','Voice session',!online?null:s.verified?phrase('设备已验证','Verified by ADV'):phrase('未验证','Unverified')],
    ['keyboard','键盘输出路径','Keyboard route',routeLabel(d?.keyboard)],
    ['mic','语音快捷键','Voice shortcut',readShortcut(d)],
    ['keyboard','激活键路径','Shortcut route',({
      USB:'USB',BLE:'BLE',audioOnly:phrase('仅音频','Audio only'),
      unavailable:phrase('不可用','Unavailable'),checking:phrase('核对中','Checking')
    })[d?.shortcutRoute]],
    ['info','电量来源','Battery source',online?sample:null],
    ['mic','语音路径','Voice route',routeLabel(d?.routes?.[1])],
    ['service','管理路径','Management route',routeLabel(d?.routes?.[2])],
    ['info','电量路径','Battery route',routeLabel(d?.routes?.[3])],
    ['chip','充电状态','Charging state',null],
    ['service','电量通知','Battery updates',!online||typeof s.subscribed!=='boolean'?null:s.subscribed?phrase('已订阅','Subscribed'):phrase('定时读取','Polling')],
    ['bluetooth','MTU','MTU',online&&Number.isInteger(s.mtu)&&s.mtu>0?s.mtu+' B':null],
    ...usbFacts(d?.usbHealth)
  ]);
  const choices=$('choices');
  if(choices.dataset.list!==JSON.stringify(s.choices)){
    choices.replaceChildren(...(s.choices||[]).map(name=>{
      const b=document.createElement('button');b.className='btn';b.textContent=name;
      b.onclick=()=>send('select:'+name);return b;
    }));
    choices.dataset.list=JSON.stringify(s.choices);
  }
  renderVoice(s);
  renderHistory(s);
  renderFirmware();
  if(!d||d.pet==null||!art4)paintLCD(online);
  updateDesk(d);
  window.driveView?.render();
}
function prefs(lang,mode){
  language=lang;closeMode=mode;
  document.documentElement.lang=language;
  document.querySelectorAll('[data-t]').forEach(n=>n.textContent=t(n.dataset.t));
  document.querySelectorAll('[data-lang]').forEach(n=>n.setAttribute('aria-pressed',language===n.dataset.lang));
  document.querySelectorAll('[data-mode]').forEach(n=>n.setAttribute('aria-pressed',closeMode===n.dataset.mode));
  render();
}
function receive(data){
  received=Date.now();
  state=data;
  render();
}
function renderAbout(){
  const online=state.phase==='online', firmware=online&&state.verified&&state.firmware;
  $('aboutClose').setAttribute('aria-label',phrase('关闭','Close'));
  txt('aboutFirmware',firmware?'v'+firmware+(state.firmwareBuild?' · '+state.firmwareBuild:''):
    online?phrase('等待验证','Awaiting verification'):phrase('未连接','Not connected'));
}
function showAbout(){
  if(document.querySelector('dialog[open]'))return;
  renderAbout();
  $('aboutDialog').showModal();
  window.foveaHost?.renderUpdates?.();
}
$('aboutOpen').onclick=showAbout;
$('aboutClose').onclick=()=>$('aboutDialog').close();
$('aboutDialog').addEventListener('click',event=>{
  const a=event.target.closest('a[data-project]');
  if(a&&!window.demoSession){
    event.preventDefault();
    send('project:'+a.dataset.project);
  }
});
function goPage(next){
  if(next!=='prefs'&&$('aboutDialog').open)$('aboutDialog').close();
  if(page==='firmware'&&next!==page&&fwInProgress()&&window.foveaHost?.recovery?.())return;
  if(page==='firmware' && next!==page && fwMode==='normal')leaveChannel();
  if (page==='firmware' && next!==page && ['review','inspect'].includes(fw.stage)) send('firmware:cancel');
  if (page!=='firmware' && next==='firmware' && !fwInProgress()) fwMode='normal';
  page=next;
  render();
  $('page').scrollTop=0;
}
document.querySelectorAll('[data-page]').forEach(b=>b.onclick=()=>goPage(b.dataset.page));
document.querySelectorAll('[data-lang]').forEach(b=>b.onclick=()=>{prefs(b.dataset.lang,closeMode);send('lang:'+language)});
document.querySelectorAll('[data-mode]').forEach(b=>b.onclick=()=>{prefs(language,b.dataset.mode);send('mode:'+closeMode)});
for (const id of ['settings','quit','refresh']) $(id).onclick=()=>send(id);
$('recheck').onclick=()=>send('audio:check');
document.querySelector('.logo').onload=()=>paintLCD(state.phase==='online');
setInterval(()=>{
  if (Date.now()-received>35000 && state.phase!=='stopped') receive({phase:'stopped'});
  else if(state.phase==='online' && state.battery!=null && !state.stale && Date.now()/1000-state.batteryAt>45) {
    state.stale=true;render();
  }
},1000);
