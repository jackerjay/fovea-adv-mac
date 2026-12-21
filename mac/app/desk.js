// Drafts are separate from device state. An incoming notification cannot edit
// a draft or rebase it onto another device, connection generation or revision.
const p4=phrase;
const keyNames=["Esc","1","2","3","4","5","6","7","8","9","0","-","=","Del",
 "Tab","Q","W","E","R","T","Y","U","I","O","P","[","]","\\",
 "Fn","⇧","A","S","D","F","G","H","J","K","L",";","'","↵",
 "⌃","⌥","⌘","Z","X","C","V","B","N","M",",",".","/","␣"];
const usage=[41,30,31,32,33,34,35,36,37,38,39,45,46,42,
 43,20,26,8,21,23,28,24,12,18,19,47,48,49,
 0,512,4,22,7,9,10,11,13,14,15,51,52,40,
 256,1024,2048,29,27,6,25,5,17,16,54,55,56,44];
const fnKeys={0:53,13:76,16:82,30:80,31:81,32:79,39:82,52:80,53:81,54:79};
const special={41:1,34:2,22:3,24:4,19:5,21:6,55:7};
const hid=Object.fromEntries(usage.map((v,i)=>[v,keyNames[i]]));
Object.assign(hid,{40:'Enter',42:'⌫',44:'Space',53:'~',57:'Caps',73:'Ins',74:'Home',75:'PgUp',76:'Del',77:'End',78:'PgDn',79:'→',80:'←',81:'↓',82:'↑'});
for(let i=1;i<=24;i++)hid[i<=12?i+57:i+91]='F'+i;
const modNames=['⌃','⇧','⌥','⌘','R⌃','R⇧','R⌥','R⌘'];
const motion4=matchMedia('(prefers-reduced-motion: reduce)');
const node4=(tag,cls,text)=>{
  const n=document.createElement(tag);if(cls)n.className=cls;
  if(text!=null)n.textContent=text;return n;
};
function btn4(label,fn,cls='btn',picked){
  const b=node4('button',cls,label);
  if(picked!==undefined)b.setAttribute('aria-pressed',picked);
  b.onclick=fn;return b;
}
const toB64=a=>btoa(String.fromCharCode(...a));
const decode4=s=>Uint8Array.from(atob(s),v=>v.charCodeAt(0));
function empty4(){
  const b=new Uint8Array(464).fill(255);
  b.set([1,0,12,0,0,0,0,0,0,0,0,210,25,5,0,210]);return b;
}
let draft4=empty4(),base4=toB64(draft4),owner4=null,undo4=[],layer4=0,key4=44;
let editing4='',art4=false,live4=null;
const changed4=()=>toB64(draft4)!==base4;
const rev4=()=>new DataView(draft4.buffer).getUint32(4,true);
const routeLabel=s=>s==='unknown'?null:s==='offline'?p4('未连接','Offline'):s;
const names4=()=>[p4('导航','Menu'),p4('语音设置','Voice setup'),p4('详情','Info'),p4('匹配','Pair'),p4('下一主题','Next theme'),p4('连接切换','Switch route'),p4('说话','Talk')];
const agentStates=()=>[p4('空闲','Idle'),p4('运行中','Running'),p4('待确认','Needs input'),p4('已终止','Stopped'),p4('已完成','Done'),p4('出错了','Failed')];
// Match the device font and firmware bindingTitle(). Keep Mac glyphs in the editor.
const panelModifiers=['Ctrl','Shift','Opt','Cmd','RCtrl','RShift','ROpt','RCmd'];
function bindingName(v,panel=false){
  const code=v&255,mask=v>>8;
  if(v===65535)return p4('默认','Default');
  if(code===241)return 'MO('+mask+')';
  if(code===242)return names4()[mask-1];
  if(!v)return p4('无动作','Off');
  const parts=(panel?panelModifiers:modNames).filter((_,i)=>mask&(1<<i));
  if(code)parts.push((panel&&({42:'Backspace',53:'\x60'})[code])||hid[code]||'HID '+code);
  return parts.join(panel?'+':'');
}
function readShortcut(d,panel=false){
  if(!d?.config)return null;
  const b=decode4(d.config),i=b[1]?12:8;
  return (b[1]?'Typeless · ':'Hold · ')+(b[i]||b[i+1]?bindingName(b[i]|b[i+1]<<8,panel):p4('仅音频','Audio only'));
}
const reserved4=(l,i)=>i===28||(l===1&&special[i]);
function mapped(l,i,raw=false){
  const v=new DataView(draft4.buffer).getUint16(16+(l*56+i)*2,true);
  if(v!==65535||raw)return v;
  if(i===28)return 497;
  if(l>1)return mapped(0,i);
  if(!l||usage[i]>=256)return usage[i];
  if(i===55&&!draft4[draft4[1]?14:10])return 0;
  if(special[i])return special[i]*256+242;
  return i>=1&&i<=12?57+i:fnKeys[i]||0;
}
function snapshot4(){
  return {bytes:draft4.slice(),names:mapState.names.slice(),count:mapState.count,layer:layer4};
}
function change4(apply){
  if(['saving','reading'].includes(window.foveaHost?.configStatus(state.generation))||live4?.sync==='saving')return;
  const before=snapshot4();
  apply();
  if(toB64(before.bytes)!==toB64(draft4)||before.count!==mapState.count||
      JSON.stringify(before.names)!==JSON.stringify(mapState.names)){
    undo4.push(before);
    if(undo4.length>80)undo4.shift();
  }
  repaint4();
}
function assign(v){
  if(!reserved4(layer4,key4))change4(()=>new DataView(draft4.buffer).setUint16(16+(layer4*56+key4)*2,v,true));
}
function options4(labels,active,fn){
  const el=node4('div','options');
  labels.forEach((v,i)=>el.append(btn4(v,()=>fn(i),'op',i===active)));
  return el;
}
const enumerate4=(names,offset=0)=>names.map((s,i)=>[i+offset,s]);
const usages4=Object.keys(hid).map(Number).filter(n=>n>0&&n<256);
function chord4(box,raw,fn,voice=false,combo=true){
  const code=raw&255,mask=raw>>8;
  if(combo){
    const mods=node4('div','options mods');
    modNames.slice(0,4).forEach((label,i)=>{
      const b=btn4(label,()=>fn(((mask^(1<<i))<<8)|code),'op',!!(mask&(1<<i)));
      b.title=['Control','Shift','Option','Command'][i];
      b.disabled=voice&&!((mask^(1<<i))&13);
      mods.append(b);
    });
    box.append(mods);
  }
  const options=(voice?usages4.filter(n=>n<=39||n===44):usages4).map(n=>[n,hid[n]]);
  if(!voice&&!combo)options.push(...[256,512,1024,2048].map(n=>[n,hid[n]]));
  box.append(mapDrop4(options,combo?code:raw,n=>fn(combo?mask<<8|n:n),p4('输出键','Output key'),false,'voiceKey'));
}
function drawRouting(){
  const route=node4('div','between wrap');
  route.append(node4('h3','',p4('连接偏好','Connection preference')),
    options4([p4('自动 · 优先 USB','Auto · USB first'),'BLE','USB'],draft4[3],i=>change4(()=>draft4[3]=i)));
  $('routing').replaceChildren(route,node4('p','fine',p4('自动模式仅在同一台 Mac 通过验证、键盘和语音空闲后切换。手动 USB 允许独立有线打字。','Auto switches when the same Mac is verified and input is idle. Manual USB permits standalone wired typing.')));
}
function drawMic(){
  const m=draft4[1],i=m?12:8,raw=draft4[i]|draft4[i+1]<<8;
  const apply=v=>change4(()=>{draft4[i]=v;draft4[i+1]=v>>8});
  const mode=node4('div','between wrap');
  mode.append(options4([p4('普通长按','Hold'),'Typeless'],m,n=>change4(()=>draft4[1]=n)),
      options4(['G0','Fn + Space',p4('两者','Both')],draft4[i+2],n=>change4(()=>draft4[i+2]=n)));
  const line=node4('div','edit4');
  const combos=[[0x519,p4('自定义组合键','Custom chord')],[0x4000,'Right Option'],[0x1000,'Right Ctrl'],...Array.from({length:12},(_,j)=>[104+j,'F'+(13+j)])];
  if(!m)combos.unshift([0,p4('仅音频','Audio only')]);
  const combo=!!(raw>>8 && raw&255);
  line.append(mapDrop4(combos,combo?0x519:raw,apply,p4('激活键','Shortcut'),false,'voiceShortcut'));
  if(combo)chord4(line,raw,apply,true);
  $('micEditor').replaceChildren(mode,line);
}

