// All items below are demonstration data held in this tab's memory.
// The bridge playback receipt is never interpreted as a transcript.
const transcriptExamples=[
  '把今天讨论的三个改动整理一下，明天一起看。',
  '记得带上 USB 数据线和备用的 SD 卡。',
  '先把键盘快捷键配好，然后试一下按住说话。',
  '周末如果天气好，就沿着河边骑一圈。',
  '把会议时间改到下午三点，地点保持不变。'
]
const newLog=()=>({on:false,local:[],cards:new Map(),tab:'mac',query:'',seq:0,generation:0})
let logbook=newLog(),pendingTake=null
function card(){
 const id=deviceName()
 if(!logbook.cards.has(id)){
  const device=new DeviceLCD.Navigation()
  device.card='none'
  logbook.cards.set(id,{device,folders:new Set(),contents:new Map(),get present(){return device.canRead},copy:false,items:[],wave:0})
 }
 const drive=logbook.cards.get(id)
 if(scenario==='firmware'&&!drive.cardChosen){
  drive.device.card='rw'
  drive.cardChosen=true
 }
 return drive
}
const canSeeCard=()=>connected()&&matched&&card().present
const canMirror=()=>logbook.on&&canSeeCard()&&card().device.card==='rw'&&card().copy
const placeName=()=>logbook.tab==='mac'?tr('这台 Mac'):tr('ADV 的 SD 卡')
const entries=()=>logbook.tab==='mac'?logbook.local:canSeeCard()?card().items:[]
const logSwitch=()=>toggle('saveHistory',tr('保存听写记录'),logbook.on)
const cardSummary=()=>!connected()?tr('设备未连接，仍可使用 Mac 记录。'):!matched?tr('匹配此 Mac 后即可使用 SD 卡。'):!card().present?tr('未插卡。Mac 可以独立保存记录。'):!logbook.on?tr('已模拟插卡。先开启 Mac 记录即可保存副本。'):canMirror()?tr('仅将开启后产生的新记录复制到卡上。'):tr('已模拟插卡。开启后只复制新记录。')
function startLogSession(){
 if(!logbook.on||!ready())return null
 return {book:logbook,generation:logbook.generation,device:deviceName(),mirror:canMirror(),locale:logbook.locale,start:Date.now(),profile:saved.profile==='type'?'Typeless':'普通长按'}
}
function receiveExample(session,example=''){
 if(!session||session.book!==logbook||session.generation!==logbook.generation||!logbook.on||!ready()||session.device!==deviceName())return ''
 const text=example||tr(transcriptExamples[logbook.seq%transcriptExamples.length])
 const item={id:++logbook.seq,text,device:session.device,locale:session.locale,profile:session.profile,time:new Date(),duration:Math.max(1,Math.round(((session.end??Date.now())-session.start)/1000))}
 logbook.local.unshift(item)
 const mirror=session.mirror&&canMirror()
 if(mirror){
  const disk=card(),dir='FOVEA',name=item.id.toString(16).padStart(32,'0')+'.txt'
  const blob=new Blob([item.text],{type:'text/plain;charset=utf-8'})
  if(blob.size>disk.device.free*1048576||disk.device.files.some(f=>f[0]===dir&&f[1]===name)){
   disk.copy=false
   return 'Mac'
  }
  disk.folders.add(dir);disk.contents.set(dir+'/'+name,blob)
  disk.device.files.push([dir,name,blob.size/1048576])
  disk.items.unshift({...item})
 }
 if($('logPanel'))drawHistory()
 return mirror?tr('Mac 和 SD 卡'):'Mac'
}
function flipHistory(){
 logbook.on=!logbook.on
 logbook.generation++
 if(!logbook.on)for(const drive of logbook.cards.values())drive.copy=false
 render()
 say(logbook.on?tr('已开启。只记录此后的听写示例。'):tr('已停止新增记录，已有文字仍可查看。'))
}
function changeCard(){
 if(!connected()||!matched)return
 const drive=card()
 drive.cardChosen=true;drive.device.changeCard(drive.present?'none':'rw');drive.copy=false
 logbook.tab='mac';logbook.query=''
 drawHistory()
 say(drive.present?tr('已模拟插卡，请单独开启 SD 卡副本。'):tr('已模拟拔卡，卡内已有记录保留。'))
}
function historyArt(){
 return `<svg class="noteDrawing" viewBox="0 0 180 100" aria-hidden="true">
 <path d="M7 82h166" stroke="#dbe1e8" stroke-width="1.5" stroke-linecap="round"/>
 <g fill="#e9eef4"><rect x="33" y="18" width="111" height="63" rx="9" transform="rotate(-7 88 50)"/></g>
 <rect x="43" y="11" width="101" height="71" rx="8" fill="#fff" stroke="#cad3dc" stroke-width="1.7"/>
 <g stroke="#233449" stroke-linecap="round" stroke-width="3.4"><path d="M59 36v3m7-10v17m7-21v25m7-17v9m7-13v17m7-22v27m7-20v13m7-9v5m7-11v17m7-13v9m7-6v3"/></g>
 <path d="M59 61h66M59 70h34" stroke="#c9d3dd" stroke-linecap="round" stroke-width="3.5"/>
 <path d="M18 34h10m-5-5v10m131-18h8m-4-4v8" stroke="#ee692d" stroke-width="2.5"/>
 <g transform="translate(113 49) scale(2.5)" shape-rendering="crispEdges"><path fill="#fff" stroke="#fff" stroke-width="2" d="M1 10V6h1V1h2v1h1v1h8V2h1V1h2v5h1v5h-2v2H3v-2H1Z"/>
 <path fill="#f97a34" d="M1 10V6h1V1h2v1h1v1h8V2h1V1h2v5h1v5h-2v2H3v-2H1Z"/>
 <path fill="#fff3dd" d="M4 6h10v5H4z"/><path fill="#1b283b" d="M5 7h2v2H5zm6 0h2v2h-2zM8 9h2v1H8z"/></g></svg>`
}
function historyPanel(){
 const local=logbook.local.length
 const accessible=canSeeCard()
 if(!accessible)logbook.tab='mac'
 const scope=accessible?seg('logTab',[['mac','Mac · '+local],['sd',tr('SD 卡 · ')+card().items.length]],logbook.tab,tr('查看存储位置')):'<div class="historyScope">'+tr('本机记录')+' <span>'+local+(uiLocale.language==='en'?'':' 条')+'</span></div>'
 const count=entries().length
 return `<div class="historyTools">${scope}
 ${count?`<div class="historyFilters"><label class="historySearch">${icon('search')}<input id="findRecord" type="search" aria-label="${tr('搜索听写记录')}" placeholder="${tr('搜索文字')}" value="${esc(logbook.query)}" autocomplete="off" spellcheck="false"></label>${btn('clearLogs',tr('清空'),'plain',uiLocale.language==='en'?'Clear history on '+placeName():'清空'+placeName()+'上的记录')}</div>`:''}</div>
 <div id="logPanel" aria-live="polite"></div>`
}
function logSummary(item){
 const when=item.time.toLocaleTimeString(uiLocale.language,{hour:'2-digit',minute:'2-digit',second:'2-digit',hour12:false})
 const copy=logbook.tab==='mac'&&canSeeCard()&&card().items.some(i=>i.id===item.id)
 return `<article class="logEntry">
 <div class="grow"><p id="logText-${item.id}" class="textBody">${esc(item.text)}</p>
 <div class="logMeta"><time>${when}</time><span>${esc(tr(item.profile))} · ${item.duration} ${tr('秒')}</span><span class="deviceSource">${esc(item.device)}</span>
 ${copy?'<span class="mirror">'+icon('sdcard')+''+tr('已有副本')+'</span>':''}</div></div>
 <div class="logAction">${ib('copyLog:'+item.id,'copy',tr('复制文字'))+ib('deleteLog:'+item.id,'trash',tr('删除此条记录'))}</div></article>`
}
function showEntries(){
 if(!$('logPanel'))return
 const q=logbook.query.trim().toLocaleLowerCase()
 const rows=entries().filter(r=>r.text.toLocaleLowerCase().includes(q))
 if(rows.length){$('logPanel').innerHTML=rows.map(logSummary).join('');return}
 let title,detail,action=''
 if(q){title=tr('没有找到相关记录');detail=tr('换个关键词，或清除搜索条件。');action=btn('resetQuery',tr('清除搜索'))}
 else if(logbook.tab==='sd'&&!canMirror()){
  title=tr('这张卡上还没有记录');detail=tr('开启 SD 卡副本后，新听写会同时保存在 Mac 和这张卡上。')
 }else if(!logbook.on){
  title=tr('听写记录已关闭');detail=tr('开启后，可以在这里查找和复制听写过的文字。');action=btn('enableLogs',tr('开启记录'),'btn primary')
 }else if(!audioReady()){
  title=tr('语音输入待设置');detail=audioDetail();action=btn('nav:voice',tr('设置语音'))
 }else if(!ready()){
  title=tr('等待下一次听写');detail=tr('连接设备并启动语音桥后，可以按住 G0 试用。')
  action=hasDot()?btn('nav:connect',tr('连接与匹配')):btn('nav:home',tr('接入 ADV'))
 }else{
  title=tr('还没有听写记录');detail=tr('点一下「模拟一次听写」，或者按住下方按钮再松开。')
  action=talkButton()+'<span class="caption" id="testNote">'+tr('只生成示例文字，不调用麦克风。')+'</span>'
 }
 $('logPanel').innerHTML=`<div class="logEmpty">${historyArt()}<h2>${title}</h2><p>${detail}</p>${action}</div>`
}
function drawHistory(){
 const inserted=canSeeCard()
 const controls=inserted?btn('card',tr('模拟拔卡'),'plain')+btn('toggle:copySD','','toggle',tr('同时保存到 ADV 的 SD 卡'),`role="switch" aria-checked="${canMirror()}" ${logbook.on&&card().device.card==='rw'?'':'disabled'}`):
   btn('card',tr('模拟插卡'),'btn','',connected()&&matched?'':'disabled')
 $('page').innerHTML=`<section class="historyPage">
 <div class="storageRow"><div class="storageIcon ${logbook.on?'enabled':''}">${icon('history')}</div>
 <div class="grow"><h3>${tr('在 Mac 上保存听写记录')}</h3><p>${logbook.on?tr('仅保存最终文字，不保留音频。'):logbook.local.length?tr('已暂停新增，已有记录仍可查看。'):tr('默认关闭。开启后仅保存识别文字，不保留音频。')}</p></div>${logSwitch()}</div>
 <div class="storageRow"><div class="storageIcon ${canMirror()?'enabled':''}">${icon('sdcard')}</div><div class="grow"><h3>${tr('ADV 的 SD 卡副本')}</h3><p>${cardSummary()}</p></div><div class="storageActions">${controls}</div></div>
 <div id="historyPanel">${historyPanel()}</div>
 <div class="logFooter">${icon('info')}<span>${tr('演示数据仅保留到本页刷新。未读取 Typeless 历史或写入 SD 卡。')}</span></div></section>`
 showEntries()
}
function removeLog(id){
 const selected=id?entries().find(i=>i.id===id):null
 if(!entries().length||(id&&!selected))return
 const count=selected?tr('这条记录'):uiLocale.language==='en'?(entries().length===1?'1 entry':'all '+entries().length+' entries'):'全部 '+entries().length+' 条记录'
 const prompt=uiLocale.language==='en'?'Delete '+count+' from '+placeName()+'? ':'将删除'+placeName()+'上的'+count+'。'
 const other=logbook.tab==='mac'?tr('SD 卡上的副本不受影响。'):tr('Mac 上的记录不受影响。')
 openDialog(selected?tr('删除听写记录'):tr('清空听写记录'),`<p class="sub">${prompt}${other}</p>${selected?'<p class="logDeleteText">'+esc(selected.text)+'</p>':''}`,cancel()+btn('confirmLogDelete:'+(id||'all'),selected?tr('删除'):tr('全部清空'),'btn danger'))
}
async function copyLog(id){
 const item=entries().find(i=>i.id===id)
 if(!item)return
 try{await navigator.clipboard.writeText(item.text);say(tr('已复制文字'))}
 catch{
  const el=$('logText-'+id)
  if(!el)return
  const range=document.createRange();range.selectNodeContents(el)
  const selection=window.getSelection();selection.removeAllRanges();selection.addRange(range)
  say(tr('文字已选中，可用 ⌘C 复制。'))
 }
}
