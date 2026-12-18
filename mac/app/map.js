// Same 4 × 14 physical grid and overlay geometry as the approved Mac demo.
// Names on the case and HID output differ, particularly on the bottom row.
const physical4=keyNames.map((key,i)=>({29:'Aa',41:'Enter',42:'Ctrl',43:'Opt',44:'Alt',55:'Space'})[i]||key);
const mapState={diagram:false,testing:false,result:'',path:[],names:[],count:2};
// A click holds a switch until the same key is clicked again. After one
// character the local simulator releases all switches. It never emits HID.
function testBinding4(path,layer,i){
  const held=path.findIndex(x=>x.key===i);
  if(held!==-1){
    path.splice(held,1);
    return {layer:path.at(-1)?.layer??0,label:physical4[i],jump:true};
  }
  const value=mapped(layer,i),jump=(value&255)===241;
  const label=path.length?[...path.map(x=>physical4[x.key]),physical4[i]].join(' + '):physicalLabel4(layer,i);
  if(jump)path.push({key:i,layer:value>>8});
  else path.length=0;
  return {layer:path.at(-1)?.layer??0,label,jump,value};
}
function layerTitle4(l){
  return [p4('基础层','Base'),p4('Fn 层','Fn')][l]||mapState.names[l]||p4('自定义','Custom ')+(l-1);
}
function physicalLabel4(l,i){
  return (l&&i!==28?(l===1?'Fn':'L'+l)+' + ':'')+physical4[i];
}
function pretty4(v){
  return ({256:'⌃  Control',512:'⇧  Shift',1024:'⌥  Option',2048:'⌘  Command',40:'↩  Return',
    41:'⎋  Escape',43:'⇥  Tab',44:p4('空格','Space'),42:p4('⌫  退格','⌫  Backspace'),
    76:p4('⌦  向前删除','⌦  Delete'),79:p4('→  向右','→  Right'),80:p4('←  向左','←  Left'),
    81:p4('↓  向下','↓  Down'),82:p4('↑  向上','↑  Up'),53:'\u0060'})[v]||bindingName(v);
}
function legend4(v){
  if(!v)return '–';
  if((v&255)===242)return ['',p4('导航','Nav'),'Mic','ID',p4('配对','Pair'),'UI','USB','Mic'][v>>8];
  if((v&255)===241)return 'L'+(v>>8);
  return ({40:'↵',44:'␣',53:'\u0060',76:'⌦'})[v]||bindingName(v);
}
function mapIcon4(svg,title,click){
  const b=btn4('',click,'iconBtn');
  b.append(svg);b.title=title;b.setAttribute('aria-label',title);return b;
}
// mac-picker.js gives the same custom list, keyboard search, focus restoration
// and overflow behaviour as the original design. Selects are inert data models.
function mapDrop4(list,selected,fn,title,value=false,field=''){
  const input=node4('select','drop'+(value?' value':''));
  input.id=field||(value?'outKey':'mapType');
  input.setAttribute('aria-label',title);
  for(const [n,label] of list)input.add(new Option(label,n,false,n===selected));
  input.onchange=()=>fn(Number(input.value));
  return input;
}
function mapDialog4(title,body,confirm,extra){
  const dialog=$('mapDialog'),actions=node4('div','cluster');
  const save=btn4(p4('完成','Done'),()=>{if(confirm()!==false)dialog.close()},'btn primary');
  if(extra)actions.append(extra,node4('div','grow'));
  actions.append(btn4(p4('取消','Cancel'),()=>dialog.close(),'plain'),save);
  const heading=node4('h2','',title);heading.id='mapTitle';
  dialog.replaceChildren(heading,body,actions);
  dialog.showModal();
  return save;
}
function removeLayer4(index){
  // Firmware has four fixed slots. Keep the compact order and repair references.
  change4(()=>{
    const start=16+112*index;
    draft4.copyWithin(start,start+112);draft4.fill(255,16+112*3);
    const table=new DataView(draft4.buffer);
    for(let offset=16;offset<draft4.length;offset+=2){
      if(draft4[offset]!==241)continue;
      const target=draft4[offset+1];
      if(target===index)table.setUint16(offset,65535,true);
      else if(target>index)draft4[offset+1]--;
    }
    mapState.names.splice(index,1);mapState.count--;layer4=0;
  });
}
function editLayer4(add){
  const index=add?mapState.count:layer4;
  const body=node4('div'),input=node4('input','entry');
  input.maxLength=6;input.id='layerName';input.value=layerTitle4(index);
  const label=node4('label','',p4('层名称','Layer name'));label.htmlFor=input.id;
  body.append(node4('p','sub',p4('选择一个按键，设为「切换层」。按住进入目标层，松开返回上一层。未改的键沿用基础层。','Assign a layer switch. Hold it to enter the target layer and release to return. Unassigned keys inherit Base.')),
    label,input,node4('span','caption',p4('名称仅用于当前窗口。键位随「应用更改」写入设备。','Names last for this window. Apply changes to save bindings to ADV.')));
  const remove=add?null:btn4(p4('删除此层','Delete layer'),()=>{
    $('mapDialog').close();removeLayer4(index);
  },'plain');
  const submit=mapDialog4(add?p4('添加键盘层','Add layer'):p4('编辑键盘层','Edit layer'),body,()=>{
    if(!input.value.trim()){input.focus();return false}
    change4(()=>{
      mapState.count=Math.max(mapState.count,index+1);
      mapState.names[index]=input.value.trim();layer4=index;
    });
  },remove);
  input.onkeydown=e=>{if(e.key==='Enter'&&!e.isComposing)submit.click()};
  input.select();
}
function editChord4(value){
  const body=node4('div'),key=physicalLabel4(layer4,key4);
  const save=mapDialog4(p4('为 '+key+' 设置快捷键','Shortcut for '+key),body,()=>assign(value));
  function draw(v){
    value=v;
    const mods=node4('div','segments'),preview=node4('div','hotPreview');
    const labels=['Ctrl','Shift','Opt','Cmd','R-Ctrl','R-Shift','R-Opt','R-Cmd'];
    labels.forEach((text,i)=>{
      const mask=1<<(i+8),on=!!(value&mask);
      if(i<4||on)mods.append(btn4(text,()=>draw(value^mask),'',on));
      if(on)preview.append(node4('kbd','',text));
    });
    const code=value&255;
    preview.append(node4('kbd','',bindingName(code)));
    const title=node4('label','',p4('主键','Main key'));title.htmlFor='hotKey';
    body.replaceChildren(node4('p','sub',p4('用鼠标选择组合，无需按下 Mac 键盘。','Choose the shortcut with your mouse.')),
      node4('label','',p4('修饰键','Modifiers')),mods,title,
      mapDrop4(usages4.map(n=>[n,pretty4(n)]),code,n=>draw((value&0xff00)|n),title.textContent,false,'hotKey'),preview);
    save.disabled=!(value>>8);
    if(save.disabled)body.append(node4('p','muted',p4('至少选择一个修饰键。','Select at least one modifier.')));
  }
  draw(value);
}
function selectKey4(i){
  key4=i;
  if(mapState.testing){
    const result=testBinding4(mapState.path,layer4,i);
    layer4=result.layer;
    mapState.result=result.label+' → '+(result.jump?'L'+layer4+' '+layerTitle4(layer4):pretty4(result.value));
  }else if(i===28)layer4=layer4===1?0:1;
  repaint4();
}
function testReset4(){
  mapState.path.length=0;mapState.result='';layer4=0;
}
function testKeys4(){
  mapState.testing=!mapState.testing;testReset4();repaint4();
}
function drawInspector4(){
  const root=$('keyEdit'),info=node4('div','grow');
  if(mapState.testing){
    const result=node4('h3','',mapState.result||p4('点按机身按键','Click a device key'));
    result.setAttribute('role','status');
    info.append(result,node4('p','caption',p4('仅显示映射结果，不向 Mac 发送按键。','Shows the mapping without sending any keys to your Mac.')));
    root.replaceChildren(info,btn4(p4('结束测试','End test'),testKeys4,'btn primary'));
    return;
  }
  const raw=mapped(layer4,key4,true),v=mapped(layer4,key4),edit=node4('div','mapping');
  const row=Math.floor(key4/14)+1,col=key4%14+1;
  info.append(node4('h3','',physicalLabel4(layer4,key4)+p4(' 键',' key')),
    node4('span','caption',layerTitle4(layer4)+' · '+p4('第 '+row+' 行 '+col+' 列','Row '+row+', column '+col)));
  const reset=mapIcon4(icon('reset'),p4('恢复此键默认值','Reset this key'),()=>assign(65535));
  reset.disabled=raw===65535;reset.id='resetKey';
  root.replaceChildren(node4('span','cap active',physical4[key4]),info,edit,reset);
  if(reserved4(layer4,key4)){
    const note=key4===28?p4('按住 Fn 临时进入 L1，松开返回。','Hold Fn for L1. Release to return.'):
      key4===41?p4('Fn + Enter 切换伙伴桌面和打字模式。','Fn + Enter switches between the desktop and typing.'):
      pretty4(v)+p4(' · 系统保留键',' · Reserved system key');
    edit.append(node4('span','muted',note));return;
  }
  const kind=layer4>1&&raw===65535?5:!v?3:(v&255)===241?4:(v&255)===242?2:v>>8&&v&255?1:0;
  const types=enumerate4([p4('单键','Single key'),p4('快捷键','Shortcut'),p4('设备功能','Device action'),p4('无动作','No action')]);
  const targets=Array.from({length:mapState.count},(_,i)=>i).filter(l=>l>=2&&l!==layer4);
  if(targets.length||kind===4)types.splice(3,0,[4,p4('切换层','Switch layer')]);
  if(layer4>1)types.push([5,p4('继承基础层','Inherit base')]);
  edit.append(mapDrop4(types,kind,i=>{
    if(i===1){
      $('mapType').value=kind;
      const code=v&255;
      editChord4(0x800|(usages4.includes(code)?code:25));return;
    }
    if(i!==kind)assign([usage[key4]||4,0,0x1f2,0,targets[0]<<8|241,65535][i]);
  },p4('映射类型','Action')));
  if(kind===0){
    const list=[...usages4,256,512,1024,2048];
    if(!list.includes(v))list.push(v);
    edit.append(mapDrop4(list.map(n=>[n,pretty4(n)]),v,assign,p4('输出按键','Output key'),true));
  }else if(kind===1){
    const b=btn4('',()=>editChord4(v),'btn value');
    modNames.forEach((str,i)=>{if((v>>8)&(1<<i))b.append(node4('kbd','',str))});
    b.append(node4('kbd','',bindingName(v&255)),icon('edit'));b.title=p4('编辑快捷键','Edit shortcut');
    edit.append(b);
  }else if(kind===2){
    edit.append(mapDrop4(enumerate4(names4().slice(0,6),1),v>>8,n=>assign(n<<8|242),p4('设备功能','Device action'),true));
  }else if(kind===4){
    // Preserve pre-existing self or L1 targets without offering new self-switches.
    if(!targets.includes(v>>8))targets.unshift(v>>8);
    const layers=targets.map(i=>[i,p4('按住进入 ','Hold for ')+layerTitle4(i)]);
    edit.append(mapDrop4(layers,v>>8,n=>assign(n<<8|241),p4('目标层','Target layer'),true));
  }else if(kind===5)edit.append(node4('span','caption',p4('输出 ','Output ')+pretty4(v)));
}
function drawKeys(){
  const m=mapState,tabs=node4('div','segments layerTabs');
  // Existing device mappings must remain accessible even before "+" is used.
  m.count=Math.max(m.count,layer4+1);
  for(let l=0;l<4;l++)for(let i=0;i<56;i++){
    const raw=mapped(l,i,true);
    if(raw!==65535)m.count=Math.max(m.count,l+1,(raw&255)===241?(raw>>8)+1:0);
  }
  for(let l=0;l<m.count;l++){
    const tab=btn4(layerTitle4(l),()=>{m.path.length=0;m.result='';layer4=l;repaint4()},'',l===layer4);
    tab.dataset.layer=l;tab.prepend(node4('small','','L'+l));tabs.append(tab);
  }
  $('layers').replaceChildren(tabs);
  if(!m.testing&&m.count<4)$('layers').append(mapIcon4(icon('plus'),p4('添加键盘层','Add layer'),()=>editLayer4(true)));
  if(!m.testing&&layer4>1)$('layers').append(mapIcon4(icon('more'),p4('编辑当前层','Edit layer'),()=>editLayer4(false)));
  const test=$('toggleTest');test.hidden=m.testing;test.onclick=testKeys4;
  test.lastElementChild.textContent=p4('测试','Test');
  Array.from($('mapView').children).forEach((b,i)=>{
    b.setAttribute('aria-pressed',i===+m.diagram);
    b.lastElementChild.textContent=i?p4('键位图','Keymap'):p4('实机','Device');
    b.onclick=()=>{m.diagram=!!i;repaint4()};
  });
  const grid=$('board');
  $('mapHardware').hidden=m.diagram;
  (m.diagram?$('stage'):$('mapHardware')).append(grid);
  grid.className=m.diagram?'diagram':'keys';
  grid.replaceChildren(...physical4.map((k,i)=>{
    const raw=mapped(layer4,i,true),v=mapped(layer4,i),custom=raw!==65535;
    const b=btn4('',()=>selectKey4(i),m.diagram?'':'key',m.testing&&m.path.length?m.path.some(x=>x.key===i):key4===i);
    const brief=i===28?'Fn':layer4>1&&!custom?'▽':legend4(v);
    b.dataset.index=i;
    b.title=physicalLabel4(layer4,i)+' → '+(i===28?'L1':pretty4(v));b.setAttribute('aria-label',b.title);
    if(custom)b.dataset.custom='';
    if(custom||layer4===1&&v)b.dataset.bind=brief.length>3?'•':brief;
    if(m.diagram)b.append(node4('small','',({41:'↵',42:'⌃',43:'⌥',55:'␣'})[i]||k),brief.length>4?'…':brief);
    return b;
  }));
  const needsUpdate=layer4===1&&(mapped(1,key4)&255)===241&&key4!==28&&state.phase==='online'&&!(state.firmwareBuild>=2026121704);
  txt('mapHint',m.testing?p4('先点 Fn 或切层键，再点目标键，测试后自动回到基础层。','Click Fn or a layer key, then a target key. Testing returns to the base layer.'):
    needsUpdate?p4('按住 Fn 连续切层需要固件 0.4.8。旧版可从基础层切换。','Holding Fn while switching layers requires firmware 0.4.8. On older versions, switch from Base.'):
    layer4>1?p4('按住切层键进入 L','Hold the switch for L')+layer4+p4('，松开返回上一层。',' and release to return.'):
    layer4===1?p4('按住 Fn 进入此层，松开返回基础层。点按任意键修改映射。','Hold Fn to use this layer. Click a key to edit its mapping.'):
    p4('点击按键编辑映射，点击 Fn 查看功能层','Click a key to edit its mapping or Fn to see the function layer'));
  drawInspector4();
}
function drawMapLCD(){
  if(!art4||mapState.diagram)return;
  panel4('mapLCD',draft4[2],true);
}
