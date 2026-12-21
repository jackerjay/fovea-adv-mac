// Local LCD only. A real screen frame is never repainted or interpolated.
// Keep the 21 px header and 22 px footer stationary, as on the device.
function previewMotion(){
  let page='',depth=0,entered=0,sign=0,lastView=0;
  const tracks=new Map();
  const ease=t=>Math.max(0,1-t/160)**3;
  function begin(s){
    const key=[s.view,s.sub,s.pet,s.detail,s.part,s.nav].join('/');
    if(key===page)return;
    const level=!s.sub?0:['action','log'].includes(s.sub)?2:1;
    sign=!page?0:level<depth||(!level&&!depth&&(s.view-lastView+4)%4===3)?-1:1;
    page=key;depth=level;lastView=s.view;entered=performance.now();tracks.clear();
  }
  function slide(name,target,step){
    const now=performance.now();
    let m=tracks.get(name);
    const at=()=>m.end+Math.round((m.start-m.end)*ease(now-m.since));
    if(!m||m.end!==target){
      const start=m&&Math.abs(m.end-target)===step&&!motion4.matches?at():target;
      m={start,end:target,since:now};tracks.set(name,m);
    }
    return at();
  }
  function present(ctx){
    const dx=sign*Math.round(12*ease(performance.now()-entered));
    if(!dx||motion4.matches)return;
    const region=ctx.getImageData(0,21,240,92);
    ctx.putImageData(region,dx,21);
    for(let i=0;i<Math.abs(dx);i++)ctx.putImageData(region,dx>0?i:239-i,21,0,0,1,92);
  }
  return {begin,slide,present};
}
function previewMenu(ctx,s,slide){
  const {view,sub,layer,key,labels,language,translate:tr}=s;
  const pick=(zh,en)=>language==='en'?en:zh;
  const rect=(x,y,w,h,c)=>{ctx.fillStyle=c;ctx.fillRect(x,y,w,h)};
  AdvLCD.begin(ctx,[view,sub,language,layer,key].join('/'),s.paused);
  const t=AdvOS.panel(ctx,rect,s),black=AdvTheme.selectedInk,bar=AdvTheme.bar;
  const text=(x,y,v,ink=t.ink,max=232-x)=>AdvLCD.line(ctx,v,x,y+8,ink,max);
  const right=(x,y,v,ink=bar.ink,max=120)=>AdvLCD.line(ctx,v,x,y+8,ink,max,'right');
  const title=view===2?pick('键盘配置','Keys'):pick('系统设置','Settings');
  let hint=pick('↑↓选 Enter开','↑↓ Enter'),info='';
  function top(name,value){
    rect(0,0,240,21,bar.bg);
    text(8,2,name,t.accent,146);right(232,2,value,bar.ink,92);
  }
  function list(rows,index){
    const cursor=slide('row',Math.min(index,3)*22,22),scroll=slide('scroll',Math.max(0,index-3)*22,22);
    const y=23+cursor;
    rect(7,y,223,20,t.accent);rect(5,y+1,227,18,t.accent);rect(4,y+3,229,14,t.accent);
    ctx.save();ctx.beginPath();ctx.rect(0,21,240,92);ctx.clip();
    rows.forEach(([name,value,mark],i)=>{
      const line=25+i*22-scroll;
      if(line<6||line>=113)return;
      const selected=Math.abs(line-25-cursor)<11,ink=selected?black:t.ink;
      if(mark==='check'){
        for(let u=0;u<5;u++)rect(10+u,line+8+u,1,1,ink);
        for(let u=0;u<9;u++)rect(14+u,line+12-u,1,1,ink);
      }
      if(mark==='board'){
        rect(10,line+3,13,10,ink);rect(11,line+4,11,8,selected?t.accent:t.bg);
        for(let j=0;j<3;j++)rect(13+j*3,line+6,2,2,ink);
        rect(14,line+10,5,1,ink);
      }
      const x=mark?29:10;
      text(x,line,name,ink,value?129:202);
      if(value)right(213,line,value,selected?black:t.muted,79);
      if(mark==='board'||mark==='next')for(let j=0;j<5;++j){
        rect(222+j,line+4+j,2,2,ink);rect(222+j,line+12-j,2,2,ink);
      }
    });
    ctx.restore();
    if(rows.length>4){
      rect(236,24,2,86,t.key);
      rect(236,24+Math.round((cursor+scroll)*68/(22*(rows.length-1))),2,18,t.accent);
    }
    info=rows[index].filter((_,i)=>i<2).join(' ');
  }
  const layerName=i=>'L'+i+'  '+[pick('基础层','Base'),pick('Fn 层','Fn'),pick('自定义','Custom'),pick('自定义','Custom')][i];
  if(view===2&&!sub){
    list(s.layers.map(({changes:n},i)=>[layerName(i),n?pick('已改 '+n+' 键',n+' edited'):
      i<2?pick('默认','Default'):pick('继承 L0','From L0'),'board']),layer);
  }else if(view===2&&sub==='keys'){
    const locked=s.reserved(layer,key),short={Esc:'Es',Tab:'Tb',Del:'Dl',Enter:'En',Ctrl:'Ct',Alt:'Al',Opt:'Op',Space:'Sp'};
    top(layerName(layer),locked?pick('保留键','Locked'):(key+1)+'/56');
    info=physicalLabel4(layer,key)+'  →  '+s.layers[layer].values[key];
    text(8,25,info);
    const x0=8+slide('keyX',key%14*16,16),y0=46+slide('keyY',Math.floor(key/14)*16,16);
    function keycap(x,y,ink){rect(x+1,y,13,14,ink);rect(x,y+1,15,12,ink)}
    for(let i=0;i<56;i++){
      const x=8+i%14*16,y=46+Math.floor(i/14)*16;
      keycap(x,y,mapped(layer,i,true)===65535?t.key:t.emphasis);
      rect(x+1,y+1,13,12,t.bg);
    }
    keycap(x0,y0,t.accent);
    labels.forEach((label,i)=>{
      const x=8+i%14*16,y=46+Math.floor(i/14)*16,name=short[label]||label;
      const edited=mapped(layer,i,true)!==65535;
      const ink=Math.abs(x0-x)<8&&Math.abs(y0-y)<8?black:edited?t.emphasis:t.ink;
      AdvLCD.label(ctx,x+(name.length===1?5:2),y+3,0,ink,name);
      if(edited)rect(x+5,y+11,5,1,ink);
    });
    hint=locked?pick('方向键选键','Arrows'):pick('方向键选 Enter改','Arrows Enter');
  }else if(view===2){
    top('L'+layer+' '+labels[key],pick('选择动作','Action'));
    const options=s.actions.map((name,i)=>[tr(name),'',i===s.savedAction?'check':'blank',i])
      .filter(row=>!(layer>1&&row[3]===layer+5));
    list(options,Math.max(0,options.findIndex(row=>row[3]===s.choice)));
    hint=pick('↑↓选 Enter存','↑↓ Enter save');
  }else if(sub==='language'){
    top(pick('语言','Language'),'');
    list(['简体中文','English'].map((name,i)=>[name,'',i===+(s.language==='en')?'check':'blank']),+(s.pendingLanguage==='en'));
    hint=pick('↑↓选 Enter存','↑↓ Enter save');
  }else if(sub==='wireless'||sub==='wifi'){
    const net=sub==='wifi';
    top(net?'Wi-Fi':tr('固件更新'),net?'2.4 GHz':'Wi-Fi');
    const rows=net?pick(['扫描附近网络','连接已保存网络','断开连接','忘记网络'],['Scan networks','Join saved network','Disconnect','Forget network']):
      pick(['更新方式','网络名称','密码','更新源','检查更新','忘记网络'],['Update mode','Network name','Password','Server','Check now','Forget network']);
    list(rows.map(v=>[v,'','next']),net?s.netRow:s.airRow);
    info=(net?'Wi-Fi':tr('固件更新'))+' · '+info;
  }else{
    const rows=AdvOS.settings.map((name,i)=>[tr(name),[s.profile,s.usb?'USB':s.ble?'BLE':tr('离线'),
      pick('简体中文','English'),'Fn + Enter'][i]]);
    if(s.wifiUpdate)rows.push([tr('固件更新'),'Wi-Fi']);
    if(s.drive)rows.push(['Wi-Fi','2.4 GHz']);
    list(rows,s.setting);
  }
  text(8,116,sub?pick('Esc 返回','Esc Back'):'< '+title+' >',t.accent,104);
  right(232,116,hint);
  ctx.canvas.setAttribute('aria-label',title+' · '+info.trim());
  AdvLCD.present(ctx);
}
