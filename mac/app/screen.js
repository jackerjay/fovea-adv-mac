// The screen preview owns navigation, examples and photo controls. Only the
// shared configuration draft can cross into the explicit Save to ADV flow.
const screenPreview=(()=>{
  const lcd=$('previewLCD'),ctx=lcd.getContext('2d',{willReadFrequently:true});
  const small=$('deviceLCD').getContext('2d'),pixels=$('nativeLCD').getContext('2d');
  const dialog=$('screenDialog'),keys=new Set();
  const stock=createUserDemo(ctx,/* USER_DEMO */{},keys,keyNames);
  const directions={ArrowLeft:52,ArrowUp:39,ArrowDown:53,ArrowRight:54,Enter:41,Escape:0};
  const codes=[65535,0x806,0x819,0x81d,0x519,110,0,0x2f1,0x3f1];
  const quick=[...AdvOS.quick,'MO(2)','MO(3)'],path=[];
  const navigation=previewMotion();
  let lastAction='',animateUntil=0,request=0;
  function drawLocal(){
    const action=[os.view,os.sub,os.setting,os.layer,os.key,os.choice,os.agent,os.detail,os.part,
      os.pet,os.netRow,os.airRow,os.pendingLanguage,os.nav].join('/');
    if(action!==lastAction){
      lastAction=action;
      animateUntil=performance.now()+175;
    }
    navigation.begin(os);
    if(os.view>=2)previewMenu(ctx,os,navigation.slide);
    else drawPanel4(ctx,os);
    navigation.present(ctx);
    if(!request&&!motion4.matches&&!document.hidden&&performance.now()<animateUntil){
      request=requestAnimationFrame(()=>{request=0;frame()});
    }
  }
  const typingLayer=()=>path.at(-1)?.layer??0;
  function releaseKeys(){path.length=0;fn=false;typing=''}
  const wrap=(i,n)=>(i+n)%n;
  const os={view:0,nav:true,sub:'',setting:0,layer:0,key:15,choice:0,agent:0,detail:0,part:0,
    poses:{},labels:physical4,reserved:reserved4,actions:quick};
  const photos=['05','11','06','02'],recent=AdvArt.groups.map(([,ids])=>ids[0]);
  let mirror=0,angle=0,skin=0,example=0,since=0,displayLanguage='',held=false,fn=false;
  let last='',deviceLanguage='',lastKey=0,typing='',active=false,scale=2,exampleIndex=-1;
  const isOS=()=>!mirror&&!skin;
  const translate=s=>deviceLanguage==='en'?s.replace(s.trim(),()=>copy[s.trim()]||s.trim()):s;
  const set=(id,str)=>{if($(id).textContent!==str)txt(id,str)};
  function segmented(id,labels,current,select,attr){
    const bar=$(id);
    const list=labels.map((label,i)=>{
      const b=btn4(label,()=>select(i),'op',current===i);
      if(attr)b.dataset[attr]=i;
      return b;
    });
    bar.replaceChildren(...list);
  }
  function selectMirror(i){
    if(i!==3)stopLive();
    mirror=i;held=false;releaseKeys();keys.clear();example=0;
    if(i===1)stock.press(-1);
    update();
  }
  function go(i){
    Object.assign(os,{nav:true,view:i,sub:'',detail:0,part:0});
    held=false;releaseKeys();skin=0;
    if(i>1)example=0;
    update();
  }
  function toggle(){
    if(!isOS())return;
    os.nav=!os.nav;os.sub='';releaseKeys();
    os.view=0;
    update();
  }
  function choosePet(i){
    Object.assign(os,{view:0,nav:true,sub:'',detail:0});
    change4(()=>draft4[2]=i);
    update();
  }
  function input(key){
    const dx=+(key==='ArrowRight')-+(key==='ArrowLeft'),dy=+(key==='ArrowDown')-+(key==='ArrowUp');
    const enter=key==='Enter';
    if(mirror===1){stock.press(key==='Escape'?-1:directions[key]);update();return}
    if(!isOS()||!os.nav)return;
    if((os.sub==='voice'||os.sub==='connection')&&key!=='Escape')return;
    if(os.view===1&&(os.feed[0]?.id||os.example)&&(os.sub||(!dx&&key!=='Escape'))){
      AgentTasks.move(os,dx,dy,key);
    }else if(key==='Escape'){
      if(os.sub){os.sub=os.sub==='action'?'keys':'';os.detail=os.part=0;}
      else if(os.view)return go(0);
      else return toggle();
    }else if(dx&&!os.sub)return go(wrap(os.view+dx,4));
    else if(os.view===0){
      if(dy)return choosePet(wrap(draft4[2]+dy,AdvOS.pets.length));
      if(enter)return go(1);
    }else if(os.view===1){
      const items=os.feed[0]?.items;
      if(!items?.length)return;
      if(enter){os.sub=os.sub?'':'log';os.part=0}
      if(dy){os.detail=wrap(os.detail+dy,items.length);os.part=0}
      if(dx&&os.sub)os.part=wrap(os.part+dx,AdvOS.messagePages(items[os.detail]).length);
    }else if(os.view===2){
      if(!os.sub){
        os.layer=wrap(os.layer+dy,4);
        if(enter)os.sub='keys';
      }else if(os.sub==='keys'){
        os.key=dx?os.key-os.key%14+wrap(os.key%14+dx,14):wrap(os.key+dy*14,56);
        if(enter&&!reserved4(os.layer,os.key)){
          os.sub='action';
          const current=codes.indexOf(mapped(os.layer,os.key,true));
          os.choice=current<0?codes.length:current;
        }
      }else{
        if(dy)do{os.choice=wrap(os.choice+dy,os.actions.length)}while(codes[os.choice]===((os.layer<<8)|241));
        if(enter){
          os.sub='keys';layer4=os.layer;key4=os.key;
          if(os.choice<codes.length)assign(codes[os.choice]);
        }
      }
    }else if(os.sub==='wifi'){
      os.netRow=wrap(os.netRow+dy,4);
    }else if(os.sub==='wireless'){
      os.airRow=wrap(os.airRow+dy,6);
    }else if(os.sub==='language'){
      if(dy)os.pendingLanguage=os.pendingLanguage==='en'?'zh-CN':'en';
      if(enter){displayLanguage=os.pendingLanguage;os.sub=''}
    }else{
      os.setting=wrap(os.setting+dy,os.drive?6:os.wifiUpdate?5:4);
      if(enter){
        if(os.setting===3)return toggle();
        if(os.setting===5){os.sub='wifi';os.netRow=0}
        else if(os.setting===4){os.sub='wireless';os.airRow=0}
        else if(os.setting===2){os.sub='language';os.pendingLanguage=deviceLanguage}
        else os.sub=os.setting?'connection':'voice';
      }
    }
    update();
  }
  function keyAt(i){
    if(mirror===1){stock.press(i===0?-1:i);update();return}
    if(isOS()&&os.nav&&i===28&&os.sub!=='keys'){fn=!fn;update();return}
    if(i===41&&(fn||path.length===1&&path[0].key===28))return toggle();
    const index=isOS()&&os.nav?({16:39,30:52,31:53,32:54}[i]??i):i;
    if(isOS()&&os.nav){
      const key=Object.keys(directions).find(k=>directions[k]===index);
      fn=false;
      if(key)return input(key);
      if(os.sub==='keys')os.key=i;
    }else{
      const result=testBinding4(path,typingLayer(),i);
      lastKey=i;typing=result.label+'  →  '+(result.jump?'L'+result.layer:bindingName(result.value,true));
    }
    fn=false;update();
  }
  function pressed(i,on){
    if(on)keys.add(i);else keys.delete(i);
    $('previewKeys').children[i].classList.toggle('down',on);
  }
  keyNames.forEach((name,i)=>{
    const b=btn4('',()=>{$('viewer').focus({preventScroll:true});keyAt(i)},'hardwareKey');
    b.setAttribute('aria-label',name);b.title=name;
    b.onpointerdown=e=>{b.setPointerCapture(e.pointerId);pressed(i,true)};
    b.onlostpointercapture=()=>pressed(i,false);
    $('previewKeys').append(b);
  });
  function talk(on){
    if(mirror||held===on)return;
    held=on;$('previewG0').classList.toggle('down',on);frame();
  }
  $('previewG0').onpointerdown=e=>{e.currentTarget.setPointerCapture(e.pointerId);talk(true)};
  $('previewG0').onlostpointercapture=()=>talk(false);
  window.addEventListener('blur',()=>talk(false));
  window.addEventListener('keyup',e=>{if(e.code==='F8'||e.target===$('previewG0'))talk(false)});
  window.addEventListener('keydown',e=>{
    if(page!=='screen'||mirror===3||document.querySelector('dialog[open]')||e.isComposing||e.metaKey||e.ctrlKey||e.altKey||e.shiftKey||
       e.target.closest('input,textarea,select,[contenteditable],.dot-picker,summary'))return;
    if(e.code==='F8'||(e.target===$('previewG0')&&['Enter',' '].includes(e.key))){
      e.preventDefault();if(!e.repeat)talk(true);return;
    }
    const k=e.key;
    if(!Object.hasOwn(directions,k)||mirror===2||(!mirror&&skin))return;
    if(k==='Enter'&&e.target.matches('button:focus-visible')&&!e.target.closest('#osKeys,#desktops,#previewKeys'))return;
    if(!mirror&&!os.nav)return;
    e.preventDefault();
    if(e.repeat&&!k.startsWith('Arrow'))return;
    if(k.startsWith('Arrow'))$('viewer').focus({preventScroll:true});
    input(k);
  });
  function setExample(i){
    example=i;exampleIndex=-1;since=performance.now();
    os.detail=os.part=0;
    go(os.view===1?1:0);
  }
  function feed(){
    if(example){
      const index=example===6?Math.floor((performance.now()-since)/3000)%5:example-1;
      if(index!==exampleIndex){
        exampleIndex=index;
        const [state,,label,text]=AdvOS.scenarios[index];
        const name=AdvArt.group(os.pet)?AdvArt.design(6+os.pet%3).name:'Codex';
        os.agent=0;os.feed=[{id:'example',source:name==='Claude Code'?'claude':name==='DeepSeek'?'deepseek':'codex',name,tag:translate('示例'),items:[{state,label:translate(label),text:translate(text),at:Date.now()}]}];
      }
    }else{
      const prev=os.feed?.[os.agent],current=prev?.items[os.detail];
      os.feed=keyedFeed(translate);
      const keep=os.view===1&&os.sub?os.feed.findIndex(task=>task.id===prev?.id):-1;
      os.agent=Math.max(0,keep);
      if(os.view===1&&os.sub&&keep<0){os.detail=os.part=0;os.sub=''}
      if(os.view===1&&os.sub==='log'&&os.detail&&current){
        const index=os.feed[os.agent].items.findIndex(e=>e.at===current.at&&e.state===current.state);
        os.detail=Math.max(0,index);
      }
    }
    os.example=!!example;os.live=!example;
  }
  function themes(){
    const group=AdvArt.group(os.pet),entry=AdvArt.design(os.pet);
    recent[group]=os.pet;
    segmented('petKinds',AdvArt.groups.map(([name])=>t(name)),group,i=>{
      choosePet(i&&group?AdvArt.groups[i][1][os.pet%3]:recent[i]);
    },'category');
    $('artInfo').title=t('素材署名');
    $('artInfo').setAttribute('aria-label',t('素材署名'));
    $('poseField').replaceChildren();
    if(group===2){
      const choices=[[-1,t('跟随状态')],...entry.art.map(([,name],i)=>[i,t(name)])];
      const pick=mapDrop4(choices,os.poses[os.pet]??-1,i=>{
        if(i===-1)delete os.poses[os.pet];else os.poses[os.pet]=i;
        update();
      },t('角色造型'),false,'petPose');
      pick.title=p4('造型仅用于预览','Appearance is preview only');
      $('poseField').append(pick);
    }
    const list=$('themes');list.dataset.group=group;
    list.replaceChildren(...AdvArt.groups.flatMap(([,ids])=>ids).map(i=>{
      const tile=node4('canvas');tile.width=tile.height=i<6?64:128;
      const c=tile.getContext('2d');
      if(i<6)AdvOS.sprite(c,i,0,0,4);
      else if(art4)AdvArt.draw(c,i,64,64,os.poses,os.feed[0]?.items[0]?.state||'idle',true);
      const b=btn4('',()=>choosePet(i),'pet4',i===os.pet);
      b.dataset.pet=i;b.hidden=AdvArt.group(i)!==group;
      if(i===os.pet)b.append(icon('ok'));
      b.append(tile,node4('span','',petTitles4()[i]));return b;
    }));
  }
  function showStock(){
    const {selection,opened,kbdActive}=stock.status;
    const photo=mirror===2;
    $('tryFactory').hidden=!photo;$('stockApps').hidden=photo;
    if(photo){
      const descriptions=[
        ['SCAN · RECORD · CHAT','中间选中录音，两侧是扫描和聊天。左边一列显示修饰键状态，顶栏显示无线连接、时间和电量。'],
        ['G0、卡槽与复位键','从左向右依次能看到 BtnG0、电源开关、microSD 卡槽和 BtnRst。G0 和复位键可以分别操作。'],
        ['背面引脚标示','背板印有键盘矩阵和接口位置。原机使用 1.14 英寸屏幕和 56 键键盘。'],
        ['StampS3A 与实体键盘','实机屏幕位于机身上方偏左。每个键的标记在白色面板上，黑色按键位于标记下方。']
      ];
      segmented('angles',['正面','顶边','背面','斜视'].map(t),angle,i=>{angle=i;update()},'angle');
      set('stockTitle',t(descriptions[angle][0]));set('stockText',t(descriptions[angle][1]));
      return;
    }
    const [name,,description]=stock.programs[selection];
    lcd.setAttribute('aria-label','User Demo · '+name);
    set('stockTitle',name+'  ·  '+(selection+1)+' / 13');set('stockText',t(description));
    $('stockApps').replaceChildren(...stock.programs.map(([label],i)=>{
      const b=btn4(label,()=>{stock.open(i);update()},'op',selection===i);
      b.dataset.app=i;return b;
    }));
    const enabled=!opened||(selection===7&&!kbdActive);
    $('factoryKeys').replaceChildren(...['← 上一项','下一项 →',opened?selection===1?'Enter 回放':'Enter 确认':'Enter 打开','G0 返回'].map((label,i)=>{
      const b=btn4(t(label),()=>input(['ArrowLeft','ArrowRight','Enter','Escape'][i]),i===2?'btn primary':'btn');
      b.disabled=i===3?!opened:i===2?!(enabled||selection===1||selection===2):!enabled;return b;
    }));
  }
  function help(){
    if(!os.nav)return p4('点机身按键查看输出','Click a device key to test it');
    if(os.sub==='wireless'||os.sub==='wifi')return p4('仅供预览。请在机身或「连接与匹配」中配置网络。','Preview only. Configure Wi-Fi on ADV or in Connections.');
    if(os.sub==='language')return p4('↑↓ 选择，Enter 仅切换预览语言','↑↓ Select, Enter to preview');
    if(os.sub==='voice'||os.sub==='connection')return p4('Esc 返回系统设置','Esc to return to Settings');
    if(os.sub==='action')return p4('↑↓ 选动作，Enter 加入草稿','↑↓ Choose, Enter to edit draft');
    if(os.sub==='keys')return t(reserved4(os.layer,os.key)?'系统保留键，请换一个':'方向键选键，Enter 修改');
    if(os.sub==='log')return os.live&&os.detail===0&&os.feed[os.agent]?.items[0]?.state==='wait'?
      p4('请在 Codex 中处理询问','Respond in Codex'):t('↑↓ 选消息，← → 读全文');
    if(os.view===1&&os.feed[0]?.id)return os.sub==='tasks'?p4('↑↓ 选择任务，Enter 查看历史','↑↓ Select task, Enter for history'):
      p4('↑↓ 选择 Agent，Enter 查看任务','↑↓ Select agent, Enter for tasks');
    return [t('← → 翻页，↑ ↓ 换伙伴'),os.feed.length?p4('↑↓ 选消息，Enter 查看','↑↓ Choose, Enter to read'):t('← → 翻页'),
      t('↑↓ 选层，Enter 选键'),t('↑↓ 选择，Enter 打开')][os.view];
  }
  function currentTitle(){
    if(mirror===3)return liveTitle();
    if(mirror)return t(mirror===1?'User Demo 屏幕模拟':'正面原图中的屏幕');
    if(skin)return t(skin===1?'仪表盘':'键位矩阵');
    return t(AdvOS.names[os.view]);
  }
  function controls(){
    const photo=mirror===2,official=mirror===1||photo,live=mirror===3;
    segmented('mirror',[p4('本地预览','Local preview'),t('原厂菜单'),t('原厂实物')],mirror,selectMirror,'mirror');
    if(capable()){
      const b=btn4(p4('实机画面','Live screen'),()=>selectMirror(3),'op',live);
      b.dataset.mirror=3;$('mirror').prepend(b);
    }
    $('screen').dataset.mirror=['new','factory','original','live'][mirror];
    const src=(photo?photos[angle]:'05')+'.webp';
    if($('previewPhoto').getAttribute('src')!==src)$('previewPhoto').src=src;
    $('previewDevice').classList.toggle('otherAngle',photo&&angle!==0);
    $('previewKeys').hidden=$('deviceLCD').hidden=$('previewLCD').hidden=$('expandLCD').hidden=photo;
    $('zoomPhoto').hidden=!photo;
    $('previewKeys').hidden=photo||live;
    $('stageControls').hidden=official||live;
    $('previewStatus').hidden=official;
    $('angles').hidden=!photo;$('factoryKeys').hidden=mirror!==1;
    $('osPets').hidden=$('osPanel').hidden=$('scenes').hidden=!isOS();
    $('sourceCaption').hidden=isOS();
    $('stockInfo').hidden=!official;
    set('zoomTitle',currentTitle());
    if(live){
      $('overflowDetails').hidden=true;
      liveStatus();return;
    }
    set('sourceCaption',photo?p4('M5Stack 官方照片','M5Stack product photos'):
      mirror?p4('原厂 User Demo · 模拟数据','Factory User Demo · Simulated data'):p4('仅供预览','Preview only'));
    if(official){showStock();return}
    segmented('skins',['伙伴系统','仪表盘','键位矩阵'].map(t),skin,i=>{skin=i;held=false;releaseKeys();example=0;update()},'skin');
    if(!isOS())return;
    segmented('scenes',[t('跟随'),...AdvOS.scenarios.map(row=>t(row[1])),t('轮播')],example,setExample,'scene');
    segmented('desktops',AdvOS.names.map(t),os.view,go,'screen');
    const names=['左','上','下','右','确认','返回'];
    $('osKeys').replaceChildren(...Object.keys(directions).map((key,i)=>{
      const b=btn4(['←','↑','↓','→','Enter','Esc'][i],()=>input(key),key==='Enter'?'btn primary':'btn');
      b.setAttribute('aria-label',t(names[i]));b.dataset.dir=key;b.disabled=!os.nav;return b;
    }));
    set('keyboardMode',t(os.nav?'切回打字':'进入导航'));
    themes();
  }
  function update(){
    if(page!=='screen')return;
    deviceLanguage=displayLanguage||language;
    os.language=deviceLanguage;os.translate=translate;
    os.pet=draft4[2];exampleIndex=-1;feed();
    os.layers=Array.from({length:4},(_,l)=>({
      name:[translate('基础层'),'Fn','L2','L3'][l],
      changes:keyNames.filter((_,i)=>mapped(l,i,true)!==65535).length,
      values:keyNames.map((_,i)=>bindingName(mapped(l,i),true))
    }));
    // A custom shortcut is an extra, initially selected entry on the device.
    os.actions=quick;
    const saved=codes.indexOf(mapped(os.layer,os.key,true));
    os.savedAction=saved<0?codes.length:saved;
    if(os.sub==='action'&&!codes.includes(mapped(os.layer,os.key,true))){
      os.actions=[...quick,os.layers[os.layer].values[os.key]];
    }
    if(os.choice>=os.actions.length)os.choice=os.actions.length-1;
    controls();manageLive();status();frame();
  }
  function status(){
    if(mirror)return;
    const online=state.phase==='online',d=live4;
    os.activeLayer=path.length?typingLayer():d?.layer;
    os.wifiUpdate=d?.wifiUpdate===true;
    os.drive=!!(os.wifiUpdate&&d?.drive);
    if(!os.drive&&os.setting===5){os.setting=0;os.sub=''}
    if(!os.wifiUpdate&&os.setting===4){os.setting=0;os.sub=''}
    os.keyboard=online&&state.keyboard;os.mic=online&&state.voiceReady;
    os.usb=d?.keyboard==='USB';os.ble=online&&!os.usb;
    os.battery=online&&!state.stale?state.battery??-1:-1;
    os.empty=translate(online?'暂无 Agent 消息':'等待 Mac 连接');
    os.profile=draft4[1]?'Typeless':translate('长按');
    const selected=os.view===2&&['keys','action'].includes(os.sub)&&isOS();
    Array.from($('previewKeys').children).forEach((b,i)=>{
      b.classList.toggle('focused',selected&&i===os.key||fn&&i===28||path.some(x=>x.key===i));
      b.title=keyNames[i]+'  →  '+bindingName(mapped(selected?os.layer:fn?1:typingLayer(),i));
    });
    set('osHelp',help());
    const status=$('previewStatus');
    const source=example?p4('状态演示','State demo'):online&&!capable()?
      p4('本地预览 · 实机回传需要固件 0.4.1','Local preview · Live screen requires 0.4.1'):
      p4('本地预览','Local preview');
    const detail=(!os.nav||skin===2)&&typing?typing:
      (d?.keyboard?routeLabel(d.keyboard)||'—':'—')+'  ·  '+(d?.layer!=null?'L'+d.layer:'—');
    const labels=[p4('键盘','Keyboard'),p4('语音','Voice')];
    const key=btn4('',()=>$('side').querySelector('[data-page="keys"]').click(),'previewLink');
    key.append(node4('span','',labels[0]),node4('strong','',detail),icon('right'));
    const voice=btn4('',()=>$('side').querySelector('[data-page="voice"]').click(),'previewLink');
    voice.append(node4('span','',labels[1]),node4('strong','',readShortcut({config:toB64(draft4)})),icon('right'));
    const hint=node4('div','caption',source+' · '+(isOS()?p4('按住 G0 或 F8 预览说话','Hold G0 or F8 to preview speech'):p4('仅供预览','Preview only')));
    status.replaceChildren(key,voice,hint);
  }
  function extra(tick){
    const voice=held||os.sub==='voice'&&!skin;
    const name=held?p4('说话预览','Voice preview'):voice?t('语音激活键'):skin?t(skin===1?'仪表盘':'键位矩阵'):t('连接详情');
    lcd.setAttribute('aria-label',name);
    const bar=AdvTheme.bar;
    const box=(x,y,w,h,col)=>{ctx.fillStyle=col;ctx.fillRect(x,y,w,h)};
    AdvLCD.begin(ctx,name+'/'+os.pet,$('overflowDetails').open);
    const theme=AdvOS.panel(ctx,box,os);
    const line=(s,x,y,c=theme.ink)=>AdvLCD.field(ctx,x,y,1,c,s);
    const footer=held?p4('松开结束 · 仅预览','Release · Preview only'):
      skin?name:(deviceLanguage==='en'?'Esc  Back':'Esc  返回');
    line(footer,9,116,bar.ink);
    if(held){
      for(let i=0;i<36;i++){
        const h=5+Math.round(22*Math.abs(Math.sin(i*.36+tick*.32)*Math.cos(i*.51-tick*.15)));
        box(13+i*6,72-h,4,h*2,theme.states.fail);
      }
      AdvLCD.label(ctx,10,30,0,theme.states.fail,'ON AIR');
    }else if(voice){
      line(os.profile,9,32);
      line(['G0','Fn + Space','G0 / Fn + Space'][draft4[draft4[1]?14:10]],9,60,theme.emphasis);
      line(readShortcut({config:toB64(draft4)},true),9,92);
    }else if(skin===2){
      for(let i=0;i<56;i++)box(10+i%14*16,31+Math.floor(i/14)*16,14,13,
        keys.has(i)||i===lastKey?theme.accent:mapped(fn?1:typingLayer(),i,true)===65535?theme.key:theme.ink);
      line(typing||'L'+(live4?.layer??0),9,95);
    }else{
      line(state.phase==='online'?state.name||'ADV':translate('离线'),9,33);
      line((live4?.routes||[]).slice(0,2).join(' / ')||'—',9,60,theme.emphasis);
      line(skin?(os.mic?translate('语音就绪'):translate('语音不可用')):state.tag||'—',9,88);
    }
    AdvLCD.present(ctx);
  }
  function frame(){
    if(!active||page!=='screen'||mirror===2)return;
    if(mirror===3){if(dialog.open)pixels.drawImage(lcd,0,0);return}
    const tick=motion4.matches?0:Math.floor(performance.now()/100);
    if(mirror===1)stock.draw(tick);
    else if(held||skin||os.sub==='voice'||os.sub==='connection')extra(tick);
    else{
      if(!art4)return;
      if(example===6)feed();
      os.tick=tick;os.paused=$('overflowDetails').open;
      drawLocal();
    }
    small.drawImage(lcd,0,0);
    const details=$('overflowDetails');
    const whole=mirror?'':AdvLCD.overflow(ctx).join('\n');
    if(details.lastElementChild.textContent!==whole)details.lastElementChild.textContent=whole;
    details.hidden=!whole;
    if(dialog.open&&!$('pixelWell').hidden){
      pixels.drawImage(lcd,0,0);
      $('nativeLCD').setAttribute('aria-label',lcd.getAttribute('aria-label'));
    }
  }
  function resizePixels(){
    $('nativeLCD').style.width='calc(var(--lcd-w) * '+scale+')';
    segmented('pixelTools',['1×','2×','4×'],[1,2,4].indexOf(scale),i=>{scale=1<<i;resizePixels()},'scale');
  }
  function inspect(credits){
    set('dialogTitle',credits?t('素材署名'):currentTitle()+' · 240 × 135');
    $('pixelWell').hidden=$('pixelTools').hidden=credits;
    $('artCredits').hidden=!credits;
    if(credits){
      const names=['Fovea ADV  ·  Fovea','Codex  ·  OpenAI','Claude Code / DeepSeek  ·  Lobe Icons',
        t('Codex 娘')+'  ·  @甶丶',t('Claude 娘')+'  ·  metsh',t('鲸鱼娘')+'  ·  上善无形 / ZipZipPipe',
        'AI Moe Atlas  ·  SelinLee','Cardputer ADV / User Demo  ·  M5Stack'];
      $('artCredits').replaceChildren(...names.map(n=>node4('p','',n)));
    }else resizePixels();
    dialog.showModal();frame();
  }
  $('expandLCD').onclick=()=>inspect(false);
  $('artInfo').onclick=()=>inspect(true);
  $('closePixels').onclick=()=>dialog.close();
  $('tryFactory').onclick=()=>selectMirror(1);
  $('keyboardMode').onclick=toggle;
  $('overflowDetails').ontoggle=frame;
  // A tab-local ticket rejects late deliveries from another window lifecycle.
  // Swift also checks actual window visibility before relaying a heartbeat.
  let ticket=0,lastSession=null,lease=null,frameAt=0,receivedPage=null,route='';
  const capable=()=>state.phase==='online'&&state.verified&&Number.isInteger(state.generation)&&!!live4?.screen;
  const speaking=()=>!!live4?.recording||['speaking','draining','pausing'].includes(state.voice?.stage);
  const wantsLive=()=>active&&page==='screen'&&mirror===3&&!document.hidden&&capable()&&!speaking()&&!live4?.privateScreen;
  function clearLive(){
    for(const c of [ctx,small,pixels]){
      c.fillStyle='#101821';c.fillRect(0,0,240,135);
    }
    receivedPage=null;route='';frameAt=0;
  }
  function liveTitle(){
    return ({0:p4('打字模式','Typing'),3:p4('语音设置','Voice setup'),4:p4('连接详情','Connection details'),
      7:p4('提示','Notice'),8:t('系统设置'),9:t('语言'),10:t('伙伴桌面'),11:t('Agent 监控'),
      12:t('键盘配置'),13:t('键盘配置'),14:t('键盘配置'),15:p4('Agent 消息','Agent message')})[receivedPage]||p4('实机画面','Live screen');
  }
  function liveStatus(){
    const label=liveTitle();
    const source=live4?.privateScreen?p4('机身更新 · 回传暂停','Device update · Stream paused'):
      speaking()?p4('收音中 · 回传暂停','Recording · Stream paused'):
      route?p4('实机 · ','Live · ')+route:p4('等待实机画面','Waiting for device');
    set('zoomTitle',label);set('sourceCaption',source);
    if(dialog.open&&!$('pixelWell').hidden)set('dialogTitle',label+' · 240 × 135');
    lcd.setAttribute('aria-label',label+' · '+source);
    $('nativeLCD').setAttribute('aria-label',lcd.getAttribute('aria-label'));
    const hint=live4?.privateScreen?p4('网络设置和机身更新画面仅在 ADV 上显示。退出后自动恢复。','Network settings and device updates stay on the ADV. Streaming resumes when you exit.'):
      speaking()?p4('听写结束后自动恢复。','Streaming resumes after dictation.'):
      !route?p4('仅显示设备回传的完整画面。匹配时暂停回传。','Waiting for a complete frame. Streaming pauses while pairing.'):
      p4('在 ADV 上按 Fn + Enter 切换打字和导航。左右翻页，在伙伴桌面上下换伙伴。','Press Fn + Enter on ADV to switch between typing and navigation. Use left or right to change pages and up or down on the desktop to switch companions.');
    const box=$('previewStatus');
    if(box.textContent!==hint)box.replaceChildren(node4('div','caption',hint));
  }
  function stopLive(){
    if(lease!==null){
      clearInterval(lease);lease=null;
      send('screen:off');clearLive();
    }
  }
  function manageLive(){
    if(!wantsLive()){
      stopLive();
      if(mirror===3){clearLive();liveStatus()}
      return;
    }
    if(lease===null){
      clearLive();
      ticket=ticket%0xffffffff+1;
      const renew=()=>{
        if(!wantsLive()){stopLive();return}
        if(frameAt&&performance.now()-frameAt>3200){clearLive();liveStatus()}
        send('screen:'+state.generation+':'+ticket);
      };
      lease=setInterval(renew,900);renew();
    }
    liveStatus();
  }
  function display(model){
    const data=model?.screen;
    if(lease===null||!wantsLive()||model.generation!==state.generation||model.ticket!==ticket||
       !['USB','BLE'].includes(data?.route)||typeof data.pixels!=='string'||data.pixels.length!==43200||
       !/^[A-Za-z0-9+/]+$/.test(data.pixels)||![0,3,4,7,8,9,10,11,12,13,14,15].includes(data.page))return;
    AdvLCD.putPixels(ctx,decode4(data.pixels));
    small.drawImage(lcd,0,0);
    frameAt=performance.now();receivedPage=data.page;route=data.route;
    liveStatus();frame();
  }
  document.addEventListener('visibilitychange',manageLive);
  window.addEventListener('pagehide',stopLive);
  window.addEventListener('pageshow',manageLive);
  function sync(){
    if(page!=='screen'){
      stopLive();
      if(active){held=false;releaseKeys();example=0;os.detail=os.part=0;last='';keys.clear();$('previewG0').classList.remove('down')}
      active=false;return;
    }
    const session=capable()?state.generation:null;
    if(!active||session!==lastSession){
      stopLive();
      if(session!==null&&(!active||mirror===0||mirror===3))mirror=3;
      if(session===null&&mirror===3)mirror=0;
      releaseKeys();lastSession=session;
      last='';
    }
    if(!active){os.layer=layer4;os.key=key4;active=true}
    const id=[language,art4,toB64(draft4)].join('/');
    if(last!==id){
      // A reloaded map can invalidate both held keys and the selected action.
      if(last){
        releaseKeys();
        if(os.sub==='action')os.sub='keys';
      }
      last=id;update();
    }
    else {manageLive();if(!example&&!mirror)feed();status();frame()}
  }
  return {sync,frame,display};
})();
