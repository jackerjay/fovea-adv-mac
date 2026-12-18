
// No file contents, credentials, SSIDs or LAN addresses are persisted here.
window.driveView=(()=>{
  const host=window.foveaHost, p=phrase;
  let tab='device',scope='',job='',network=null,ip='',lan=false,card=null,dir='',moving='',rows=[],more=false,epoch=0;
  const usb=()=>state.desk?.wired&&Number.isSafeInteger(state.desk?.usbSession)&&state.desk.usbSession>0;
  const supported=()=>state.phase==='online'&&state.verified&&state.binding==='local'&&state.desk?.drive;
  const message=(text='',error=false)=>{
    $('driveFeedback').dataset.error=error;
    $('driveFeedback').hidden=!text;txt('driveFeedback',text);
  };
  const units=n=>{
    let i=0;
    while(n>=1024&&i<4){i++;n/=1024}
    return Number(n.toFixed(i?2:0))+' '+['B','KiB','MiB','GiB','TiB'][i];
  };
  const join=name=>dir?dir+'/'+name:name;
  function resetCard(){
    card=null;dir='';moving='';rows=[];more=false;
    $('fileForm').hidden=true;$('fileTarget').value='';
    $('sdRows').replaceChildren();txt('sdPath','');
  }
  function reset(){
    ++epoch;
    if(job==='import'||job==='export')host?.transfer?.(true).catch(()=>{});
    resetCard();network=null;ip='';lan=false;job='';message();
    for(const id of ['wifiName','lanAddress','wifiOrigin'])$(id).value='';
    $('wifiList').replaceChildren();$('driveProgress').hidden=true;
  }
  function fail(code){
    if(['changed','missing','stale','auth','interrupted'].includes(code))resetCard();
    if(['offline','auth','interrupted','stale'].includes(code)){ip='';lan=false;network=null}
    if(code==='cancelled'){message(p('已取消','Cancelled'));return}
    const why={
      missing:p('未找到可用的 SD 卡。插入 FAT 格式的卡后再检查。','No usable SD card. Insert a FAT card and check again.'),
      invalid:p('请检查名称、地址或文件大小。单个文件须小于 4 GiB。','Check the name, address or file size. Files must be smaller than 4 GiB.'),
      password:p('请输入 8 至 63 个可打印的英文字符。','Use 8 to 63 printable ASCII characters.'),
      stale:p('设备会话已变化，请重新连接并检查卡。','The device session changed. Reconnect and check the card.'),
      offline:p('未能连接。检查密码、局域网权限和设备地址，确保双方在同一网络。','Check the password, local network permission, IP and network.'),
      locked:p('卡不可写，或此操作需要 USB。','The card is read-only or the operation requires USB.'),
      busy:p('请回到打字模式，结束听写或更新后重试。','Return to typing mode and finish dictation or updates first.'),
      changed:p('卡或源文件已更换，请重新检查。','Card or source changed. Check again.'),
      full:p('SD 卡空间不足。','The SD card is full.'),
      io:p('读写失败，请检查卡、文件权限和可用空间。','Check the card, file permissions and available space.'),
      exists:p('同名文件已存在，请换个名称。','Already exists. Choose a different name.'),
      notEmpty:p('请先移除目录中的文件。','Empty the folder first.'),
      auth:p('身份验证失败，请核对 ADV 的局域网地址。','Authentication failed. Check the ADV address.'),
      interrupted:p('传输已中断。重新检查卡后确认最后一次操作。','Interrupted. Check the card to confirm the last operation.')
    };
    message(why[code]||p('操作未完成，请检查设备连接后重试。','Operation failed. Check your device connection.'),true);
  }
  function select(next){
    if(job)return;
    tab=next;message();$('fileForm').hidden=true;
    $('page').scrollTop=0;render();
  }
  const tabs=document.querySelectorAll('[data-drive-tab]');
  for(const b of tabs)b.onclick=()=>select(b.dataset.driveTab);
  function render(){
    $('driveTabs').hidden=!host?.drive;
    const live=[state.generation,state.name,!!supported(),state.desk?.usbSession].join('/');
    if(scope!==live){reset();scope=live}
    if(page!=='link')return;
    for(const b of tabs){b.setAttribute('aria-pressed',tab===b.dataset.driveTab);b.disabled=!!job}
    $('deviceLink').hidden=tab!=='device';$('drivePanel').hidden=tab==='device';
    if(tab==='device')return;
    const ok=supported(),wifi=tab==='wifi',wired=usb(),d=state.desk;
    const blocked=d?.wifiBusy||d?.privateScreen||d?.recording>0||updateBusy();
    const disabled=!!(job||blocked||!ok);
    const old=state.phase==='online'&&state.verified&&!d?.drive;
    txt('driveTitle',wifi?p('Wi-Fi 配对','Wi-Fi pairing'):p('SD 卡管理','SD card'));
    txt('driveRoute',ok?(ip&&(lan||wifi)?p('Wi-Fi 已验证','Wi-Fi verified')+' · '+ip:
      wired?p('USB 已验证','USB verified'):p('蓝牙已验证','Bluetooth verified')):'');
    $('driveRoute').dataset.ready=!!ok;
    const noDevice=old?p('此功能需要 ADV 0.4.9 或更高版本，请先更新固件。','Update ADV to firmware 0.4.9 or later to use this feature.'):
      p('请先启动设备服务，并在「设备连接」中完成匹配。','Start the device service and pair in Device connection.');
    const wifiHelp=wired?p('通过 USB 给 ADV 配置 2.4 GHz 网络。密码只保存在设备上。','Set up 2.4 GHz Wi-Fi over USB. Only ADV saves the password.'):
      p('在 ADV 的「系统设置 → Wi-Fi」配网，记下地址，按 Esc 回到打字模式。也可以接入 USB 配网。','Join Wi-Fi in ADV Settings, note the address and press Esc to return to typing. USB setup is also available.');
    txt('driveHelp',!ok?noDevice:blocked?p('退出机身菜单，等待听写或更新完成。','Exit the device menu and wait for dictation or updates to finish.'):
      wifi?wifiHelp:p('浏览整张卡。导入和导出保留已有文件，取卡前请先弹出。','Browse the entire card. Transfers keep existing files. Eject before removal.'));
    $('driveUpgrade').hidden=!old;
    $('driveWifi').hidden=!ok||!wifi;$('driveSD').hidden=!ok||wifi;
    if(!ok)return;
    for(const el of document.querySelectorAll('#driveWifi button,#driveWifi input,#driveSD button,#driveSD input'))el.disabled=disabled;
    for(const id of ['wifiJoin','wifiButtons','wifiUpdates','wifiStatus'])$(id).hidden=!wired;
    txt('networkState',network?.up?network.ssid+' · '+network.ip:network?.saved?network.ssid+' · '+p('已保存','Saved'):
      network?p('未连接','Disconnected'):p('ADV 网络','ADV network'));
    txt('wifiStatus',p('读取状态','Read status'));txt('wifiScan',p('扫描附近网络','Scan networks'));
    txt('wifiSaved',p('连接已保存网络','Join saved network'));
    txt('wifiLeave',p('断开','Disconnect'));txt('wifiForget',p('忘记网络','Forget network'));
    $('wifiLeave').hidden=!network?.up;$('wifiForget').hidden=!network?.saved;
    $('wifiSaved').hidden=!!network&&(!network.saved||network.up);
    field('wifiName',p('输入网络名称，或从扫描结果选择','Network name or select a scan result'));
    txt('wifiSave',p('输入密码并连接','Enter password and join'));
    txt('lanTitle',p('连接这台 Mac','Connect to this Mac'));
    txt('lanHelp',p('两台设备接入同一局域网。保留蓝牙验证，Wi-Fi 用于 SD 卡文件传输。','Use the same LAN. Bluetooth verifies your ADV while Wi-Fi carries SD card files.'));
    field('lanAddress',p('ADV 局域网 IPv4 地址','ADV private IPv4 address'));
    txt('lanLink',ip?p('重新验证','Verify again'):p('验证 Wi-Fi 连接','Verify Wi-Fi'));
    txt('wifiUpdateTitle',p('自动下载固件','Automatic firmware downloads'));
    txt('wifiMode',!network?'':network.mode===2?p('自动安装','Auto install'):network.mode===1?p('下载后询问','Ask after download'):p('已关闭','Off'));
    txt('wifiUpdateHelp',p('需可写 SD 卡和签名更新源。设备空闲且电量充足时会自动检查，下载后在机身确认安装。','Requires writable SD and a signed feed. ADV checks while idle with enough power. Confirm installation on the device.'));
    field('wifiOrigin',p('HTTPS 更新源，例如 host.example/adv','HTTPS host and path, e.g. host.example/adv'));
    txt('wifiEnable',p('下载后询问','Ask after download'));txt('wifiDisable',p('关闭','Turn off'));$('wifiDisable').hidden=!network?.mode;
    $('driveUSB').disabled=disabled||!wired;$('driveLAN').disabled=disabled||!ip;
    $('driveUSB').setAttribute('aria-pressed',!lan&&!!wired);
    $('driveLAN').setAttribute('aria-pressed',lan);
    const route=lan?ip:wired;
    txt('sdCapacity',card?units(card.free)+p(' 可用，共 ',' free of ')+units(card.total):
      route?p('尚未读取 SD 卡','Card not checked'):p('请连接 USB 或验证 Wi-Fi','Connect USB or verify Wi-Fi'));
    $('sdRefresh').disabled=disabled||!route;txt('sdRefresh',card?p('刷新','Refresh'):p('检查 SD 卡','Check SD card'));
    $('sdEject').hidden=!card;txt('sdEject',p('弹出','Eject'));
    $('sdContents').hidden=$('sdMeter').hidden=!card;
    if(card){
      $('sdMeter').value=1-card.free/card.total;
      $('sdMeter').setAttribute('aria-label',$('sdCapacity').textContent);
      txt('sdUp',p('上一级','Up'));$('sdUp').disabled=disabled||!dir;
      txt('sdPath','/'+dir);$('sdPath').title='/'+dir;
      txt('newFolder',p('新建文件夹','New folder'));txt('sdImport',p('导入','Import'));
      txt('sdMore',p('加载更多','Load more'));$('sdMore').hidden=!more;
    }
  }
  function field(id,title){$(id).placeholder=title;$(id).setAttribute('aria-label',title)}
  function button(name,fn){
    const b=document.createElement('button');b.className='plain';b.textContent=name;b.onclick=fn;return b;
  }
  function drawRows(){
    const list=$('sdRows');list.replaceChildren();
    if(!rows.length){
      const e=document.createElement('p');e.textContent=p('文件夹为空','This folder is empty');list.append(e);
    }
    for(const item of rows){
      const name=item.name,full=join(name),row=document.createElement('div');
      row.className='sdEntry';
      const title=document.createElement(item.folder?'button':'span');
      title.className='sdName';title.title=name;title.dir='auto';
      if(item.folder){title.append(icon('right'));title.onclick=()=>run('list',full)}
      title.append(document.createTextNode(name));
      const size=document.createElement('span');size.className='sdSize';
      size.textContent=item.folder?p('文件夹','Folder'):units(item.size);
      row.append(title,size);
      if(!item.folder)row.append(button(p('导出','Export'),()=>run('export',full)));
      const del=button(p('删除','Delete'),()=>run('delete',full));del.classList.add('sdRemove');
      row.append(button(p('重命名或移动','Rename or move'),()=>edit(full)),del);
      list.append(row);
    }
  }
  function edit(full){
    moving=full;$('fileForm').hidden=false;
    field('fileTarget',full?p('相对卡根目录的完整路径','Full path relative to card root'):p('文件夹名称','Folder name'));
    txt('fileOK',full?p('保存路径','Save path'):p('创建','Create'));
    $('fileTarget').value=full;$('fileTarget').focus();$('fileTarget').select();
  }
  async function run(action,path='',arg=''){
    if(job||!supported())return;
    const ticket=epoch,transfer=action==='import'||action==='export';
    const call=async(op,target='',value='',offset=0)=>{
      const addr=action==='verify'?arg:tab==='sd'&&lan?ip:'';
      const result=await host.drive({action:op,path:target,arg:value,offset,token:card?.token||0,
        generation:state.generation,session:state.desk.usbSession||0,ip:addr});
      if(ticket!==epoch)throw 'stale';
      return result;
    };
    job=action;
    $('fileForm').hidden=true;
    message(transfer?p('等待选择文件…','Choose a file…'):action==='scan'?p('正在扫描附近的加密网络…','Scanning for secured networks…'):
      action==='join'||action==='saved'?p('等待 ADV 连接网络…','Waiting for ADV to join…'):p('正在与 ADV 通信…','Contacting ADV…'));
    render();
    let timer;
    if(transfer){
      timer=setInterval(async()=>{
        try{
          const r=await host.transfer(false);
          if(ticket!==epoch||job!==action||!r?.size)return;
          message();const el=$('driveProgress');el.hidden=false;
          el.querySelector('progress').value=r.done/r.size;
          el.querySelector('span').textContent=units(r.done)+' / '+units(r.size);
        }catch{}
      },250);
    }
    try{
      if(tab==='wifi'){
        if(action==='scan'){
          const nets=await call('scan');
          $('wifiList').replaceChildren();
          for(const net of nets){
            const b=button(net.name,()=>{$('wifiName').value=net.name;run('join','',net.name)});
            const db=document.createElement('span');db.textContent=net.dbm+' dBm';b.append(db);$('wifiList').append(b);
          }
          message(nets.length?p('选择网络以输入密码。','Choose a network to enter its password.'):p('未扫描到加密网络。','No secured networks found.'));
        }else{
          const next=await call(action==='verify'?'status':action,'',arg);
          if(!next||typeof next.up!=='boolean')throw 'invalid';
          if(action==='verify'&&(!next.up||next.ip!==arg))throw 'auth';
          if(action==='verify'||(action!=='status'&&action!=='channel')||ip!==next.ip){
            ip=action==='verify'?arg:'';lan=!!ip&&!usb();resetCard();
          }
          network=next;
          $('lanAddress').value=next.up?next.ip:'';
          $('wifiName').value='';$('wifiOrigin').value=next.server||githubOrigin;
          $('wifiList').replaceChildren();
          if(action==='verify')message(p('已验证这台 ADV。可在「SD 卡管理」选择 Wi-Fi。','ADV verified. Choose Wi-Fi in SD card.'));
          else if(action==='channel')message(next.mode?p('已开启自动下载，安装需在机身确认。','Automatic download enabled. Approve installation on ADV.'):p('已关闭自动下载。','Automatic downloads off.'));
          else message(next.up?p('ADV 已联网。验证局域网连接后可传输文件。','ADV is online. Verify Wi-Fi to transfer files.'):p('已读取设备状态。','Device status received.'));
        }
      }else if(action==='eject'){
        await call('eject');resetCard();message(p('可以拔卡了。再次检查或重启前，设备不会自动挂载。','Safe to remove. Automatic mounting is paused until a new check or restart.'));
      }else if(action==='export'){
        const r=await call(action,path);message(p('已导出 ','Exported ')+units(r.bytes));
      }else{
        let notice='';
        if(action==='mount'){
          const current=dir;resetCard();card=await call('mount');path=current;
        }else if(!['list','more'].includes(action)){
          const result=await call(action,path,arg);
          notice=action==='import'?p('已导入 ','Imported ')+result.name:p('已保存更改。','Changes saved.');
          path=dir;
          if(action==='delete'||action==='import')card=await call('mount');
        }
        if(action==='more')path=dir;
        const batch=await call('list',path,'',action==='more'?rows.length:0);
        dir=path;rows=action==='more'?rows.concat(batch.rows):batch.rows;more=batch.more;
        drawRows();message(notice);
      }
    }catch(e){
      if(ticket===epoch)fail(typeof e==='string'?e:'interrupted');
    }finally{
      clearInterval(timer);
      if(ticket===epoch){job='';$('driveProgress').hidden=true;render()}
    }
  }
  function route(useLan){
    if(lan===useLan||job)return;
    lan=useLan;resetCard();message();render();
  }
  $('driveCancel').onclick=()=>host.transfer(true).catch(()=>{});
  $('wifiScan').onclick=()=>run('scan');
  $('wifiSaved').onclick=()=>run('saved');
  $('wifiLeave').onclick=()=>run('leave');
  $('wifiForget').onclick=()=>run('forget');
  $('wifiStatus').onclick=()=>run('status');
  $('wifiJoin').onsubmit=e=>{e.preventDefault();run('join','',$('wifiName').value)};
  $('lanForm').onsubmit=e=>{e.preventDefault();run('verify','',$('lanAddress').value.trim())};
  $('wifiChannel').onsubmit=e=>{e.preventDefault();run('channel','',$('wifiOrigin').value.trim().replace(/^https:\/\//i,'').replace(/\/+$/,''))};
  $('wifiDisable').onclick=()=>run('channel');
  $('driveUSB').onclick=()=>route(false);$('driveLAN').onclick=()=>route(true);
  $('toWifi').onclick=()=>select('wifi');
  $('sdRefresh').onclick=()=>run('mount');$('sdEject').onclick=()=>run('eject');
  $('sdUp').onclick=()=>run('list',dir.split('/').slice(0,-1).join('/'));
  $('sdMore').onclick=()=>run('more');
  $('newFolder').onclick=()=>edit('');
  $('sdImport').onclick=()=>run('import',dir);
  $('fileCancel').onclick=()=>{$('fileForm').hidden=true};
  $('fileForm').onsubmit=e=>{
    e.preventDefault();
    const v=$('fileTarget').value;
    if(moving)run('move',moving,v);
    else run('mkdir',join(v));
  };
  document.addEventListener('visibilitychange',()=>{if(document.hidden){reset();render()}});
  render();
  return {render};
})();
