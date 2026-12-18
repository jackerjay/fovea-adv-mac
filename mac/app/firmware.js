"use strict";

let fwMode='normal', restartTarget=null;
const updateBusy=()=>['confirm','write','verify','restart'].includes((state.update||state.desk?.upgrade)?.stage);
const usbInstallReady=()=>state.desk?.updateProtocol==='U1' && state.desk.wired &&
  Number.isSafeInteger(state.desk.usbSession) && state.desk.usbSession>0 && !!state.desk.config;
for(const [id,mode] of [['fwNormal','normal'],['fwRescue','rescue'],['fwFirst','first']]){
  $(id).onclick=()=>{
    if(fwInProgress()||updateBusy()||fwMode===mode)return;
    if(['inspect','review'].includes(fw.stage))send('firmware:cancel');
    if(fwMode==='normal')leaveChannel();
    fwMode=mode;
    fw={stage:'idle'};
    renderFirmware();
  };
}
let channelState={stage:'idle',configured:false,track:'tested'};
function receiveChannel(model){
  channelState=model;
  renderFirmware();
}
function leaveChannel(){
  // Native work may have started since the last WebView poll. Cancellation
  // drops the pending check or review only, never a submitted USB transfer.
  if(!updateBusy()&&(channelState.stage!=='idle'||window.foveaHost?.downloads()))send('update:cancel');
}
for(const id of ['onlineAction','onlineSource','normalChoose']){
  $(id).onclick=()=>{
    const button=$(id);
    if(fwMode==='normal'&&!button.disabled)send('update:'+button.dataset.action);
  };
}
function renderChannel(ready,blocked){
  const p=phrase, c=channelState, stage=c.stage, running=['downloading','checking'].includes(stage);
  const preview=window.foveaHost?.downloads()&&!usbInstallReady();
  const action=running?'cancel':!c.configured?'source':stage==='found'?'download':stage==='verified'?(preview?'export':'review'):'check';
  const button=$('onlineAction');
  txt('onlineAction',({
    cancel:stage==='checking'?p('取消检查','Cancel check'):p('取消下载','Cancel'),
    source:p('设置更新源…','Set source…'),check:p('检查更新','Check updates'),
    download:p('下载更新','Download'),export:p('另存更新包…','Save package…'),review:p('确认安装…','Review update…')
  })[action]);
  button.dataset.action=action;
  const catalog=window.foveaHost?.downloads()&&c.configured;
  button.disabled=blocked||(!ready&&!['source','cancel'].includes(action)&&!(catalog&&action==='check'));
  txt('onlineSource',p('更改…','Change…'));
  $('onlineSource').dataset.action='source';
  $('onlineSource').disabled=blocked||running;
  $('onlineSource').hidden=!c.configured;
  txt('normalChoose',preview?p('校验本地包…','Verify local file…'):p('选择本地更新包…','Choose local file…'));
  $('normalChoose').dataset.action='choose';
  $('normalChoose').disabled=!ready||blocked||running;
  const track=c.track==='preview'?p('候选版','Preview'):c.github?p('发布版','Release'):p('实机验证版','Device-tested');
  txt('normalAbout',c.configured?(c.github?'GitHub · ':p('更新渠道 · ','Channel · '))+track:p('在线更新未配置','Online updates not configured'));
  txt('normalDetail',c.configured?
    p('手动检查更新。也可以选择本地 .fadv 文件。','Check manually or choose a local .fadv file.'):
    p('设置 HTTPS 更新源，或直接选择本地 .fadv 文件。','Set an HTTPS source or choose a local .fadv file.'));
  if(preview)txt('normalDetail',p('手动检查签名更新，或校验本地 .fadv 文件。','Check for signed updates or verify a local .fadv file.'));
  if((!ready&&!catalog)||blocked||stage==='idle')return null;
  const version='v'+c.version+' · '+c.build, size=(c.bytes/1000000).toFixed(2)+' MB';
  const retry=p('请检查网络和更新源后重试，或选择本地更新包。','Check the network and source, or use a local file.');
  const stopped=p('已停止更新，设备未写入。','Update stopped. Nothing was written.');
  return ({
    listed:[p('已获取签名固件 ','Signed firmware ')+version,
      p('连接已匹配的 ADV，保持 USB 空闲后重新检查以下载。','Connect your matched ADV over USB and check again when it is idle to download.')],
    checking:[p('正在检查更新','Checking for updates'),track],
    current:[p('已是该渠道最新版本','Up to date on this channel'),track+' · '+version],
    ahead:[p('当前版本高于该渠道','Ahead of this channel'),track+' · '+version],
    found:[p('发现更新 ','Update available ')+version,track+' · '+size+(preview?p(' · 清单已验签，下载后可另存。',' · Signed release. Download to save.'):p(' · 清单已验签，下载后可确认安装。',' · Signed release. Download to review.'))],
    downloading:[p('正在下载 ','Downloading ')+c.progress+'%',version+' · '+size],
    verified:[p('更新包已验签 ','Verified ')+version,preview?p('可另存为 .fadv 文件，预览版不会写入 ADV。','Save as .fadv. The preview leaves the ADV unchanged.'):p('仅写备用分区。确认后，还需在 ADV 上按回车。','Only the inactive slot changes. Confirm here, then press Enter on your ADV.')],
    invalid:[p('更新签名或内容不匹配','Invalid signature or contents'),stopped,true],
    replay:[p('更新清单过旧或版本冲突','Stale or conflicting release'),stopped,true],
    size:[p('更新文件大小异常','Unexpected download size'),stopped,true],
    network:[p('未能获取更新','Update unavailable'),retry,true]
  })[stage];
}
function progressSteps(id,labels,current){
  $(id).replaceChildren(...labels.map((label,i)=>{
    const el=document.createElement('span'), n=document.createElement('b');
    el.className=i===current?'now':i<current?'done':'';
    n.textContent=i<current?'✓':i+1;
    el.append(n,label);
    return el;
  }));
}
function renderNormal(){
  const p=phrase,s=state,online=s.phase==='online'&&s.verified,d=online?s.desk:null;
  const v=online&&s.firmware?'v'+s.firmware:null, u=s.update||d?.upgrade;
  const active=updateBusy(),busy=d?.wifiBusy||d?.privateScreen||d?.recording||['speaking','draining','pausing'].includes(s.voice?.stage);
  const legacy=s.firmware==='0.4.2'&&s.firmwareBuild===2026121605&&d?.slot==null;
  const layout=legacy||['app0','app1'].includes(d?.slot);
  const matched=s.binding==='local'&&s.name&&s.tag&&Number.isInteger(s.generation);
  const ready=v&&s.firmwareBuild&&matched&&d?.direct&&d.wired&&layout&&['ready','saved'].includes(d.sync)&&!busy;
  // Rust checks the full device ID and all config bytes after reboot. Only the
  // older host needs the local diagnostic fallback for a missing receipt.
  if(window.foveaHost)restartTarget=null;
  if(!window.foveaHost&&u?.stage==='restart'&&s.tag&&restartTarget?.generation!==s.generation){
    restartTarget={tag:s.tag,name:s.name,build:u.build,version:u.version,slot:d.slot,generation:s.generation,deadline:Date.now()+45000};
    setTimeout(renderFirmware,45050);
  }
  if(u?.stage==='confirm')restartTarget=null;
  const pending=restartTarget&&(!online||s.generation===restartTarget.generation||!v||!s.firmwareBuild||
    s.tag!==restartTarget.tag||s.name!==restartTarget.name||!d||restartTarget.slot&&!d.slot);
  const waiting=pending&&Date.now()<restartTarget.deadline&&u?.stage!=='error';
  const checked=restartTarget&&!pending;
  let head=p('连接你的 ADV','Connect your ADV');
  let note=p('保持正常开机，连接 USB 数据线并完成 Mac 匹配。','Keep the ADV on. Connect a USB data cable and match this Mac.');
  let step=0;
  if(v&&!d?.direct&&d){
    head=p('当前固件不支持直连更新','Direct updates unavailable');
    note=p('请在「安装与迁移」中一次性安装更新器。完成后可正常开机更新。','Choose Install & migrate to install the updater once. Future updates run with the ADV on.');
  }else if(d?.wifiBusy||d?.privateScreen){
    head=p('机身固件更新中','On-device updater open');
    note=p('请先在 ADV 上完成或退出 Wi-Fi 更新，再通过 USB 更新。','Finish or exit Wi-Fi update on your ADV before updating over USB.');
  }else if(v&&d?.direct&&!d.wired){
    head=p('请接入 USB 数据线','Connect a USB data cable');
    note=p('保持蓝牙匹配，接入后自动验证 USB。','Keep Bluetooth paired. The USB connection is verified automatically.');
  }else if(busy||v&&d?.direct&&!['ready','saved'].includes(d.sync)){
    head=p('等待设备空闲','Waiting for the ADV');
    note=p('请先结束听写、保存键位，再回到机身桌面。','Finish dictating, save any changes and return to the ADV desktop.');
  }else if(v&&matched&&d?.direct&&d.wired&&!layout){
    head=p('等待设备确认启动分区','Waiting for the active slot');
    note=p('保持 USB 连接。分区未确认时不会开始更新。','Keep USB connected. The update will wait for the ADV to confirm its active slot.');
  }else if(ready){
    head=p('USB 直连更新已就绪','Ready to update over USB');
    note=p('无需 SD 卡。只写备用分区，保留配对和键位。在 ADV 上按回车才会安装。','No SD card needed. Pairing and keys are preserved. Press Enter on your ADV to install.');
  }
  if(ready&&window.foveaHost?.downloads()&&!usbInstallReady()){
    head=p('可以检查固件更新','Ready to check for updates');
    note=p('预览版支持下载和校验，不会写入 ADV。','Download and verify firmware without installing it on the ADV.');
  }
  if(u?.stage==='confirm'){
    head=p('请在 ADV 上按回车','Press Enter on the ADV');
    note=p('按 Esc 取消。30 秒内未确认会自动退出。','Press Esc to cancel. Confirmation expires in 30 seconds.');
  }else if(u?.stage==='write'||u?.stage==='verify'){
    step=u.stage==='write'?1:2;
    head=(step===1?p('正在写入备用分区','Writing inactive slot'):p('正在读回校验','Checking flash copy'))+' · '+u.percent+'%';
    const count=Number.isInteger(u.bytes)&&Number.isInteger(u.total)?
      u.bytes.toLocaleString('en-US')+' / '+u.total.toLocaleString('en-US')+p(' 字节 · ',' bytes · '):'';
    note=count+p('保持供电和 USB 连接。','Keep USB and power connected.');
  }else if(u?.stage==='restart'||waiting){
    step=3;head=p('等待重启并核对版本','Waiting for restart and version check');
    note=s.update?p('正在核对原设备、固件版本、启动分区和键位配置。','Checking device identity, firmware, boot slot and keymap.'):
      p('重新连接后读取实机版本。尚未确认更新成功。','The new version must be verified after reconnection.');
  }else if(s.update?.stage==='complete'){
    step=4;head=p('更新完成','Update complete');
    note='v'+u.version+' · '+u.build+p(' · 备用分区已启动，键位配置一致。',' · New slot active. Keymap unchanged.');
  }else if(u?.stage==='error'){
    head=p('更新未完成','Update incomplete');
    note=({unconfirmed:p('尚未确认启动结果，请重新连接后核对实机版本。','Boot result unknown. Reconnect and check the device version.'),
      cancel:p('机身已取消或确认超时。','Cancelled or timed out.'),
      package:p('签名、型号或构建号不符。请选择正确的更新包。','Check the signature, model and build.'),
      busy:d?.wifiBusy||d?.privateScreen?
        p('请先在 ADV 上完成或退出 Wi-Fi 更新，再重新确认 USB 更新。','Finish or exit the Wi-Fi update on your ADV, then review the USB update again.'):
        p('请结束听写并返回机身桌面。','Finish dictating and return to the ADV desktop.'),
      readback:p('重启后版本或分区不符，请核对实机状态。','Version or boot slot differs after restart. Check the ADV.'),
      configuration:p('新固件已启动，键位配置与更新前不一致。请先核对，暂勿覆盖。','New firmware booted with a different keymap. Review before saving.'),
      verify:p('校验失败，未切换启动分区。','Verification failed. Boot slot unchanged.'),
      write:p('写入失败，未切换启动分区。','Write failed. Boot slot unchanged.')})[u.reason]||p('连接中断，请核对设备版本后重试。','Connection interrupted. Check the device version before retrying.');
  }else if(pending&&!waiting){
    step=3;head=p('尚未确认启动结果','Boot result unknown');
    note=p('请重新连接原设备核对版本。','Reconnect the original ADV to verify its version.');
  }else if(checked){
    const sameSlot=restartTarget.slot&&restartTarget.slot===d.slot;
    const ok=!sameSlot&&s.firmwareBuild===restartTarget.build&&s.firmware===restartTarget.version;
    step=ok?4:3;
    head=ok?p('更新完成','Update complete'):sameSlot?p('仍在原分区运行','Still running the previous slot'):p('启动版本与目标不符','Booted version differs');
    note=p('实机已回报 ','Device reports ')+v+' · '+s.firmwareBuild;
  }
  txt('normalTitle',v?'Fovea ADV '+v:'Fovea ADV');
  txt('normalSource',v?p('当前构建 ','Current build ')+s.firmwareBuild+(d?.slot?' · '+d.slot:''):p('设备版本未读取','Version unavailable'));
  const channel=renderChannel(ready,active||waiting||fwInProgress());
  if(channel)[head,note]=channel;
  $('normalStatus').classList.toggle('issue',channel?!!channel[2]:u?.stage==='error');
  txt('normalStatus',head);txt('normalHint',note);
  const bar=$('normalProgress'), downloading=channel&&channelState.stage==='downloading';
  bar.hidden=!active&&!waiting&&!downloading;
  if(downloading)bar.value=channelState.progress;
  else if(active&&Number.isInteger(u.percent))bar.value=u.percent;
  else bar.removeAttribute('value');
  if(window.foveaHost?.downloads()&&!usbInstallReady()&&!s.update){
    const step={checking:0,found:1,downloading:1,verified:3}[channelState.stage]??0;
    progressSteps('normalFlow',[p('检查更新','Check'),p('下载','Download'),p('验签','Verify'),p('另存','Save')],step);
    return;
  }
  progressSteps('normalFlow',[p('确认版本','Confirm'),p('安装','Install'),p('校验','Verify'),p('重启检查','Restart')],channel?0:step);
}

