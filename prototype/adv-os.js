// Shared 240 × 135 simulation. Classic pets use 16 × 16 indexed bitmaps.
const AdvOS=(()=>{
 const pets=[
  ['橘猫',AdvTheme.pets[0].accent,'#da6b34',AdvTheme.pets[0].bg,[
   '................','...##......##...','..#aa#....#aa#..','..#ara####ara#..','..#aabaabbaaa#..','..#aaaaaaaaaa#..','.#aaaaaaaaaaaa#.','.#aaeeawwaeeaa#.','.#arraw##warrI#.','..#aawwwwwwaa#..','...##aaaaaa##.##','...#abawwwba##a#','...#aawwwwaa#ab#','..#aww#bb#wwab#.','..############..','................']],
  ['星犬',AdvTheme.pets[1].accent,'#b57a47',AdvTheme.pets[1].bg,[
   '................','................','.....######.....','...##aaaaaa##...','..#bbaaaaawbb#..','.#bbbaaawwwabb#.','.#bb#aaaaaa#bb#.','.#bb#aeeaee#bb#.','..##arw##wrw##..','...#awwwwwwa#...','....##bbbb##....','..##a#rrrr#a#...','.#abaawwwwaa#...','..#abw#bb#wwa#..','...##########...','................']],
  ['雪兔',AdvTheme.pets[2].accent,'#d5b8db',AdvTheme.pets[2].bg,[
   '...##....##.....','..#aa#..#aa#....','..#ar#..#ra#....','..#ar#..#ra#....','..#aa####aa#....','..#aaaaaaaaa#...','.#aaaaaaaaaaa#..','.#aaeeaaaeeaa#..','.#arraa#aarrI#..','..#aaaaaaaaa#...','...##aaaaa##....','...#aa#rr#aa##..','...#aawwwwaa#a#.','..#abb#bb#bba#..','..###########...','................']],
  ['青蛙',AdvTheme.pets[3].accent,'#40ad89',AdvTheme.pets[3].bg,[
   '................','................','...###....###...','..#www####www#..','..#wee#aaawee#..','..#www#aaawww#..','.#aaaaaaaaaaaa#.','.#arraaaaaarrI#.','.#aaa######aaa#.','..#aaaaaaaaaa#..','...#aawwwwaa#...','..#baawwwwaab#..','.#abaaawwaaaba#.','.#bb#aw##wa#bb#.','..############..','................']],
  ['企鹅',AdvTheme.pets[4].accent,'#3e54a2',AdvTheme.pets[4].bg,[
   '................','......###.......','....##aaa##.....','...#aaaaaaa#....','..#aaawwwaaa#...','..#awwwwwwwa#...','..#aweewweewa#..','..#awwwoowwwa#..','..#arwwoowwra#..','.#aawwwwwwwaa#..','.#a#wwwwwww#aa#.','.#b#wwwwwww#bb#.','..#bawwwwwab##..','...#ooo##ooo#...','...##########...','................']],
  ['小电波',AdvTheme.pets[5].accent,'#529bd1',AdvTheme.pets[5].bg,[
   '.......rr.......','.......rr.......','.......##.......','...##########...','..#aaaaaaaaaa#..','..#a########a#..','.#ba#cc##cc#ab#.','.#ba#cc##cc#ab#.','..#a########a#..','..#aaaaaaaaaa#..','...###bbbb###...','..#ab#arra#ba#..','...##aaoraa##...','....#bb##bb#....','....#######.....','................']]
 ]
 pets.push(...AdvArt.designs.map(d=>[d.name,d.ink,d.tint,d.bg]))
 const names=['伙伴桌面','Agent 监控','键盘配置','系统设置']
 // Mirrors firmware/DotADV/Keys.hpp reservedKey(), including Fn+Space.
 const reservedKey=(level,i)=>i===28||level===1&&[19,21,22,24,34,41,55].includes(i)
 const quick=['恢复默认','Cmd+C','Cmd+V','Cmd+Z','Ctrl+Opt+V','F19','无动作']
 const settings=['语音激活键','连接详情','语言','切回打字']
 const fmt=t=>new Date(t).toTimeString().slice(0,5)
 const messagePages=item=>Array.from(item?.text||'').join('').match(/.{1,28}/gu)||['']
 // Temporary screen examples stay separate from the user's event history.
 const scenarios=[
  ['run','运行中','运行中','正在检查键盘映射'],
  ['wait','询问','待确认','允许写入配置吗？'],
  ['stop','终止','已终止','你已中断任务'],
  ['done','完成','已完成','键盘映射已更新'],
  ['fail','失败','出错了','配置文件读取失败']
 ]
 const motion=matchMedia('(prefers-reduced-motion: reduce)')
 function sprite(c,i,x,y,z,t=0){
  const [,a,b,ink,bitmap]=pets[i],inks={'#':ink,a,b,w:'#fff8e9',e:'#221b30',o:'#ff9937',r:'#fa8782',c:'#91fff2',I:a}
  const blink=t%46===32||t%46===33
  bitmap.forEach((line,row)=>[...line].forEach((code,n)=>{
   if(code==='.')return
   c.fillStyle=inks[code]
   const eye=code==='e'||code==='c'
   if(eye&&blink)c.fillStyle=i===5?ink:i===3||i===4?inks.w:a
   c.fillRect(x+n*z,y+row*z,z,z)
   if(eye&&blink){c.fillStyle=inks[code];c.fillRect(x+n*z,y+row*z+z-1,z,1)}
  }))
 }
 // Keep time per LCD. A pose fixes the artwork, never the animation clock.
 const reactions=new WeakMap()
 function companion(c,id,poses,state,t,theme,rect,example){
  if(motion.matches){AdvArt.draw(c,id,47,67,poses,state);return}
  const key=AdvArt.current(id,poses,state)[0],tag=key+'/'+state
  let last=reactions.get(c)
  if(!last||tag!==last.tag||t<last.start){
   last={tag,start:t}
   reactions.set(c,last)
  }
  const age=t-last.start,run=state==='run',done=state==='done',wait=state==='wait'
  const arc=(u,length,h)=>u<0||u>=length?0:Math.round(h*4*u*(length-u)/(length*length))
  const beat=t%(run?11:30)
  let lift=arc(beat,7,run?3:2)
  if(!['fail','stop'].includes(state))lift+=arc(age,5,4)
  if(done)lift+=arc(age-5,4,2)
  if(wait)lift+=arc(t%20-8,5,2)
  const dx=state==='fail'&&age<5?[-2,2,-1,1,0][age]:0
  const swim=id===8||id===11
  if(swim)lift+=Math.round(1.5*Math.sin(t*.40))
  if(id===7&&run)lift+=arc(beat-6,4,2)
  // This is the 84px device tile plus its overscan. Never touch text or either bar.
  c.save();c.beginPath();c.rect(0,21,94,92);c.clip()
  lift=Math.min(4,lift)
  c.translate(dx,-lift)
  AdvArt.draw(c,id,47,67,poses,state,false,lift)
  const {accent,ink}=theme
  function star(x,y,r,color=accent){
   if(r<=0)return
   rect(x-r,y,r*2+1,1,color);rect(x,y-r,1,r*2+1,color)
  }
  if(id===6){
   // A single travelling light leaves the Blossom silhouette intact.
   const angle=t*(run ? .32 : .16)
   for(let i=0;i<3;i++){
    const x=Math.round(Math.cos(angle-i*.24)*35),y=Math.round(Math.sin(angle-i*.24)*35)
    if(i)rect(47+x,67+y,2,2,i===1?accent:theme.muted)
    else star(47+x,67+y,2,ink)
   }
  }
  if(id===7&&example){
   for(let i=0;i<4;i++){
    const r=arc((t+i*4)%16,7,3)
    star(i&1?73:20,i&2?93:40,r)
   }
  }
  if(swim){
   for(let i=0;i<2;i++){
    const step=(t+i*9)%18
    if(step>14)continue
    const x=12+Math.round(Math.sin(step*.6+i)*2),y=(id===8?45:56)-step*2
    const r=step<6?1:2
    if(y-r<26)continue
    rect(x-r+1,y-r,2*r-1,1,accent);rect(x-r+1,y+r,2*r-1,1,accent)
    rect(x-r,y-r+1,1,2*r-1,accent);rect(x+r,y-r+1,1,2*r-1,accent)
   }
  }
  if(id===9){
   const u=t%(run?14:24)
   if(u<11){
    const x=key==='codex'?31:32,y=key==='codex'?87:84
    const step=2*u
    rect(x+step,y-Math.round(step*.35),2,3,'#70e9fc')
    rect(x+step,y-Math.round(step*.35)+1,1,1,'#ffffff')
   }
   star(73,69,arc(t%22,9,3))
  }
  // Eye positions in the cropped 84px raster, relative to the same fixed origin.
  const eyes={
   claude:[[30,53],[50,51]],'claude-waiting':[[30,53],[50,51]],'claude-done':[[30,53],[50,51]],
   whale:[[32,49],[52,46]],'whale-determined':[[29,69],[59,64]],'whale-sleepy':[[29,41],[48,41]]
  }[key]
  if(eyes){
   const blink=(t+id+4)%43
   if(blink===11||blink===12||state==='fail'&&age<4){
    for(const [column,row] of eyes){
     const big=key==='whale-determined',w=big?7:5,x=column+5,y=row+25
     rect(x-w,y-w,w*2+1,2*w+1,id===10?'#ffe5d3':'#ffe4dc')
     const lash=id===10?'#69362c':'#302354'
     rect(x-w+2,y+1,2*w-3,2,lash)
     rect(x-w,y,2,2,lash);rect(x+w-1,y,2,2,lash)
    }
   }
   if(id===10)star(77,42,arc(t%20,10,3),'#ffbd57')
  }
  if(done&&age<14||state==='idle'||id===AdvArt.fovea&&run){
   star(14,43,arc(t%16,8,3));star(85,89,arc((t+8)%16,8,2))
  }
  c.restore()
 }
 // All glyphs use the same 15 visible rows inside the 21-pixel status bar.
 const barHeight=21,iconHeight=15,iconTop=(barHeight-iconHeight)/2
 function directions(rect,x,y,ink){
  const mid=(iconHeight-1)/2,end=iconHeight-1
  for(let i=0;i<3;i++){
   const w=1+i*2
   rect(x+mid-i,y+i,w,1,ink);rect(x+mid-i,y+end-i,w,1,ink)
   rect(x+i,y+mid-i,1,w,ink);rect(x+end-i,y+mid-i,1,w,ink)
  }
  rect(x+mid-1,y+3,3,2,ink);rect(x+mid-1,y+end-4,3,2,ink)
  rect(x+3,y+mid-1,2,3,ink);rect(x+end-4,y+mid-1,2,3,ink)
 }
 function statusIcons(rect,s,accent,bar,green,muted){
  const idle='#8b9bae',link='#81caff',kbd=s.keyboard?green:idle,mic=s.mic?green:idle
  const mark=(x,y,w,h,fill)=>rect(x,iconTop+y,w,h,fill)
  function slash(x){
   for(let i=0;i<iconHeight-1;i++)mark(x+i-1,i,5,2,bar)
   for(let i=0;i<iconHeight-1;i++)mark(x+i,i,2,2,'#ff977d')
  }
  // Keyboard and microphone
  mark(8,0,22,iconHeight,kbd);mark(10,2,18,11,bar)
  for(let i=0;i<4;i++)mark(12+i*4,4,2,2,kbd)
  mark(12,9,2,2,kbd);mark(16,9,6,2,kbd);mark(24,9,2,2,kbd)
  if(!s.keyboard)slash(12)
  mark(43,0,4,8,mic);mark(42,1,6,6,mic)
  mark(38,4,2,5,mic);mark(50,4,2,5,mic)
  mark(39,8,2,2,mic);mark(49,8,2,2,mic);mark(40,9,10,2,mic)
  mark(44,11,2,2,mic);mark(41,13,8,2,mic)
  if(!s.mic)slash(38)
  // Local navigation or text insertion
  mark(61,2,1,11,'#45566c')
  if(s.nav!==false)directions(rect,72,iconTop,accent)
  else{
   mark(74,0,11,2,accent);mark(78,2,3,11,accent);mark(74,13,11,2,accent)
  }
  // Active keyboard transport
  if(s.usb){
   mark(150,0,2,13,link);mark(149,1,4,2,link);mark(148,3,6,1,link)
   mark(143,6,4,3,link);mark(144,5,2,5,link);mark(145,9,2,2,link);mark(146,10,5,2,link)
   mark(155,4,4,4,link);mark(156,8,2,1,link);mark(155,9,2,1,link);mark(152,9,4,2,link)
   mark(148,12,6,2,link);mark(149,11,4,4,link)
  }else{
   const blue=s.ble?link:idle
   mark(150,0,2,iconHeight,blue)
   // Mirror both halves around the central crossing.
   for(let i=0;i<5;i++){
    mark(145+i,3+i,2,1,blue);mark(145+i,11-i,2,1,blue)
   }
   for(let i=0;i<4;i++){
    mark(151+i,i,2,1,blue);mark(151+i,14-i,2,1,blue)
    mark(151+i,7-i,3,1,blue);mark(151+i,7+i,3,1,blue)
   }
   if(!s.ble)slash(144)
  }
  // Battery, including its empty and low-charge states
  mark(168,0,22,iconHeight,muted);mark(170,2,18,11,bar);mark(191,5,2,5,muted)
  mark(171,3,Math.max(0,Math.round(s.battery*.16)),9,s.battery<20?'#ffa75d':green)
 }
 // Activity occupies its own 20 px column so the mark and text never shift.
 function activity(c,rect,state,x,y,t,theme){
  const palette=theme.states
  const color=palette[state],paint=(dx,dy,w,h)=>rect(x+dx,y+dy,w,h,color)
  if(state==='run'){
   const ring=[[0,-8],[6,-6],[8,0],[6,6],[0,8],[-6,6],[-8,0],[-6,-6]]
   ring.forEach(([dx,dy],i)=>{
    c.globalAlpha=1-((t+8-i)%8)*.11
    paint(dx-2,dy-2,4,4)
   })
   c.globalAlpha=1
  }else if(state==='wait'){
   c.globalAlpha=.84+.16*Math.cos(t*Math.PI/10)
   // A speech bubble with a punched-out question mark.
   paint(-9,-8,18,15);paint(-6,7,5,2);paint(-6,9,3,2)
   for(const [dy,dx,w,h] of [[-6,-3,6,2],[-5,-4,2,3],[-5,2,2,4],[-2,0,3,2],[-1,-1,2,3],[3,-1,2,2]]){
    rect(x+dx,y+dy,w,h,theme.bg)
   }
   c.globalAlpha=1
  }else if(state==='stop'){
   paint(-8,-8,16,16)
  }else if(state==='done'){
   for(let i=0;i<6;i++)paint(-9+i,-1+i,3,3)
   for(let i=0;i<12;i++)paint(-4+i,4-i,3,3)
  }else if(state==='fail'){
   for(let i=-7;i<7;i++){paint(i,i,3,3);paint(i,-i-1,3,3)}
  }else paint(-5,-2,10,4)
 }
 function statusDescription(s,tr){
  return [s.keyboard?tr('键盘就绪'):tr('键盘未连接'),s.mic?tr('语音就绪'):tr('语音不可用'),s.nav===false?tr('打字模式'):tr('导航模式'),
   s.usb?'USB':s.ble?tr('蓝牙'):tr('离线'),s.battery>=0?tr('电量')+' '+s.battery+'%':tr('电量未知')].join(tr('，'))
 }
 function draw(c,s){
  if(s.translate)return drawDisplay(c,s,s.translate)
  uiLocale.withLanguage(s.language,()=>drawDisplay(c,s,tr))
 }
 // All companion pages share the same body and bars, including submenus.
 function panel(c,rect,s){
  const theme=AdvTheme.pets[s.pet??0],bar=AdvTheme.bar
  rect(0,0,240,135,bar.bg)
  rect(0,barHeight,240,113-barHeight,theme.bg)
  statusIcons(rect,s,theme.accent,bar.bg,'#7befbb',bar.muted)
  if(s.activeLayer)AdvLCD.label(c,94,4,1,bar.ink,'L'+s.activeLayer)
  AdvLCD.line(c,s.battery>=0?s.battery+'%':'--',232,barHeight/2,bar.ink,36,'right')
  return theme
 }
 function drawDisplay(c,s,tr){
  const actions=s.actions||quick
  const rows=s.drive?[...settings,'固件更新','Wi-Fi']:s.wifiUpdate?[...settings,'固件更新']:settings
  const {pet=0,view=0,nav=true,feed=[],agent=0,detail=0,sub='',key=0,layer=0,choice=0,setting=0}=s
  AdvLCD.begin(c,[view,sub,pet,agent,detail,nav,s.language].join('/'),s.paused)
  const t=motion.matches?0:s.tick||0,name=tr(pets[pet][0])
  const {ink:white,muted:gray}=AdvTheme.bar
  const rect=(x,y,w,h,color)=>{c.fillStyle=color;c.fillRect(x,y,w,h)}
  c.save()
  const theme=panel(c,rect,s)
  const {ink,muted,accent,emphasis,states}=theme
  const text=(v,x,y,color=ink,max=232-x,f=1)=>AdvLCD.line(c,v,x,y,color,max,'left',f)
  const right=(v,y,color=muted,max=119)=>AdvLCD.line(c,v,232,y,color,max,'right')
  function summaryLine(){
   const prefix=focused.name===name||s.example?'':focused.name+':'
   const w=AdvLCD.width(prefix,0)
   if(w)AdvLCD.label(c,95,92,0,muted,prefix)
   text(entry.text,95+w,96,ink,139-w)
  }
  const focused=feed[agent]||feed[0],entry=focused?.items[detail]||focused?.items[0]
  const board=view<2&&s.taskPanel?.({c,s,tr,t,theme,rect,text,right,focused,entry,fmt})
  const summary=board?tr('，')+board.description:entry&&view<2?tr('，')+focused.name+' '+entry.label+tr('，')+entry.text:''
  const languageName=code=>code==='en'?'English':'简体中文'
  const selected=view!==3?'':tr('，')+(sub==='language'?tr('语言')+' · '+languageName(s.pendingLanguage):
    tr(rows[setting])+(setting===2?' · '+languageName(s.language):''))
  const description=tr(names[view])+(view===0?' · '+name:'')+tr('，')+statusDescription(s,tr)+summary+selected
  if(c.canvas.getAttribute('aria-label')!==description)c.canvas.setAttribute('aria-label',description)
  let hint=[tr('↑↓ 换伙伴'),tr('↑↓切换 Enter看'),tr('↑↓选层 Enter改'),tr('↑↓选择 Enter开')][view],title=tr(names[view])
  if(view===0){
   const busy=entry?.state==='run',bounce=t%(busy?12:28)<5?2:0
   const design=AdvArt.design(pet)
   if(design){
    companion(c,pet,s.poses,entry?.state||'idle',t,theme,rect,s.example)
   }else{
    rect(19,95,58,4,'#11182788');rect(25,99,46,2,'#11182766')
    sprite(c,pet,15,35-bounce,4,t)
    for(const [x,y] of [[10,56],[76,37],[78,85]]){
     const v=(t+x)%28<10?1:2
     rect(x-v,y,2*v+1,1,accent);rect(x,y-v,1,2*v+1,accent)
    }
   }
   if(board)board.home()
   else if(entry){
    const color=states[entry.state]
    if(pet===AdvArt.fovea)AdvArt.wordmark(c,96,30)
    else text(name,96,39,ink,92,/^[A-Za-z]+$/.test(name)?2:1)
    right(fmt(Date.now()),39,muted,44)
    activity(c,rect,entry.state,107,67,t,theme)
    text(entry.label,125,67,color,busy?77:107)
    if(busy)for(let i=0;i<3;i++){
     c.globalAlpha=(Math.floor(t/3)%4)>i?1:.23
     rect(208+i*8,70,4,4,color)
    }
    c.globalAlpha=1
    summaryLine()
   }else{
    text(fmt(Date.now()),96,45,ink,138,3)
    if(pet===AdvArt.fovea)AdvArt.wordmark(c,96,64)
    else text(name,96,73,emphasis,design?124:64)
    text(s.empty||tr('暂无 Agent 消息'),96,96,muted,136)
   }
  }else if(view===1){
   if(board)({hint,title}=board.monitor())
   else if(!entry){
    text(tr('Agent 监控'),10,46);text(s.empty||tr('等待 Hook 事件'),10,79,muted)
    hint=tr('← → 翻页')
   }else if(s.live && sub!=='log'){
    const start=Math.max(0,detail-2)
    focused.items.slice(start,start+3).forEach((item,i)=>{
     const y=37+i*28,selected=i+start===detail
     if(selected)rect(5,y-12,230,24,accent)
     text(item.label,10,y,selected?AdvTheme.selectedInk:emphasis,91)
     text(item.text||focused.name,104,y,selected?AdvTheme.selectedInk:ink)
    })
   }else{
    const log=sub==='log'
    text(focused.name+' '+focused.tag,8,39,ink,136)
    activity(c,rect,entry.state,153,39,t,theme)
    right(entry.label,39,states[entry.state],64)
    const parts=messagePages(entry),part=log?(s.part||0)%parts.length:0
    if(log&&entry.excerpt){
     const chars=Array.from(parts[part])
     text(chars.slice(0,14).join(''),8,59,ink,224)
     text(chars.slice(14,28).join(''),8,77,ink,224)
    }else text(entry.text,8,68,ink,224)
    text(fmt(entry.at)+' '+(s.live?tr('本机'):tr('示例')),8,97,muted,104)
    right(log?tr('消息 ')+(detail+1)+'/'+focused.items.length:tr('会话 ')+(agent+1)+'/'+feed.length,97,emphasis)
    if(log)hint=parts.length>1?tr('←→ 更多 ')+(part+1)+'/'+parts.length:tr('↑↓历史 Esc返回')
   }
  }else if(view===2){
   const l=s.layers[layer]
   const displayKey=s.labels[key],output=tr(l.values[key]).replace('按住进入 L',tr('按住进入 L'))
   text('L'+layer+' '+l.name,10,39,emphasis,145)
   right(sub==='action'?tr('选择动作'):sub==='keys'?tr('选择按键'):(layer+1)+' / '+s.layers.length,39,muted,72)
   if(!sub){
    text(l.changes?tr('已改 ')+l.changes+tr(' 个键'):tr('默认键位'),10,73)
    text(tr('Enter 选择要修改的按键'),11,98,muted)
    hint=tr('↑↓ 切换层')
   }else{
    text(displayKey,10,67,ink,76);text('→',89,67,muted)
    text(sub==='action'?tr(actions[choice]):output,110,67,ink,123)
    if(sub==='action'){
     text(tr('当前为 ')+output,10,97,muted,152)
     right((choice+1)+' / '+actions.length,97,emphasis,64)
     hint=tr('↑↓选 Enter存')
    }else{
     for(let i=0;i<56;i++){
      const x=10+i%14*11,y=85+Math.floor(i/14)*6
      if(i===key&&theme.mode==='light')rect(x-1,y-1,11,6,ink)
      rect(x,y,9,4,i===key?accent:theme.key)
     }
     right((s.reserved?s.reserved(layer,key):reservedKey(layer,key))?tr('保留键'):tr('Enter改'),97,muted,58)
     hint=tr('方向键选键')
    }
   }
  }else if(s.drive&&sub==='wifi'){
   const en=s.language==='en',i=s.netRow||0
   const action=(en?['Scan networks','Join saved network','Disconnect','Forget network']:
     ['扫描附近网络','连接已保存网络','断开连接','忘记网络'])[i]
   rect(0,0,240,21,AdvTheme.bar.bg)
   text('Wi-Fi',9,10,accent);text('2.4 GHz',92,10,white)
   text(en?'Network':'网络设置',9,38,muted);text(action,9,66,emphasis)
   AdvLCD.label(c,9,90,0,accent,(i+1)+'/4')
   text(en?'↑↓ select   Enter open':'↑↓选择    Enter 打开',9,124,white)
   c.canvas.setAttribute('aria-label','Wi-Fi · '+action)
   c.restore();AdvLCD.present(c);return
  }else if(s.wifiUpdate&&sub==='wireless'){
   // Local navigation only. Never ask for credentials or model a real network.
   const en=s.language==='en',i=s.airRow||0
   const name=(en?['Update mode','Network name','Password','Server','Check now','Forget network']:
     ['更新方式','网络名称','密码','更新源','检查更新','忘记网络'])[i]
   const value=(en?['Off','Not set','Not set','Not set','Set up and enable updates','Clear network and server']:
     ['关闭','未设置','未设置','未设置','请先配置并开启更新','清除网络和更新源'])[i]
   const note=(en?['Set network, password and server','Changing network clears password','8-63 chars, saved on device',
     'HTTPS host or host/folder','Tested releases only','Up/down to select']:
     ['先填网络、密码和更新源','修改网络会清除密码','8-63 位，保存在本机','HTTPS 域名或域名/目录','仅检查实机验证版','上下选择'])[i]
   rect(0,0,240,21,AdvTheme.bar.bg)
   text(tr('固件更新'),9,10,accent)
   text('Wi-Fi',185,10,white)
   text(name,9,35,muted);text(value,9,59,emphasis);text(note,9,92,ink)
   AdvLCD.label(c,8,117,0,accent,(i+1)+'/6')
   text(en?'↑↓ select   Enter open':'↑↓选择    Enter 打开',39,124,white)
   c.canvas.setAttribute('aria-label',tr('固件更新')+' · '+name+' · '+value)
   c.restore();AdvLCD.present(c);return
  }else if(sub==='language'){
   text('语言 / Language',10,33,ink)
   ;['zh-CN','en'].forEach((code,i)=>{
    const y=48+i*28,sel=code===s.pendingLanguage
    if(sel)rect(6,y-4,228,24,accent)
    text(languageName(code),14,y+8,sel?AdvTheme.selectedInk:ink)
    if(code===s.language)rect(214,y+5,6,6,sel?AdvTheme.selectedInk:emphasis)
   })
   title=tr('语言')
   hint=tr('↑↓选 Enter存')
  }else{
   rows.forEach((item,i)=>{
    const row=i-Math.max(0,setting-4)
    if(row<0||row>=5)return
    const y=s.wifiUpdate?31+row*18:33+row*22,sel=i===setting
    if(sel)rect(6,y-(s.wifiUpdate?9:10),228,s.wifiUpdate?18:20,accent)
    text(tr(item),13,y,sel?AdvTheme.selectedInk:ink,125)
    text([s.profile,s.usb?'USB':s.ble?'BLE':tr('离线'),languageName(s.language),'Fn + Enter','Wi-Fi','2.4 GHz'][i],i===4?168:146,y,sel?AdvTheme.selectedInk:muted,86)
   })
   if(s.drive){rect(236,23,2,89,muted);rect(236,23+Math.max(0,setting-4)*15,2,74,accent)}
  }
  if(!nav){
   AdvLCD.line(c,'Fn + Enter',207,124,white,96,'right')
   directions(rect,216,117,accent)
  }
  if((s.language||uiLocale.language)==='en'&&!sub)title=['Buddy','Agents','Keys','Settings'][view]
  if(nav&&!sub)title=AdvLCD.width('< '+title+' >')<=104?'< '+title+' >':'<'+title+'>'
  text(title,8,124,nav?accent:gray,104)
  if(nav)right(hint,124,white,120)
  c.restore()
  AdvLCD.present(c)
 }
 return {pets,names,quick,reservedKey,settings,sprite,draw,panel,messagePages,scenarios}
})()
