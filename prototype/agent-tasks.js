// One entry in feed is one session. The newest event is its current state.
// The Mac and both copies of the LCD consume the same snapshot.
const AgentTasks=(()=>{
 const brands={
  codex:{name:'Codex',art:6},claude:{name:'Claude Code',art:7},deepseek:{name:'DeepSeek',art:8}
 }
 const rank={run:0,wait:1,fail:2,done:3,stop:4,idle:5}
 function summary(feed){
  const groups=[],bySource=new Map()
  let running=0,waiting=0
  for(const task of feed){
   const {source,items:[latest]}=task
   let group=bySource.get(source)
   if(!group){
    group={source,...brands[source],tasks:[],running:0,waiting:0}
    groups.push(group);bySource.set(source,group)
   }
   group.tasks.push(task)
   if(latest.state==='run'){group.running++;running++}
   if(latest.state==='wait'){group.waiting++;waiting++}
  }
  for(const g of groups)g.tasks.sort((a,b)=>rank[a.items[0].state]-rank[b.items[0].state])
  groups.sort((a,b)=>a.art-b.art)
  return {running,waiting,groups,bySource}
 }
 function question(task){
  const item=task?.items[0]
  if(!item?.prompt||item.state!=='wait')return null
  // Permissions start unselected so a second Enter cannot accidentally grant one.
  return {id:task.id,seq:item.seq,option:item.event==='PermissionRequest'?-1:0}
 }
 function pendingTask(s){
  const q=s.question
  if(!q||s.live)return
  return s.feed.find(t=>t.id===q.id&&t.items[0].seq===q.seq&&t.items[0].prompt)
 }
 // Move the cursor between groups, then tasks, then events. Keep s.agent as a
 // feed index so a new event can move a task without changing its selection.
 function move(s,dx,dy,key){
  if(key==='Escape'){
   s.sub=s.sub==='log'?'tasks':''
   s.detail=s.part=0
   return
  }
  const focused=s.feed[s.agent]
  if(!focused)return
  const {groups,bySource}=summary(s.feed),group=bySource.get(focused.source)
  const step=(i,n,d=dy)=>(i+n+d)%n
  if(key==='Enter'){
   if(!s.sub){
    s.sub='tasks'
    s.agent=s.feed.indexOf(group.tasks[0])
   }else if(s.sub==='tasks'||s.sub==='log'&&!s.detail){
    s.sub='log'
    if(!s.live&&!s.example)s.question=question(focused)
   }else return
   s.detail=s.part=0
  }else if(s.sub==='log'){
   if(dx)s.part=step(s.part,AdvOS.messagePages(focused.items[s.detail]).length,dx)
   else {s.detail=step(s.detail,focused.items.length);s.part=0}
  }else if(dy){
   const tasks=group.tasks
   const next=s.sub==='tasks'?tasks[step(tasks.indexOf(focused),tasks.length)]:
    groups[step(groups.indexOf(group),groups.length)].tasks[0]
   s.agent=s.feed.indexOf(next)
  }
 }
 // On the tiny RGB332 display thin orange strokes need extra contrast.
 // Cache a native-size mask. Larger Mac logos use the unmodified SVG raster.
 const smallMarks=new Map()
 function brand(c,source,x,y,h,light=true){
  let art=AdvArt.brandMark(brands[source].art,light)
  if(!art)return
  if(source==='claude'&&h<=16){
   const key=h+'-'+light
   if(!smallMarks.has(key)){
    const tile=document.createElement('canvas')
    tile.width=tile.height=h
    const g=tile.getContext('2d')
    g.imageSmoothingQuality='high'
    g.drawImage(art,0,0,h,h)
    g.globalCompositeOperation='source-in'
    g.fillStyle=light?'#ac471b':'#fa9359'
    g.fillRect(0,0,h,h)
    smallMarks.set(key,tile)
   }
   art=smallMarks.get(key)
  }
  const w=Math.round(art.width*h/art.height)
  c.imageSmoothingEnabled=true
  c.imageSmoothingQuality='high'
  c.drawImage(art,x-Math.floor(w/2),y-Math.floor(h/2),w,h)
 }
 const motion=matchMedia('(prefers-reduced-motion: reduce)')
 const cursors=new WeakMap()
 // Slide the selection only between adjacent rows of the same list.
 function cursor(c,key,target,step){
  const now=performance.now()
  let prev=cursors.get(c)
  if(!prev||prev.key!==key||prev.target!==target){
   const from=prev?.key===key&&Math.abs(prev.target-target)===step?prev.y:target
   prev={key,target,from,y:from,at:now}
   cursors.set(c,prev)
  }
  const remaining=motion.matches?0:Math.max(0,1-(now-prev.at)/140)
  prev.y=target+Math.round((prev.from-target)*remaining**3)
  return prev.y
 }
 function panel({c,s,tr,t,theme,rect,text,right,focused,entry,fmt}){
  if(!focused&&(s.view||!s.mic))return null
  const {running,waiting,groups,bySource}=summary(s.feed)
  const g=bySource.get(focused?.source),tasks=g?.tasks||[],taskIndex=tasks.indexOf(focused)
  const {ink,muted,accent,states}=theme,light=theme.mode==='light',black=AdvTheme.selectedInk
  const run=tr('运行中'),wait=tr('待确认'),state=e=>e.state==='done'?tr('已完成'):e.label
  const status=(n,w)=>n+' '+run+(w?' · '+w+' '+wait:'')
  const label=task=>task.title||tr('任务')+' #'+task.tag
  const ask=s.sub==='question'?entry?.prompt:null
  const description=ask?[g.name,ask.title,...ask.options,s.question.option>=0?tr('已选')+' '+ask.options[s.question.option]:tr('请选择')].join(' · '):
   !s.view?status(running,waiting)+' · '+(g?g.name+' '+entry.label+' '+entry.text:s.empty):
   !s.sub?groups.map(a=>a.name+' '+status(a.running,a.waiting)).join(' / ')+', '+tr('已选')+' '+g.name:
   g.name+' · '+label(focused)+' · '+entry.label+' · '+entry.text
  function band(x,y,w,h,col){
   rect(x+3,y,w-6,h,col);rect(x+1,y+1,w-2,h-2,col);rect(x,y+3,w,h-6,col)
  }
  function signal(x,y,color,phase=0){
   const levels=[4,8,12,7,10,5]
   for(let i=0;i<3;i++){
    const h=levels[(t+i*2+phase)%levels.length]
    rect(x+i*4,y-Math.floor(h/2),2,h,color)
   }
  }
  function pending(n,end,y,col,cutout){
   const w=AdvLCD.width(String(n)),x=end-w-17
   band(x,y-7,14,13,col)
   rect(x+3,y+6,4,2,col);rect(x+3,y+8,2,1,col)
   rect(x+6,y-5,2,5,cutout);rect(x+6,y+2,2,2,cutout)
   text(n,end-w,y,col,w)
  }
  function mark(e,x,y,color,bg=theme.bg){
   if(e.state==='run')signal(x-5,y,color)
   else if(e.state==='wait'){
    band(x-6,y-7,13,14,color)
    rect(x-1,y-5,2,6,bg);rect(x-1,y+3,2,2,bg)
   }else if(e.state==='done'){
    for(let i=0;i<4;i++)rect(x-5+i,y+i,2,2,color)
    for(let i=0;i<8;i++)rect(x-2+i,y+3-i,2,2,color)
   }else if(e.state==='fail'){
    for(let i=-4;i<=4;i++){rect(x+i,y+i,2,2,color);rect(x+i,y-i,2,2,color)}
   }else rect(x-4,y-4,8,8,color)
  }
  function arrow(y,col){
   for(let i=0;i<5;i++){
    rect(222+i,y-4+i,2,2,col);rect(222+i,y+4-i,2,2,col)
   }
  }
  function home(){
   const name=tr(AdvOS.pets[s.pet][0])
   if(s.pet===AdvArt.fovea)AdvArt.wordmark(c,96,30)
   else text(name,96,39,ink,92,/^[A-Za-z]+$/.test(name)?2:1)
   right(fmt(Date.now()),39,muted,44)
   const w=running>9?41:29
   band(96,54,w,27,accent)
   text(String(running),96+Math.floor((w-18*String(running).length)/2)+1,69,black,w,3)
   const x=96+w+(running>9&&waiting>9?2:6)
   text(run,x,67,ink,60)
   if(waiting)pending(waiting,232,67,states.wait,theme.bg)
   if(running&&(!waiting||running<10&&waiting<10))signal(waiting?193:219,67,states.run)
   // Keep the newest update legible even when the source name would scroll.
   if(g){
    brand(c,g.source,103,97,14,light)
    text(entry.text,115,97,ink,120)
   }else text(s.empty,96,97,muted,138)
  }
  function choices(){
   right(tr('示例询问'),10,AdvTheme.bar.ink,94)
   text(ask.title,8,35,ink,224)
   const many=ask.options.length===3,step=22,base=many?56:64
   const selected=s.question.option
   if(selected>=0){
    const y=cursor(c,'question-'+entry.seq,base+selected*step,step)
    band(4,y-10,229,20,accent)
   }
   ask.options.forEach((choice,i)=>{
    const y=base+i*step,sel=i===selected,fg=sel?black:ink
    const outline=sel?black:muted
    rect(12,y-4,10,10,outline);rect(13,y-3,8,8,sel?accent:theme.bg)
    if(sel)rect(15,y-1,4,4,black)
    text(choice,30,y,fg,194)
   })
   return {title:tr('Esc 稍后'),hint:tr('↑↓ Enter确认')}
  }
  function monitor(){
   if(!s.sub){
    const index=groups.indexOf(g),step=30
    const y=cursor(c,'agents',37+index*step,step)
    band(4,y-13,231,26,accent)
    groups.forEach((a,i)=>{
     const cy=37+i*step,sel=Math.abs(cy-y)<15,fg=sel?black:ink
     brand(c,a.source,24,cy,16,sel||light)
     text(a.name,40,cy,fg,89)
     if(a.waiting)pending(a.waiting,160,cy,sel?black:states.wait,sel?accent:theme.bg)
     if(a.running)signal(169,cy,sel?black:states.run,2*i)
     AdvLCD.line(c,a.running,211,cy+1,fg,28,'right',2)
     arrow(cy,sel?black:muted)
    })
    return {title:tr('Agent 监控'),hint:tr('↑↓选 Enter看')}
   }
   // Nested views keep the same title band and back affordance as Settings.
   rect(0,0,240,21,AdvTheme.bar.bg)
   brand(c,g.source,16,10,14,false)
   text(g.name,30,10,accent,94)
   if(ask)return choices()
   if(s.sub==='tasks'){
    right(g.running+' '+run,10,AdvTheme.bar.ink,100)
    const start=Math.max(0,taskIndex-3),step=22
    const y=cursor(c,'tasks-'+g.source,33+(taskIndex-start)*step,step)
    band(4,y-10,229,20,accent)
    tasks.slice(start,start+4).forEach((task,i)=>{
     const cy=33+i*step,e=task.items[0],sel=Math.abs(cy-y)<11,col=sel?black:states[e.state]
     mark(e,16,cy,col,sel?accent:theme.bg)
     text(label(task),30,cy,sel?black:ink,131)
     AdvLCD.line(c,state(e),226,cy,col,62,'right')
    })
    if(tasks.length>4){
     rect(236,24,2,86,theme.key)
     rect(236,24+Math.round(taskIndex*68/(tasks.length-1)),2,18,accent)
    }
    return {title:tr('Esc 返回'),hint:tr('↑↓选 Enter看')}
   }
   right('#'+focused.tag,10,AdvTheme.bar.ink,74)
   mark(entry,14,35,states[entry.state])
   text(label(focused),29,35,ink,133)
   right(state(entry),35,states[entry.state],64)
   const pages=AdvOS.messagePages(entry),part=(s.part||0)%pages.length
   // A line fits 14 CJK or 28 Latin characters. Keep English words together.
   const message=pages[part]
   if(AdvLCD.width(message)<=224){
    text(message,8,67,muted,224)
   }else{
    const chars=Array.from(message)
    let end=14
    while(end<chars.length&&AdvLCD.width(chars.slice(0,end+1).join(''))<=224)end++
    const space=chars.lastIndexOf(' ',end)
    if(space>0&&AdvLCD.width(chars.slice(space+1).join(''))<=224)end=space
    text(chars.slice(0,end).join(''),8,56,ink,224)
    text(chars.slice(end).join('').trimStart(),8,76,ink,224)
   }
   text(fmt(entry.at),8,99,muted)
   const length=focused.items.length
   if(length>1){
    const unit=Math.min(15,Math.floor(76/length)),block=Math.max(2,unit-2)
    if(length<=16)for(let i=0;i<length;i++)rect(57+i*unit,97,block,4,i===s.detail?theme.emphasis:theme.key)
    else{rect(57,98,73,2,theme.key);rect(57+Math.round(s.detail*67/(length-1)),96,6,6,theme.emphasis)}
   }
   right(tr('消息 ')+(s.detail+1)+'/'+length,99,muted,96)
   if(!s.detail&&entry.state==='wait'){
    if(s.live)return {title:tr('Esc 返回'),hint:tr('请在原应用处理')}
    if(entry.prompt&&!s.example)return {title:tr('Esc 返回'),hint:tr('Enter 回答')}
   }
   return {title:tr('Esc 返回'),hint:pages.length>1?tr('←→ 更多 ')+(part+1)+'/'+pages.length:length>1?tr('↑↓ 浏览历史'):''}
  }
  // The state picker keeps its large status glyph. Give it a running
  // count in the gap between navigation and transport indicators.
  if(s.example&&!s.view){
   signal(99,10,'#7befbb')
   text(running,114,10,AdvTheme.bar.ink,24)
   return null
  }
  return {description,home,monitor}
 }
 function draw(c,s){
  const prompt=pendingTask(s)
  if(prompt)s={...s,agent:s.feed.indexOf(prompt),view:1,sub:'question',detail:0,nav:true}
  AdvOS.draw(c,{...s,taskPanel:panel})
 }
 return {brands,summary,move,draw,brand,question,pendingTask}
})()