let fw = {stage:'idle'}, selectedAction;
const fwInProgress = () => ['recheck','write','verify'].includes(fw.stage);
function receiveFirmware(model){
  fw=model;
  if (model.stage==='review') selectedAction=model.options[0].action;
  renderFirmware();
}

function renderFirmware(){
  const p=phrase, stage=fw.stage, review=stage==='review', checking=stage==='inspect';
  const locked=fwInProgress(), verified=stage==='verified', error=stage==='error';
  if(state.update && updateBusy())fwMode='normal';
  const online=state.phase==='online', version=online && state.verified && state.firmware;
  const nativeRom=window.foveaHost?.recovery?.();
  const voiceBusy=['ready','speaking','draining','pausing','starting','pairing','binding'].includes(state.voice?.stage);
  const voiceHint=nativeRom?p('请先停止独立设备服务或退出旧版应用，再进入下载模式。','Stop the device service or quit the previous app before entering download mode.'):
    p('请先在「语音输入」暂停语音桥，再让 ADV 进入下载模式。','Pause the bridge in Voice input before entering download mode.');
  const steps=[p('检查设备','Check USB'),p('确认镜像','Review'),p('写入与校验','Write & verify'),p('重启检查','Restart')];
  const step=verified?3:locked?2:review?1:0;
  const first=fwMode==='first', normal=fwMode==='normal';
  txt('fwNormal',p('固件更新','Update'));
  txt('fwRescue',p('救援刷机','Rescue flash'));
  txt('fwFirst',p('安装与迁移','Install & migrate'));
  for(const [id,selected] of [['fwNormal',normal],['fwRescue',fwMode==='rescue'],['fwFirst',first]]){
    $(id).setAttribute('aria-pressed',selected);
    $(id).disabled=locked||updateBusy();
  }
  $('normalPanel').hidden=!normal;
  $('rescuePanel').hidden=normal;
  renderNormal();
  progressSteps('fwFlow',steps,step);
  txt('fwTitle', review ? fw.current || (fw.source==='unknown'?p('镜像未知或损坏','Unknown or damaged image'):p('上次写入中断','Interrupted write')) :
      verified ? fw.target : first?p('安装 Fovea ADV','Install Fovea ADV'):p('强制重刷分区','Reflash partitions'));
  txt('fwSubtitle',review ? fw.port+'  ·  ESP32-S3  ·  8 MB  ·  '+fw.chip :
    'Fovea ADV __FIRMWARE_VERSION__ · USB ROM · ESP32-S3');
  const probe=$('fwProbe');
  probe.hidden=locked || review;
  probe.disabled=normal||checking||voiceBusy||updateBusy();
  probe.textContent=checking?p('检查中…','Checking…'):error?p('重新检查','Try again'):p('检查 USB 设备','Check USB device');
  if(checking&&nativeRom){
    probe.disabled=false;
    probe.textContent=p('取消检查','Cancel check');
  }
  $('fwReview').hidden=!review;
  $('fwResult').classList.toggle('issue',error);
  $('fwProgress').hidden=!locked && !checking;
  if (Number.isInteger(fw.percent)) $('fwProgress').value=fw.percent;
  else $('fwProgress').removeAttribute('value');
  $('fwSteps').hidden=checking||locked||review||verified;
  const instructions=[
    p('核对机身为 Cardputer ADV，备份能读取的个人数据。','Check the Cardputer ADV model and back up any accessible data.'),
    p('拔掉 USB，将开关拨到 OFF。按住 G0，用 USB 数据线接回 Mac，等两秒后松开。黑屏正常。','Unplug USB and switch to OFF. Hold G0, plug the data cable into your Mac, then release G0 after two seconds. The screen stays dark.'),
    p('关闭其他串口工具，点击「检查 USB 设备」。检查只读取数据，写入前还需在 Mac 上确认。','Close other serial tools and check USB. Inspection is read-only. A Mac confirmation is required before writing.')
  ];
  $('fwSteps').replaceChildren(...instructions.map(line=>{
    const li=document.createElement('li');li.textContent=line;return li;
  }));
  const failure={
    noPort:p('没有发现下载端口。请用 USB 数据线按下方步骤连接。','No download port found. Follow the USB steps below.'),
    multiple:p('发现多个下载端口。只保留要操作的 ADV。','Multiple download ports. Leave only the intended ADV connected.'),
    chip:p('无法确认芯片型号。请核对机身与端口。','Unrecognized chip. Check the board and USB port.'),
    protected:p('设备启用了安全启动或 Flash 加密，已停止。','Secure boot or flash encryption is enabled. Stopped.'),
    capacity:p('无法确认是 8 MB 内置闪存。','Could not verify 8 MB embedded flash.'),
    slot:p('无法确认当前启动分区，已停止刷机。','Boot slot could not be confirmed. Flashing blocked.'),
    layout:p('引导程序、分区表或原厂镜像未通过核对，已停止刷机。','Bootloader, partition table or factory image not recognized. Flashing blocked.'),
    first:p('识别到原厂系统，请使用「安装与迁移」。','Factory system found. Choose Install & migrate.'),
    rescue:p('已有固件。需要重刷时请使用「救援刷机」。','Already installed. Use Rescue flash if needed.'),
    image:p('应用内镜像缺失或摘要不符，请使用完整的发行包。','Images are missing or invalid. Use a complete release bundle.'),
    normal:p('此版本支持直接更新。请退出下载模式，重启后使用「固件更新」。','This version supports direct updates. Restart in normal mode and choose Update.'),
    journal:p('无法安全核对上次写入记录。请保留记录，检查账户权限和上次使用的应用版本。','Cannot validate the previous operation. Keep its record and check account permissions and the previous app version.'),
    busy:voiceHint,
    expired:p('检查已过期，请重新检查设备。','The check expired. Inspect the device again.'),
    changed:p('设备或分区已变化，请重新检查。','The device or layout changed. Check again.'),
    verify:p('读回内容与镜像不一致。请重新检查后重试或恢复原厂。','Readback mismatch. Check again to retry or restore the factory demo.'),
    helper:p('固件工具未返回结果，请重新检查。','The firmware tool did not return a result. Check again.'),
    serial:p('USB 通信中断。重新进入下载模式检查设备，再重试或恢复。','USB connection interrupted. Re-enter download mode and check again to retry or restore.')
  };
  let status=p('进入 USB 下载模式','Enter USB download mode');
  let note=voiceBusy?voiceHint:first?p('原厂首次安装会写入四段镜像。已知旧版只覆盖当前应用分区，保留配对和键位。','First install writes four images. Migration only replaces the active application and keeps pairing and keymaps.'):
    p('用于无法启动或固件损坏。下载模式下机身黑屏，请在 Mac 查看进度。','For boot failure or damaged firmware. The display stays dark. Follow progress on the Mac.');
  if(checking){
    status=p('正在核对设备和分区','Checking device and partitions');
    note=p('读取当前镜像并核对内容，不会写入。','Reading and comparing the current image. No writes.');
  } else if(review){
    status=p('选择操作','Choose an action');
    note=p('请在两分钟内确认。下方为涉及的扇区和各镜像的 SHA-256。','Confirm within two minutes. Affected sectors and image SHA-256 hashes are shown below.');
    renderPlans();
  } else if(locked){
    status=({recheck:p('正在复核目标','Rechecking device'),write:p('正在写入','Writing firmware'),verify:p('正在逐字节校验','Verifying every byte')})[stage];
    if(Number.isInteger(fw.percent)) status+=' · '+(nativeRom?'':p('当前段 ','Current segment '))+fw.percent+'%';
    note=p('保持供电和 USB 连接，等待读回完成。','Keep USB and power connected until verification finishes.');
  } else if(verified){
    status=p('镜像读回一致','Image readback verified');
    note=(fw.reset?p('已发送重启请求。','Restart requested. '):p('请松开 G0 并按 RST 重启。','Release G0 and press RST to restart. '))+
      (fw.action==='restore'?p('请在机身核对 SCAN、RECORD 和 CHAT。','Check for SCAN, RECORD and CHAT on the device.'):
      p('请在机身按 Fn + I 核对启动与编号。下方单独显示蓝牙状态。','Press Fn + I on the ADV to check startup and ID. Bluetooth status is shown separately.'));
  } else if(error){
    status=fw.failedAt==='verify'?p('未通过读回校验','Verification failed'):fw.failedAt==='write'?p('写入未完成','Write interrupted'):p('未开始写入','No write started');
    note=failure[fw.reason]||failure.serial;
  } else if(stage==='cancelled') status=p('已取消，未写入','Cancelled without writing');
  txt('fwStatus',status);
  txt('fwNote',note);
  $('fwDevice').closest('.fwFoot').hidden=!!nativeRom&&(review||locked||checking);
  txt('fwDevice',online ? (state.verified&&state.desk?.wired?p('USB 已验证 · 蓝牙在线','USB verified · BLE online'):p('蓝牙已连接','Bluetooth connected'))+'  ·  '+state.name : p('蓝牙未连接','Bluetooth disconnected'));
  txt('fwDetail',online ? (version?'v'+version+' · '+state.firmwareBuild:p('版本未上报','Version not reported'))+
      '  ·  '+(state.voiceReady?p('语音桥已就绪','Voice ready'):p('语音桥未就绪','Voice not ready')) :
      p('首次使用时，启动后按 Fn + P 配对。语言在机身 Fn + Enter 的系统设置中修改。','After first install, press Fn + P to pair. Change language in System settings with Fn + Enter.'));
}

