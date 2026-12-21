"use strict";
// Adapter shared by the existing nine production pages. Intentionally no
// generic invoke(message) mapping. Only typed methods can leave the webview.
window.foveaHost = (() => {
  const invoke = window.__TAURI__.core.invoke;
  let since = 0, desired = null, checking = false, auditing = false;
  let pending = null, failure = null, channelModel = '';
  // Only the busy bit is shared with the tray. Never send an editor draft.
  const editing=()=>!!pending || changed4() || !!$('mapDialog')?.open;
  let bridgeJob=null, bridgeError=false, audioBusy=false, inspected=null;
  let codexJob=null, codexError=false, excerpts=null;
  const codexStatus=()=>{
    const a=state.agents;
    const allowed=!checking&&a?.protocol==='A1'&&a.canManage===true&&!a.error&&
      ['off','legacy','native'].includes(a.adapter)&&a.installed===(a.adapter!=='off');
    const canExcerpt=allowed&&a.adapter==='native'&&a.canExcerpt===true&&state.verified===true&&
      Number.isSafeInteger(a.revision);
    return {allowed,canExcerpt,waiting:!!codexJob,failed:codexError};
  };
  function forgetExcerpts(){
    if(excerpts){excerpts=null;$('agentLog').replaceChildren()}
  }
  function agentText(){
    const a=state.agents;
    if(page!=='agents'||document.hidden||codexJob?.action==='off'||!codexStatus().canExcerpt||!a.excerpts||!a.feed?.some(e=>e.state===4)){
      forgetExcerpts();return [];
    }
    const key=state.generation+'/'+a.revision;
    if(excerpts?.key===key)return excerpts.rows;
    const request={key,rows:[]};
    excerpts=request;
    invoke('excerpts',{action:'read',revision:a.revision}).then(rows=>{
      if(excerpts!==request||page!=='agents'||document.hidden||!state.agents?.excerpts)return;
      if(Array.isArray(rows)){request.rows=rows;drawAgents()}
    }).catch(()=>{if(excerpts===request)excerpts=null});
    return [];
  }
  async function manageCodex(action){
    const c=codexStatus();
    if(page!=='agents'||!c.allowed||c.waiting||document.hidden)return;
    const adapter=state.agents.adapter;
    const toggle=action==='on'||action==='off';
    if(toggle){
      if(!c.canExcerpt||state.agents.excerpts===(action==='on'))return;
      if(action==='off')forgetExcerpts();
    }else if(!(adapter==='off'?action==='install':action==='remove'||adapter==='legacy'&&action==='migrate'))return;
    const job={action,adapter};
    codexJob=job;codexError=false;
    drawAgents();
    const finish=(error)=>{
      if(codexJob!==job)return;
      codexJob=null;codexError=error;
      if(page==='agents')drawAgents();
    };
    try{
      const saved=toggle?await invoke('excerpts',{action,revision:state.agents.revision}):await invoke('codex',job);
      if(!saved)return finish(false);
      since=0;
      setTimeout(()=>finish(true),7000);
    }catch{finish(true)}
  }
  const downloads = () => !checking && !!channelModel;
  const downloadButtons = '#normalChoose,#onlineSource,#onlineAction';
  const configSupported = () => !checking && !updateBusy() && state.phase==='online' && state.verified===true &&
    state.binding==='local' && state.desk?.configProtocol==='F4/1';
  const configStatus = generation => pending && pending.generation===generation ? pending.status :
    failure && failure.generation===generation && failure.revision===state.desk?.revision ? failure.status : null;
  const canClearAgents = () => !checking && state.agents?.protocol==='A1' &&
    state.agents.installed===true && state.agents.feed?.length>0 && Number.isSafeInteger(state.generation);
  const audioSetup = () => {
    const v=state.voice||{},d=state.desk||{},modern=v.protocol==='V1';
    const idle=!checking&&!audioBusy&&!bridgeJob&&!updateBusy()&&
      !['speaking','draining','pairing','starting','pausing'].includes(v.stage)&&!d.recording;
    const device=inspected||v.audio||'unknown';
    const canCheck=idle&&(modern||!state.voice);
    const canChange=canCheck&&!state.voiceReady;
    const canSwitch=idle&&modern&&state.phase==='online'&&state.binding==='local'&&state.verified===true&&
      Number.isSafeInteger(state.generation)&&d.recording===0&&['ready','saved'].includes(d.sync)&&
      (state.voiceReady&&v.enabled===true&&v.stage==='ready'||
       state.voiceReady===false&&v.enabled===false&&v.capacity===true&&device==='ready'&&
       v.audio==='ready'&&['idle','paused'].includes(v.stage));
    return {device,canCheck,canChange,canSwitch,audioBusy,bridgeJob,bridgeError};
  };
  async function setup(action) {
    const a=audioSetup();
    if(!a.canCheck||action!=='check'&&(!a.canChange||
       a.device!==(action==='install'?'missingDriver':'missingChannel')))return;
    const generation=state.generation;
    audioBusy=true;renderVoice(state);
    let result;
    try { result=await invoke('audio',{action}); } catch { result='unavailable'; }
    if(state.generation===generation)inspected=result;
    audioBusy=false;renderVoice(state);
  }
  async function switchVoice(enable) {
    if(!audioSetup().canSwitch||enable===state.voiceReady)return;
    const job={enable,generation:state.generation};
    bridgeJob=job;bridgeError=false;renderVoice(state);
    function failed() {
      if(bridgeJob!==job)return;
      bridgeError=true;bridgeJob=null;renderVoice(state);
    }
    try {await invoke('bridge',job);setTimeout(failed,16000)} catch {failed()}
  }
  let pairJob=null,pairError=false;
  const pairingSupported=()=>!checking&&state.phase==='online'&&state.verified===false&&
    state.voiceReady===false&&state.voice?.pairProtocol==='B1'&&!updateBusy();
  function pairAllowed(cancel) {
    const v=state.voice||{};
    return pairingSupported()&&!pairJob&&Number.isSafeInteger(state.generation)&&state.generation>0&&
      Number.isInteger(v.pairTicket)&&v.pairTicket>0&&v.pairTicket<=0xffffffff&&
      (cancel?state.binding==='pending'&&v.stage==='pairing':state.binding==='window'&&v.stage==='idle');
  }
  async function pair(cancel){
    if(page!=='link'||document.hidden||!pairAllowed(cancel))return;
    const job={generation:state.generation,ticket:state.voice.pairTicket,cancel};
    pairJob=job;pairError=false;protect();
    const failed=()=>{
      if(pairJob!==job)return;
      pairError=true;pairJob=null;renderVoice(state);protect();since=0;
    };
    try{await invoke('pair',job);setTimeout(failed,3500)}
    catch{failed()}
  }
  const locked = '#fwProbe,#fwConfirm,#fwCancel';
  let romState=null, romPending=false;
  const recovery=()=>!checking && Number.isSafeInteger(romState?.session);
  const romConnected=()=>recovery()&&['review','recheck','write','verify'].includes(romState.stage);
  function watchRecovery(next){
    if(JSON.stringify(next)===JSON.stringify(romState))return;
    romState=next;
    romPending=false;
    if(romConnected()){
      txt('sideLink','USB ROM');
      $('linkDot').classList.add('up');
    }else if($('sideLink').textContent==='USB ROM'){
      render();
    }
    if(!recovery()){
      if(!fwInProgress())receiveFirmware({stage:'idle'});
      return;
    }
    if(['write','recheck','verify'].includes(next.stage)){
      fwMode=next.mode;
    }else if(['inspect','review'].includes(next.stage) &&
        (page!=='firmware'||fwMode!==next.mode||document.hidden)){
      requestRom('cancel');
      return;
    }
    if(next.stage==='idle'||fwMode===next.mode)receiveFirmware(next);
    else renderFirmware();
    protect();
  }
  async function requestRom(action){
    if(!recovery())return;
    const {session,stage,options,mode}=romState;
    const cancel=action==='cancel';
    if(cancel){
      if(!['inspect','review'].includes(stage))return;
    }else{
      if(romPending||document.hidden||page!=='firmware'||fwMode==='normal'||updateBusy()||fwInProgress())return;
      if(['first','inspect'].includes(action)){
        if(action!==(fwMode==='first'?'first':'inspect')||$('fwProbe').disabled||['review','inspect'].includes(stage))return;
      }else if(stage!=='review'||mode!==fwMode||fw.session!==session||selectedAction!==action||
               !options.some(o=>o.action===action))return;
    }
    romPending=true;protect();
    try{await invoke('rom',{action,session})}
    catch{
      if(romState?.session===session&&!fwInProgress()&&!cancel){
        romPending=false;
        if(stage==='review')requestRom('cancel');
        else receiveFirmware({stage:'error',reason:'helper'});
        protect();
      }
    }
  }
  const historyControls='#cardSwitch,#historySwitch,#voiceHistorySwitch,#clearLogs,#recognizerMenu button,#recognizerMenu select,#logAction';
  const hasHistory=()=>!checking&&state.history?.protocol==='H1'&&/^[0-9a-f]{16}$/.test(state.history.revision);
  function forgetHistory(){
    ++historyView.ticket;
    clearTimeout(historyView.timer);
    historyView.revision='';historyView.offset=0;
    $('historyRows').replaceChildren();$('findRecord').value='';$('historyPages').hidden=true;
  }
  async function historyRequest(msg) {
    if(!hasHistory() || document.hidden || !['records','voice'].includes(page))return;
    const revision=state.history.revision;
    const read=/^history:page:(\d+):(\d+):(.*)$/u.exec(msg);
    if(read && page==='records'){
      const ticket=Number(read[1]),offset=Number(read[2]),value=read[3];
      let rows;
      try{rows=await invoke('history',{action:'page',revision,value,offset})}catch{}
      if(!document.hidden&&revision===state.history?.revision)receiveHistory(ticket,rows,!Array.isArray(rows));
      return;
    }
    const request=/^history:(off|check|enable|clear|delete|copy|cardOn|cardOff)(?::([a-zA-Z0-9_]+))?$/.exec(msg);
    if(!request)return;
    const [,action,arg='']=request;
    if(page==='voice'&&!['off','enable'].includes(action))return;
    if(action==='clear'&&arg!==revision)return;
    if(action==='cardOn'&&(state.desk?.wifiBusy||state.desk?.privateScreen||!state.verified||!state.history.enabled||updateBusy()||
       !canStartCard(state.history.card)))return;
    if(action==='cardOff'&&!state.history.card)return;
    if(action==='enable'&&(!state.verified||!state.history.locales?.includes(arg)))return;
    if(['delete','copy'].includes(action)&&!/^[0-9a-f]{32}$/.test(arg))return;
    try{
      const ok=await invoke('history',{action,revision,value:action==='clear'?'':arg,offset:0});
      if(action==='copy')historyCopied(ok===true);
    }catch{
      if(action==='copy')historyCopied(false);
      else if(page==='records')txt('logStatus',phrase('操作未完成，请检查连接并重试。','Action failed. Check the connection and retry.'));
    }
    since=0;
  }
  let desktopRelease=null, failedCheck='';
  function renderUpdates(){
    if(page!=='prefs'&&!$('aboutDialog').open)return;
    const p=phrase, a=desktopRelease, c=channelState;
    const visible=!!a&&downloads();
    $('remoteUpdates').hidden=$('aboutUpdates').hidden=!visible;
    if(!visible)return;
    const set=(id,text)=>{if($(id).textContent!==text)txt(id,text)};
    set('updatesHeading',p('软件更新','Software updates'));
    set('aboutUpdates',p('查看软件更新','View software updates'));
    const busy=updateBusy()||fwInProgress();
    $('aboutUpdates').disabled=busy;
    const checkingNow=p('正在检查…','Checking…'),cancel=p('取消','Cancel');
    const check=p('检查更新','Check for updates'),retry=p('重试','Retry');
    const current=p('已是最新版本','Up to date');
    const newer=p('本机版本较新','Installed build is newer');
    const network=p('连接失败，请检查网络后重试。','Connection failed. Check your network and retry.');
    const version=x=>'v'+x.version+' · '+x.build;
    const mb=x=>(x.bytes/1000000).toFixed(1)+' MB';
    function row(id,action,label,note,issue=false,highlight=false){
      const button=$(id);
      button.dataset.action=action;
      set(id,label);
      if(button.disabled!==busy)button.disabled=busy;
      button.classList.toggle('primary',highlight);
      $(id+'Note').classList.toggle('issue',issue||failedCheck===id);
      set(id+'Note',failedCheck===id?p('操作未完成，请重试。','Action failed. Please retry.'):note);
    }
    const app=(...args)=>row('appUpdate',...args);
    const source='GitHub · ';
    switch(a.stage){
      case 'checking':app('desktopCancel',cancel,source+checkingNow);break;
      case 'found':app('desktopDownload',p('下载 DMG','Download DMG'),source+version(a)+' · '+mb(a),false,true);break;
      case 'downloading':app('desktopCancel',cancel,p('正在下载 ','Downloading ')+a.progress+'% · '+mb(a));break;
      case 'verified':case 'saveError':
        app('desktopSave',p('保存 DMG…','Save DMG…'),a.stage==='saveError'?
          p('保存失败，请换一个新文件名。','Could not save. Choose a new filename.'):
          p('SHA-256 校验通过。保存后打开磁盘映像安装。','SHA-256 verified. Save and open the disk image to install.'),a.stage==='saveError',true);break;
      case 'saved':app('desktopCheck',check,p('已保存。退出应用后，打开 DMG 拖入应用程序。','Saved. Quit the app, open the DMG and drag to Applications.'));break;
      case 'current':app('desktopCheck',check,source+current);break;
      case 'ahead':app('desktopCheck',check,newer+' · '+source+version(a));break;
      case 'invalid':app('desktopCheck',retry,p('没有兼容的安装包或校验失败。','No compatible download or invalid checksum.'),true);break;
      case 'rate':app('desktopCheck',retry,p('GitHub 暂时限制请求，请稍后重试。','GitHub request limit reached. Try again later.'),true);break;
      case 'network':app('desktopCheck',retry,network,true);break;
      default:app('desktopCheck',check,source+p('Mac 预览版 · Apple 芯片','Mac preview · Apple Silicon'));
    }
    const firmware=(...args)=>row('fwUpdate',...args);
    const live=state.phase==='online'&&state.verified&&state.firmware&&state.firmwareBuild;
    set('deviceBuild',live?'v'+state.firmware+' · '+state.firmwareBuild:p('未连接','Not connected'));
    const fwSource=(c.github?'GitHub':p('自定义源','Custom source'))+' · '+
      (c.track==='preview'?p('候选版','Preview'):p('发布版','Release'));
    if(!c.configured)return firmware('source',p('设置更新源…','Set source…'),p('在线检查已关闭','Online checks are off'));
    switch(c.stage){
      case 'checking':firmware('cancel',cancel,fwSource+' · '+checkingNow);break;
      case 'found':case 'verified':case 'downloading':
        firmware('manage',p('固件管理','Open firmware'),p('可用更新 ','Update available ')+version(c)+' · '+mb(c),false,true);break;
      case 'current':firmware('check',check,fwSource+' · '+current);break;
      case 'ahead':firmware('check',check,newer+' · '+fwSource+' '+version(c));break;
      case 'listed':firmware('check',check,version(c)+p(' · 下载前请连接 USB 并重新检查',' · Recheck over USB to download'));break;
      case 'network':firmware('check',retry,network,true);break;
      case 'invalid':case 'replay':case 'size':
        firmware('check',retry,p('签名、版本或文件大小异常，已停止。','Stopped. Check the signature, version or file size.'),true);break;
      default:firmware('check',check,fwSource);
    }
  }
  async function updateRequest(event){
    const button=event.currentTarget,action=button.dataset.action;
    if(page!=='prefs'||document.hidden||button.disabled||!downloads()||!desktopRelease)return;
    failedCheck='';
    if(action==='manage')return goPage('firmware');
    if(!(button.id==='appUpdate'?['desktopCheck','desktopDownload','desktopSave','desktopCancel']:
       ['check','source','cancel']).includes(action))return;
    try{await invoke('channel',{action})}catch{failedCheck=button.id;renderUpdates()}
  }
  let owner=null, serviceChoice='app', serviceJob=null, serviceFailure='';
  const serviceAvailable=()=>!checking&&owner?.protocol==='S1'&&Number.isSafeInteger(owner.ticket)&&
    owner.ticket>0&&['app','independent','external','stopped'].includes(owner.mode);
  const serviceWaiting=()=>!!serviceJob||owner?.changing===true;
  const serviceLocked=()=>!serviceAvailable()||!owner.installed||owner.mode==='external'||serviceWaiting()||
    owner.busy||updateBusy()||['inspect','review','recheck','write','verify'].includes(fw.stage);
  function observeService(next){
    if(owner?.mode!==next?.mode||owner?.ticket!==next?.ticket)serviceFailure='';
    owner=next;
    if(!serviceAvailable()||!serviceJob?.accepted)return;
    const stopping=serviceJob.action==='stop';
    if(stopping?owner.mode==='stopped':owner.mode===serviceJob.action&&owner.ticket===serviceJob.expected){
      serviceJob=null;
    }else if(owner.mode!=='stopped'&&owner.ticket!==serviceJob.ticket){
      serviceJob=null;serviceFailure='changed';
    }
  }
  function serviceView(){
    const p=phrase,ready=serviceAvailable(),mode=ready?owner.mode:'external';
    const stopped=mode==='stopped',external=mode==='external',waiting=serviceWaiting();
    const set=(node,text)=>{if(node.textContent!==text)node.textContent=text};
    const disabled=(node,off)=>{if(node.disabled!==off)node.disabled=off};
    $('serviceManager').hidden=!ready;
    $('serviceLifetime').hidden=!stopped;
    $('toService').hidden=!stopped;
    $('toVoice').hidden=stopped;
    const quit=$('quit'),explanation=quit.closest('.setting').querySelector('p');
    set($('quitTitle'),ready?'Fovea ADV':p('设备服务','Device service'));
    const hint=mode==='app'?p('退出应用后，设备服务会在当前操作结束时停止。','When you quit, the service stops after current work finishes.'):
      stopped?p('退出应用不会更改 ADV 的配对和键位。','Quitting keeps ADV pairing and keymaps.'):
      p('退出预览不会停止现有设备服务。','Quitting this preview leaves the device service running.');
    set(explanation,hint);
    disabled(quit,!!waiting||fwInProgress());
    if(!ready)return;
    const locked=!!serviceLocked();
    const separate=serviceChoice==='independent';
    set($('toService').querySelector('span'),p('设置设备服务','Set up service'));
    set($('lifetimeTitle'),p('服务运行方式','Service behavior'));
    set($('lifetimeNote'),separate?p('退出应用后继续运行。重新打开应用即可停止。','Keeps running after you quit. Reopen the app to stop it.'):
      p('关窗后继续运行，退出应用时停止。','Keeps running when you close the window. Stops when you quit.'));
    set($('serviceApp'),p('随应用','With app'));
    set($('serviceIndependent'),p('独立运行','Independent'));
    for(const id of ['serviceApp','serviceIndependent']){
      $(id).setAttribute('aria-pressed',(id==='serviceIndependent')===separate?'true':'false');
      disabled($(id),!stopped||locked);
    }
    set($('serviceTitle'),p('设备服务','Device service'));
    const starting=serviceJob?serviceJob.action!=='stop':stopped;
    const status=waiting?(starting?p('正在启动','Starting'):p('正在停止','Stopping')):
      ({stopped:p('未运行','Stopped'),independent:p('独立运行','Independent'),app:p('随应用运行','With app'),external:p('外部服务','External')})[mode];
    set($('serviceState').querySelector('span'),status);
    $('serviceState').querySelector('.dot').classList.toggle('up',!stopped);
    const button=$('serviceAction');
    button.hidden=external;
    disabled(button,locked);
    button.classList.toggle('primary',stopped);
    set(button,stopped?p('启动服务','Start service'):p('停止服务','Stop service'));
    const errors={
      occupied:p('其他程序正在使用 ADV。请先退出原应用或停止原服务。','Another process is using ADV. Quit the other app or stop its service first.'),
      unsafe:p('无法验证服务目录或文件权限，未启动服务。','Could not verify the service folder or permissions.'),
      bundle:p('请使用包含原始设备服务的完整应用包。','Use a complete, signed app bundle with its original service.'),
      busy:p('设备正在工作，请在当前操作完成后重试。','Wait for the current operation to finish and try again.'),
      launch:p('启动未完成，请检查蓝牙权限和应用包。','Could not start the service. Check Bluetooth access and the app bundle.'),
      changed:p('服务已更换，请重新确认。','The service changed. Review it again.'),
      external:p('此服务由其他程序启动，请在原程序中管理。','Use the original app to manage this service.'),
      unconfirmed:p('尚未确认服务状态，请等待重新连接。','Service status unconfirmed. Wait for reconnection.')
    };
    const error=serviceFailure?errors[serviceFailure]||errors.unconfirmed:!owner.installed?errors.bundle:'';
    const note=external?p('已连接其他应用或命令行启动的服务，请在原程序中管理。','Managed by another app or the command line. Use that program to stop it.'):
      stopped?p('连接已配对的 ADV。语音桥和听写记录需单独开启。','Connects to your paired ADV. Enable voice and history separately.'):
      mode==='independent'?p('退出应用后仍保持连接，不会添加登录项。','Keeps running after you quit. No login item is added.'):
      p('关闭窗口不会断开连接。退出应用时停止服务。','Closing the window keeps the connection. Quitting stops the service.');
    const busy=owner.busy||updateBusy()||fwInProgress();
    $('serviceNote').classList.toggle('issue',!!error);
    set($('serviceNote'),error||(busy&&!external?errors.busy:note));
    if(stopped&&state.phase==='stopped'){
      set($('guide'),p('在偏好设置中启动设备服务。连接后会自动更新电量和设备状态。','Start the device service in Settings for live battery and connection status.'));
    }
  }
  async function serviceRequest(){
    if(page!=='prefs'||document.hidden||serviceLocked())return;
    const job={action:owner.mode==='stopped'?serviceChoice:'stop',ticket:owner.ticket};
    serviceJob=job;serviceFailure='';serviceView();
    try{
      const expected=await invoke('service',{action:job.action,ticket:job.ticket});
      if(expected!==null){
        if(!Number.isSafeInteger(expected)||(job.action==='stop'?expected!==0:expected<=0))throw 'unconfirmed';
        job.expected=expected;job.accepted=true;
        setTimeout(()=>{
          if(serviceJob===job){serviceJob=null;serviceFailure='unconfirmed';serviceView();}
        },6500);
      }else serviceJob=null;
    }catch(e){
      serviceJob=null;
      if(e!=='cancelled')serviceFailure=String(e);
    }
    since=0;serviceView();
  }
  function protect() {
    const enabled = configSupported();
    const reason = updateBusy() ? phrase('正在更新固件，请稍候。','Firmware update in progress.') :
      enabled ? phrase('此功能尚未接入新版服务。','This feature is not available in this build.') : phrase('只读预览，设备设置请在使用中的版本修改。','Read-only preview. Change device settings in the active app.');
    const blocked=[!enabled&&'.configActions .primary',!hasHistory()&&historyControls,
      !codexStatus().allowed&&'#connectAgent,#migrateAgent',!codexStatus().canExcerpt&&'#excerpts'].filter(Boolean);
    for (const b of blocked.length?document.querySelectorAll(blocked.join(',')):[]) {
      if (!b.disabled) b.disabled = true;
      b.title = reason;
    }
    for(const b of document.querySelectorAll(locked)){
      const off=!recovery()||romPending||(b.id!=='fwProbe'&&fw.stage!=='review');
      if(off&&!b.disabled)b.disabled=true;
      if(!off&&b.id!=='fwProbe'&&b.disabled)b.disabled=false;
      b.title=recovery()?'':reason;
    }
    for (const b of document.querySelectorAll(downloadButtons)) {
      if (!downloads() && !b.disabled) b.disabled = true;
      b.title = downloads() ? '' : reason;
    }
    const clear=$('clearEvents');
    if (!canClearAgents() && !clear.disabled) clear.disabled=true;
    clear.title=canClearAgents()?'':reason;
    const action=$('pairAction'),pairable=pairingSupported();
    const allow=pairAllowed(state.voice?.stage==='pairing');
    if(action.disabled===allow)action.disabled=!allow;
    action.title=pairable?'':reason;
    if(pairError&&pairable){
      const warning=phrase('未确认请求。请查看 ADV，按 Esc 取消后再试。','Request not confirmed. Check the ADV and press Esc before retrying.');
      if($('pairHint').textContent!==warning)txt('pairHint',warning);
    }
    const label = document.querySelector('#side .navLabel');
    const romPage=recovery()&&page==='firmware'&&fwMode!=='normal';
    const servicePage=page==='prefs'&&serviceAvailable();
    const text = romPage ? 'Cardputer ADV · USB ROM' : updateBusy() ? phrase('Cardputer ADV · 更新中','Cardputer ADV · Updating') :
      servicePage||enabled||pairable ? 'Cardputer ADV' : phrase('Cardputer ADV · 只读','Cardputer ADV · Read only');
    if (label.textContent !== text) label.textContent = text;
    label.title = servicePage ? '' : romPage ? phrase('写入前需在 Mac 确认','Mac confirmation required before writing') :
      pairable ? phrase('等待完成语音匹配','Waiting for voice pairing') : enabled ? phrase('支持保存设备配置','Device settings can be saved') : reason;
    serviceView();
    if(hasHistory()){
      for(const b of [$('historySwitch'),$('voiceHistorySwitch'),$('logAction')]){
        if(b.title)b.title='';
      }
      if($('clearLogs').disabled)$('clearLogs').disabled=false;
    }else if (state.history?.count) {
      document.querySelector('#records .historyFilters').hidden = true;
      $('historyEmpty').hidden = true;
      const notice = phrase('只读预览不读取听写正文。','This preview does not read transcripts.');
      if ($('logStatus').textContent !== notice) txt('logStatus',notice);
    }
  }

  function remember() {
    try { localStorage.setItem('preview.preferences', JSON.stringify([language,closeMode])); } catch {}
    invoke('preferences',{english:language==='en',background:closeMode==='background'});
  }
  function reconcile(data) {
    if(data.generation!==state.generation||data.voice?.pairTicket!==state.voice?.pairTicket||
      data.binding!==state.binding||data.voice?.stage!==state.voice?.stage) {
      pairError=false;pairJob=null;
    }
    if(!data.agents?.excerpts||!data.agents?.canExcerpt||data.generation!==state.generation)forgetExcerpts();
    if(codexJob&&['on','off'].includes(codexJob.action)&&
        (data.agents?.excerpts===(codexJob.action==='on')||!data.agents?.canExcerpt))codexJob=null;
    if(data.agents?.adapter!==state.agents?.adapter || !data.agents?.canManage){
      codexError=!!codexJob&&data.agents?.adapter!==(codexJob.action==='remove'?'off':'native');
      codexJob=null;
    }
    if(data.history?.protocol!==state.history?.protocol){
      forgetHistory();
      historyView.menu='';
      $('logAction').disabled=false;
    }
    if(data.generation!==state.generation || data.voice?.audio!==state.voice?.audio){
      inspected=null;
      bridgeError=false;
    }
    if(bridgeJob && data.phase==='online'&&data.generation!==bridgeJob.generation){
      bridgeError=data.voiceReady!==bridgeJob.enable;
      bridgeJob=null;
    }
    if (failure && (failure.generation!==data.generation || failure.revision!==data.desk?.revision)) failure=null;
    if (!pending) return;
    if (pending.generation!==data.generation || data.phase!=='online') {pending=null;return}
    const d=data.desk;
    if (!pending.accepted) return;
    // Let the service's observed config, never the command reply, replace a draft.
    if (d?.config && pending.accepted==='ready' && d.sync==='ready') {
      syncDraft4(d,true);
      pending=null;
    } else if (d?.config && pending.accepted==='saved' && d.sync==='saved' &&
               d.revision===pending.revision+1) {
      pending=null;
    } else if (Date.now()>=pending.until) {
      failure={generation:data.generation,revision:d?.revision,status:'unknown'};
      pending=null;
    }
  }
  async function configure(args) {
    const generation = args.generation, revision = state.desk?.revision;
    if (pending || !configSupported() || generation!==state.generation) return;
    failure=null;
    const job={generation,revision,status:args.draft?'saving':'reading'};
    pending=job;
    drawActions4(live4);
    let status;
    try { status=await invoke('configure',args); }
    catch(e) { status=typeof e==='string' ? e : 'unknown'; }
    if (pending!==job || generation!==state.generation) return;
    if (status===(args.draft?'saved':'ready')) {
      job.accepted=status;
      job.until=Date.now()+2500;
      if (args.draft) reconcile(state);
    } else {
      pending=null;
      const known=['busy','storage','invalid','conflict','mtu','mismatch','unknown','unavailable'];
      failure={generation,revision,status:known.includes(status)?status:'unknown'};
    }
    since=0;
    if (['keys','voice','screen','link'].includes(page)) drawActions4(live4);
  }
  function send(msg) {
    if (checking) return;
    const rom=/^firmware:(first|inspect|cancel|install|update|rollback|restore)$/.exec(msg);
    if(rom)return requestRom(rom[1]);
    if(msg==='voice:bind'||msg==='voice:cancel')return pair(msg==='voice:cancel');
    if(['agents:excerpts','agents:private'].includes(msg))return manageCodex(msg==='agents:excerpts'?'on':'off');
    if(/^agents:(install|migrate|remove)$/.test(msg))return manageCodex(msg.slice(7));
    if(msg.startsWith('history:'))return historyRequest(msg);
    if(page==='voice'&&/^audio:(check|install|create)$/.test(msg))return setup(msg.slice(6));
    if(page==='voice'&&['voice:start','voice:pause'].includes(msg))return switchVoice(msg==='voice:start');
    const update=/^update:(cancel|source|choose|check|download|export|review)$/.exec(msg);
    if (update && downloads() && (update[1]==='cancel' ||
        page==='firmware' && fwMode==='normal' && !updateBusy() &&
        (update[1]!=='review' || usbInstallReady() && channelState.stage==='verified'))) {
      return invoke('channel',{action:update[1]}).catch(()=>{since=0});
    }
    if (msg==='agents:clear' && canClearAgents()) {
      return invoke('clear_agents',{generation:state.generation}).catch(()=>{since=0});
    }
    if (msg==='desk:read' && configSupported()) return configure({generation:state.generation});
    if (msg==='refresh'||msg==='desk:read') {since=0;return}
    const save=/^desk:save:(\d+):([A-Za-z0-9+/]{619}=)$/.exec(msg);
    if (save && configSupported() && +save[1]===owner4 && base4===state.desk.config &&
        save[2]===toB64(draft4) && changed4()) return configure({generation:owner4,base:base4,draft:save[2]});
    if ($('aboutDialog').open && ['project:mac','project:firmware','project:credits'].includes(msg)) {
      invoke('control',{action:msg});return;
    }
    if (msg==='settings'||msg==='quit') {invoke('control',{action:msg});return}
    if (/^(lang:(en|zh-CN)|mode:(menu|background))$/.test(msg)) {remember();return}
    if (msg==='screen:off') {
      if (!desired) return;
      desired=null;
      // Hidden WebViews can throttle the next poll. Release the observer now.
      return invoke('observe',{since,screen:null,editing:editing()}).catch(()=>{since=0});
    }
    const match=/^screen:(\d+):(\d+)$/.exec(msg);
    if (match) desired = [Number(match[1]),Number(match[2])];
  }
  function drag(event) {
    if (event.button!==0 || checking || document.querySelector('dialog[open]')) return;
    const node=event.target;
    if(node.closest('button,input,select,a,textarea,[role=button],[contenteditable]'))return;
    const side=$('side').getBoundingClientRect();
    if(!node.closest('#header') && !(event.clientX<side.right && event.clientY<document.querySelector('#side .navLabel').getBoundingClientRect().top))return;
    if(event.clientY<31 && event.clientX<82)return;
    event.preventDefault();
    invoke('control',{action:'drag'});
  }
  async function verify() {
    auditing=true;
    const report={};
    try {
      report.matching = $('percent').textContent === state.battery+'%' &&
        $('name').textContent===state.name && $('toFirmware').textContent.includes(state.firmware) &&
        $('sideLink').textContent===(state.desk.wired?'USB + BLE':'BLE') && toB64(draft4)===state.desk.config;
      report.facts=$('homeFacts').children.length;
      report.pages=0;
      for(const id of Object.keys(title)) {
        goPage(id);
        if(!$(id).hidden && $('heading').textContent===t(title[id]))report.pages++;
      }
      report.keys=$('board').children.length;
      report.agentView=$('agentLog').querySelectorAll('.event4').length===(state.agents?.feed?.length||0);
      const before=draft4[1];
      goPage('voice');change4(()=>draft4[1]=1-before);
      report.draft=page==='voice' && draft4[1]!==before && state.desk.config===base4;
      prefs('en','menu');goPage('home');protect();
      report.english=document.documentElement.lang==='en' && $('heading').textContent!=='设备概览';
      report.readOnly=[...document.querySelectorAll(locked+','+historyControls+',#serviceAction,#serviceApp,#serviceIndependent,#pairAction,#connectAgent,#migrateAgent,#excerpts,#voiceAction,#driver,#recheck,#clearEvents,.configActions .primary,'+downloadButtons)].every(b=>b.disabled);
    } finally { await invoke('audit',{report}); }
  }
  async function poll() {
    try {
      const screen = page==='screen'&&!document.hidden&&!updateBusy() ? desired : null;
      const result=await invoke('observe',{since:pending?.accepted?0:since,screen,editing:editing()});
      checking=result.audit;
      observeService(checking?null:result.service||null);
      watchRecovery(checking?null:result.recovery||null);
      desktopRelease=checking?null:result.desktopChannel||null;
      const key=result.channel&&!checking?JSON.stringify(result.channel):'';
      if (key!==channelModel) {
        channelModel=key;
        receiveChannel(key?result.channel:{stage:'idle',configured:false,track:'tested'});
      }
      if(result.snapshot) {
        reconcile(result.snapshot);
        receive(result.snapshot);
        since=result.revision;
      }
      serviceView();
      renderUpdates();
      if(result.frame)screenPreview.display(result.frame);
      if(checking && state.desk?.config && !auditing) await verify();
    } catch {
      since=0;
      pending=null;
      channelModel='';
      observeService(null);
      if(!auditing) receive({phase:'stopped'});
    } finally {
      if(!auditing)setTimeout(poll,desired?85:300);
    }
  }
  document.addEventListener('DOMContentLoaded',()=>{
    document.addEventListener('mousedown',drag);
    $('appUpdate').onclick=$('fwUpdate').onclick=updateRequest;
    $('aboutUpdates').onclick=()=>{
      if(!$('aboutDialog').open||updateBusy()||fwInProgress())return;
      $('aboutDialog').close();
      if(page!=='prefs')goPage('prefs');
      $('remoteUpdates').scrollIntoView({block:'nearest'});
      $('appUpdate').focus({preventScroll:true});
    };
    $('serviceAction').onclick=serviceRequest;
    for(const [id,choice] of [['serviceApp','app'],['serviceIndependent','independent']]){
      $(id).onclick=()=>{
        if(page==='prefs'&&!serviceLocked()&&owner.mode==='stopped'){
          serviceChoice=choice;serviceFailure='';serviceView();
        }
      };
    }
    document.addEventListener('visibilitychange',()=>{
      if(document.hidden){forgetHistory();forgetExcerpts();requestRom('cancel')}
      else if(page==='agents')drawAgents();
      else if(page==='records'&&hasHistory()){historyView.revision='';renderHistory(state)}
    });
    try {
      const [lang,mode]=JSON.parse(localStorage.getItem('preview.preferences')||'[]');
      if(['zh-CN','en'].includes(lang)&&['menu','background'].includes(mode)){
        prefs(lang,mode);
        invoke('preferences',{english:lang==='en',background:mode==='background'});
      }
    } catch {}
    new MutationObserver(protect).observe($('window'),{childList:true,subtree:true,attributes:true,attributeFilter:['disabled']});
    protect();
    poll();
  });
  function drive(job) {
    if(checking || page!=='link' || document.hidden || !state.desk?.drive || job.generation!==state.generation)
      return Promise.reject('unavailable');
    return invoke('drive',{job});
  }
  const transfer=cancel=>invoke('drive_transfer',{cancel:!!cancel});
  return Object.freeze({send,drive,transfer,renderUpdates,configStatus,configSupported,downloads,recovery,romConnected,audioSetup,codexStatus,agentText,forgetExcerpts});
})();