// Voice mode is handled by the native tray. Navigation never edits a draft.
function openFromTray(target){
  if(target==='about'){showAbout();return}
  if(document.querySelector('dialog[open]')||fwInProgress()||updateBusy())return;
  if(['home','records','prefs','voice'].includes(target)){goPage(target);return}
  if(target!=='shortcut')return;
  goPage('voice');
  window.syncDotPickers();
  $('micEditor').scrollIntoView({block:'center'});
  $('voiceShortcut-trigger')?.focus({preventScroll:true});
}

const petTitles4=()=>language==='en'?AdvTheme.pets.map(p=>p.name):AdvOS.pets.map(p=>p[0]);
// Only stable, locally assigned session identifiers participate in counts.
// Legacy unkeyed events remain visible as activity, never as extra tasks.
function companionFeed(translate){
  const statuses=['idle','run','wait','stop','done','fail'],groups=new Map();
  for(const [i,e] of (state.agents?.feed||[]).entries()){
    if(!(e.state>0&&e.state<=5))continue;
    const id=Number.isInteger(e.task)&&e.task>0&&e.task<=0xffffffff?e.task:0;
    if(!groups.has(id))groups.set(id,{id,source:'codex',name:'Codex',
      tag:id?(id&65535).toString(16).toUpperCase().padStart(4,'0'):'',items:[]});
    groups.get(id).items.push({index:i,state:statuses[e.state],label:translate(AdvOS.scenarios[e.state-1][2]),
      text:e.text||e.tool||'Codex',at:e.at*1000,excerpt:!!e.text});
  }
  return [...groups.values()];
}
function keyedFeed(translate){
  const all=companionFeed(translate),tasks=all.filter(task=>task.id);
  return tasks.length?tasks:all;
}
function drawPanel4(ctx,os){
  if(os.feed[0]?.id||os.example||(!os.feed.length&&live4?.agentTasks))AgentTasks.draw(ctx,os);
  else AdvOS.draw(ctx,os);
}
// Overview uses the reported companion. Editing and previewing use the draft.
function panel4(id,pet,nav=false){
  const online=state.phase==='online',usb=live4?.keyboard==='USB';
  drawPanel4($(id).getContext('2d',{willReadFrequently:true}),{
    translate:t,language,view:0,nav,pet,poses:{},live:true,feed:keyedFeed(t),
    tick:motion4.matches?0:Math.floor(performance.now()/110),activeLayer:live4?.layer,
    keyboard:online&&state.keyboard,mic:online&&state.voiceReady,usb,ble:online&&!usb,
    battery:online&&!state.stale?state.battery??-1:-1,
    empty:online?p4('暂无 Agent 消息','No messages'):p4('等待 Mac 连接','Waiting for Mac')
  });
}
function drawAgents(){
  const a=state.agents||{},list=a.feed||[],status=agentStates();
  const ctx=$('agentIcon').getContext('2d');ctx.clearRect(0,0,72,72);
  AdvArt.draw(ctx,6,36,36,{},'run');
  txt('agentStatus',a.error?p4('配置异常，请检查 hooks.json','Check hooks.json'):!a.installed?p4('尚未接入','Not connected'):list.length?status[list[0].state]:p4('已配置，等待事件','Configured · waiting for events'));
  txt('connectAgent',a.installed?p4('移除接入','Disconnect'):p4('接入 Codex','Connect Codex'));
  $('connectAgent').disabled=!state.agents;
  $('connectAgent').onclick=()=>send(a.installed?'agents:remove':'agents:install');
  txt('reviewHint',a.installed?p4('在 Codex 的「审核 Hooks」或 /hooks 中确认 Fovea ADV。询问仍在 Codex 里处理。','Review Fovea ADV in Codex under Review hooks or /hooks. Respond to questions in Codex.'):p4('仅在本机接收状态和工具类别，最近动态随服务退出清空。','Receive status and tool categories locally. Activity clears on service exit.'));
  txt('agentPrivacy',p4('仅显示完成时的回复开头，最多 64 个字符。关闭会清空本次动态。','Show up to 64 characters from final replies. Turning this off clears recent activity.'));
  txt('excerpts',a.excerpts?p4('关闭摘录','Disable excerpts'):p4('开启摘录','Enable excerpts'));
  $('excerpts').disabled=!a.installed;
  if(window.foveaHost){
    const controls=window.foveaHost.codexStatus(),old=a.adapter==='legacy';
    $('connectAgent').disabled=!controls.allowed||controls.waiting;
    $('connectAgent').title='';
    const migrate=$('migrateAgent');
    migrate.hidden=!old||!controls.allowed;migrate.disabled=migrate.hidden||controls.waiting;
    migrate.title='';migrate.onclick=()=>send('agents:migrate');
    txt('migrateAgent',p4('迁移到新版','Switch to preview'));
    if(controls.allowed&&old)txt('reviewHint',p4('当前通过旧版 Python 接入。迁移后将改用预览版服务，其他 Hook 保持原样。','Currently using the Python integration. Switching uses the preview service and preserves other hooks.'));
    if(controls.waiting)txt('agentStatus',p4('等待确认和回读…','Waiting for confirmation…'));
    if(controls.failed)txt('agentStatus',p4('接入变更未确认，请检查配置。','Change unconfirmed. Check configuration.'));
    $('excerpts').disabled=!controls.canExcerpt||controls.waiting;
    $('excerpts').title='';
    if(controls.canExcerpt)txt('agentPrivacy',p4('仅在 Mac 和 ADV 显示完成回复的开头，最多 64 个字符或 83 字节。断线或关闭时清空。','Show the start of final replies on this Mac and ADV, up to 64 characters or 83 bytes. Cleared when disabled or disconnected.'));
    else{
      txt('agentPrivacy',p4('默认只显示状态和工具类别。使用新版接入并连接已匹配的 ADV 后可授权显示部分回复正文。','Status and tool categories only. Connect a paired ADV and use the native integration to enable excerpts.'));
      txt('excerpts',p4('摘录已关闭','Excerpts off'));
    }
  }
  $('excerpts').onclick=()=>send(a.excerpts?'agents:private':'agents:excerpts');
  txt('clearEvents',p4('清空','Clear'));
  $('clearEvents').disabled=!list.length;
  $('clearEvents').onclick=()=>send('agents:clear');
  const text=window.foveaHost?.agentText()||[];
  const log=$('agentLog'),groups=companionFeed(t);
  const tasks=groups.filter(task=>task.id),summary=AgentTasks.summary(tasks);
  const expanded=new Set(Array.from(log.querySelectorAll('details[open]'),e=>e.dataset.task));
  const focused=log.contains(document.activeElement)?document.activeElement.closest('details')?.dataset.task:null;
  const old=log.querySelector('details');
  const title=$('agentHeading');
  title.removeAttribute('data-t');
  title.textContent=tasks.length?p4('任务','Tasks'):p4('最近动态','Recent activity');
  txt('agentCounts',tasks.length?p4(summary.running+' 运行中 · '+summary.waiting+' 待确认',
      summary.running+' running · '+summary.waiting+' waiting'):'');
  log.replaceChildren();
  if(!list.length)log.append(node4('p','fine',p4('暂无活动。接入后开始一次 Codex 任务。','No activity yet. Start a Codex task after connecting.')));
  function eventRow(i){
    const e=list[i];
    const item=node4('div','event4');
    item.append(node4('time','caption',clock(e.at)),node4('strong','state4 s'+e.state,status[e.state]),node4('span','',text[i]||e.text||e.tool||'Codex'));
    return item;
  }
  if(!tasks.length){list.forEach((_,i)=>log.append(eventRow(i)));return}
  for(const task of summary.groups[0].tasks){
    const e=list[task.items[0].index],detail=node4('details','agentTask','');
    detail.dataset.task=String(task.id);
    detail.open=expanded.has(detail.dataset.task)||(!old&&task===summary.groups[0].tasks[0]);
    const header=node4('summary','',p4('任务 #','Task #')+task.tag);
    header.append(node4('span','caption',clock(e.at)),node4('strong','state4 s'+e.state,status[e.state]));
    detail.append(header);
    for(const item of task.items)detail.append(eventRow(item.index));
    if(e.state===2)detail.append(node4('p','fine',p4('请在 Codex 中处理询问。','Respond in Codex.')));
    log.append(detail);
    if(focused===detail.dataset.task)header.focus({preventScroll:true});
  }
  for(const item of groups.find(task=>!task.id)?.items||[])log.append(eventRow(item.index));
}
function syncDraft4(d,reload=false){
  if(d?.config && (reload||(!changed4()&&(base4!==d.config||owner4!==state.generation)))){
    const before=reload&&owner4===state.generation?snapshot4():null;
    if($('mapDialog').open)$('mapDialog').close();
    if(mapState.testing)testReset4();
    if(owner4!==null&&owner4!==state.generation){
      Object.assign(mapState,{names:[],count:2,testing:false,result:'',path:[]});
      layer4=0;key4=44;editing4='';
    }
    base4=d.config;draft4=decode4(base4);owner4=state.generation;undo4=before?[before]:[];
  }
  if(d?.config && owner4===state.generation && d.sync==='saved' && d.revision===rev4()+1){
    const b=decode4(d.config);
    if(b.every((v,i)=>(i>=4&&i<8)||draft4[i]===v)){
      base4=d.config;draft4=b;undo4=[];
    }
  }
}
function drawActions4(d){
  const local=window.foveaHost?.configStatus(state.generation);
  if(d&&local)d={...d,sync:local};
  const ready=d?.config&&owner4===state.generation&&d.revision===rev4()&&base4===d.config;
  const busy=!!d?.wifiBusy||!!d?.privateScreen||d?.sync==='saving'||local==='reading'||!!d?.recording||['speaking','draining','pausing'].includes(state.voice?.stage);
  const msg={saving:p4('正在写入并回读…','Saving and verifying…'),saved:p4('已保存，回读一致','Saved and verified'),
    conflict:p4('设备配置已变更','Configuration changed'),storage:p4('设备存储失败','Storage error'),
    invalid:p4('按键配置无效','Invalid binding'),busy:p4('请松开所有按键后重试','Release keys and retry'),
    unknown:p4('未确认保存，请重新读取','Unconfirmed. Read back again.'),
    mismatch:p4('回读不一致','Verification mismatch'),mtu:p4('蓝牙帧过短','Bluetooth frame too small'),
    unavailable:p4('无法读取配置','Cannot read configuration'),reading:p4('正在读取…','Reading…')};
  const line=!d?p4('本地预览 · 写入需要已匹配的 0.4.x','Preview · writing needs a paired 0.4.x device'):
    d.config&&!ready?p4('设备或版本已变化，请重新载入','Device or revision changed. Reload.'):
    msg[d.sync]&&!(changed4()&&d.sync==='saved')?msg[d.sync]:changed4()?p4('草稿未保存','Unsaved changes'):p4('已同步','In sync');
  const panel=page==='keys'?$('keyActions'):page==='screen'?$('screenActions'):document.querySelector('#'+page+' .configActions');
  const status=node4('span','sync4',line+(d?.revision?' · r'+d.revision:''));
  status.setAttribute('role','status');
  const undo=btn4(p4('撤销','Undo'),()=>{
    const previous=undo4.pop();
    if(!previous)return;
    draft4=previous.bytes;mapState.names=previous.names;mapState.count=previous.count;
    layer4=previous.layer;if(mapState.testing)testReset4();repaint4();
  },'plain');
  undo.disabled=busy||!undo4.length;
  const reset=btn4(p4('恢复默认','Defaults'),()=>change4(()=>{
    if(page==='link')draft4[3]=0;
    if(page==='screen')draft4[2]=12;
    if(page==='voice'){draft4[1]=0;draft4.set(empty4().slice(8,16),8)}
  }),'plain');
  const reload=btn4(p4('重新载入','Reload'),()=>{
    if(d?.config&&!window.foveaHost?.configSupported()){syncDraft4(d,true);repaint4()}
    send('desk:read');
  },'plain');
  const save=btn4(p4('保存到 ADV','Save to ADV'),()=>send('desk:save:'+owner4+':'+toB64(draft4)),'btn primary');
  const unsupported=window.foveaHost&&!window.foveaHost.configSupported();
  reset.disabled=!!busy;reload.disabled=!!busy;
  save.disabled=!!unsupported||!ready||!changed4()||busy||
    (window.foveaHost&&['unknown','mismatch','conflict','unavailable'].includes(d?.sync));
  if(page==='keys'){
    const actual=node4('span','caption');actual.id='actualLayer';
    actual.hidden=d?.layer==null||d.layer===layer4;
    actual.textContent=p4('当前输出 ','Active ')+'L'+d?.layer+' · '+p4('正在编辑 ','Editing ')+'L'+layer4;
    status.hidden=!changed4()&&(!d||ready&&d.sync==='ready');
    undo.title=undo.textContent;undo.setAttribute('aria-label',undo.title);
    undo.replaceChildren(icon('undo'));undo.className='iconBtn';
    save.replaceChildren(icon('ok'),p4('应用更改','Apply changes'));
    panel.replaceChildren(actual,status,undo);
  }else panel.replaceChildren(status,undo,reset);
  if(d&&(!ready||msg[d.sync]&&d.sync!=='saved'))panel.append(reload);
  panel.append(save);
}
function repaint4(){editing4='';updateDesk(live4)}
function updateDesk(d){
  live4=d||null;
  syncDraft4(live4);
  const id=[language,page,layer4,key4,art4,state.phase,state.firmwareBuild,toB64(draft4)].join('/');
  if(id!==editing4){
    editing4=id;
    if(page==='keys')drawKeys();
    if(page==='link')drawRouting();
    if(page==='voice')drawMic();
  }
  screenPreview.sync();
  if(page==='agents')drawAgents();
  else window.foveaHost?.forgetExcerpts();
  if(page==='home'&&d?.pet!=null&&art4)paintLCD(true);
  if(page==='keys')drawMapLCD();
  if(['voice','keys','screen','link'].includes(page))drawActions4(live4);
  txt('routeHint',d?.screen?p4('同机验证后优先 USB。Fn + Enter 进入伙伴桌面，左右翻页，上下换伙伴。','USB takes priority after verification. Fn + Enter opens the desktop. Left and right change pages, up and down switch companions.'):d?p4('同机验证后优先 USB。按 Fn + Enter 进入机身菜单。','USB takes priority after verification. Fn + Enter opens the device menu.'):p4('在听写应用中选择 ADV 2ch。旧固件使用快捷键时请切回蓝牙键盘。','Choose ADV 2ch for dictation. Use the Bluetooth keyboard for shortcuts on earlier firmware.'));
  if(d)txt('shortcutHint',(readShortcut(d)||'')+'  ·  '+p4('机身 Fn + G 也可编辑。','Also editable with Fn + G.'));
}
AdvArt.ready.then(()=>{art4=true;repaint4()});
setInterval(()=>{
  if(document.hidden||!art4||motion4.matches)return;
  if(page==='screen')screenPreview.frame();
  else if(page==='home'&&live4?.pet!=null)panel4('lcd',live4.pet);
},110);