function renderPlans(){
  const p=phrase, plan=fw.options.find(item=>item.action===selectedAction);
  const names={install:p('首次安装','First install'),update:fwMode==='first'?p('安装更新器','Install updater'):fw.source==='app'?p('重刷当前版本','Reinstall'):p('重刷应用分区','Reflash app slot'),
    rollback:p('回退 R2','Roll back to R2'),restore:p('恢复原厂','Restore factory demo')};
  $('fwOptions').replaceChildren(...fw.options.map(item=>{
    const button=document.createElement('button');
    button.textContent=names[item.action];
    button.setAttribute('aria-pressed',item.action===selectedAction);
    button.onclick=()=>{selectedAction=item.action;renderPlans()};
    return button;
  }));
  const safe=['update','rollback'].includes(selectedAction);
  const scope=safe?p('强制覆盖 ','Overwrite ')+(fw.slot||'app0')+p('，原程序将丢失。保留配对和配置。','. Previous app lost. Pairing and settings preserved.'):
    selectedAction==='restore'?p('单个原厂镜像，覆盖配对和个人设置。','One factory image. Overwrites pairing and personal settings.'):
    p('写入引导、分区表、启动数据和应用。原厂设置可能丢失。','Replaces bootloader, partitions, boot selection and app. Factory settings may be lost.');
  txt('fwRisk',plan.target+'  ·  '+scope);
  $('fwParts').replaceChildren(...plan.parts.map(item=>{
    const line=document.createElement('div'), code=document.createElement('code');
    code.textContent=item.sha;
    line.append(item.range+'  ·  '+item.size.toLocaleString(language)+' B',code);
    return line;
  }));
  txt('fwConfirm',p('核对并继续','Review & continue'));
}
$('fwProbe').onclick=()=>{if(fwMode!=='normal'&&!$('fwProbe').disabled) send(fw.stage==='inspect'?'firmware:cancel':fwMode==='first'?'firmware:first':'firmware:inspect')};
$('fwCancel').onclick=()=>send('firmware:cancel');
$('fwConfirm').onclick=()=>{if(fwMode!=='normal'&&fw.stage==='review') send('firmware:'+selectedAction)};
prefs('zh-CN','menu');
