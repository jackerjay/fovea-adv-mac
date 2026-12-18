"use strict";

// Use only service telemetry. The device owns the hotkey, capture and dictation mode.
function shortcutStatus(s) {
  if(s.phase!=='online'||!s.verified||s.binding!=='local')return '';
  switch(s.desk?.shortcutRoute) {
    case 'USB':return phrase('激活键通过 USB 发送','Shortcut via USB');
    case 'BLE':return phrase('激活键通过蓝牙发送','Shortcut via Bluetooth');
    case 'audioOnly':return phrase('仅音频，不发送激活键','Audio only, no shortcut');
    case 'checking':return phrase('正在核对激活键路径','Checking shortcut route');
    case 'unavailable':return s.desk.keyboard==='USB'&&s.desk.wired===false
      ?phrase('USB 未通过同机验证，请切回蓝牙键盘或重新连接 USB','USB is unverified. Switch to the Bluetooth keyboard or reconnect USB')
      :phrase('激活键不可用，请检查键盘连接','Shortcut unavailable. Check the keyboard connection');
    default:return '';
  }
}
function bridgeFailure(s) {
  if(s.phase!=='online'||s.voiceReady||s.voice?.protocol!=='V1'||s.voice.audio!=='ready')return '';
  switch(s.voice.error) {
    case 'output':return phrase('无法启动音频输出。请检查 ADV 2ch，再启用语音。','Audio output could not start. Check ADV 2ch and enable voice again.');
    case 'stream':return phrase('音频输出已中断。请核对听写状态，再启用语音。','Audio output stopped. Check dictation and enable voice again.');
    case 'mtu':return phrase('蓝牙数据包太小。请重新连接 ADV，语音需要至少 99 B 的 MTU。','Reconnect the ADV. Voice requires a Bluetooth MTU of at least 99 B.');
    default:return '';
  }
}
function renderVoice(s) {
  const say = phrase;
  const v = s.voice || {}, stage = v.stage || 'idle', stats=v.stats || {};
  const online = s.phase === 'online', owns = ['ready','speaking','draining'].includes(stage);
  const working = ['starting','pausing','pairing'].includes(stage);
  const external = online && s.voiceReady && !owns && !working;
  const active = ['speaking','draining','pausing'].includes(stage);
  const setup = window.foveaHost?.audioSetup();
  const audio = setup?.device || v.audio || 'unknown';
  const missing = audio === 'missingDriver', create = audio === 'missingChannel';
  const local = s.binding === 'local';
  const ready = online && s.voiceReady && owns;
  const route = shortcutStatus(s), failure = bridgeFailure(s);
  const blocked = route && ['unavailable','checking'].includes(s.desk.shortcutRoute);
  const indicator = $('voiceDot');
  indicator.hidden = !ready || !!blocked;
  indicator.classList.toggle('up',ready);
  $('bridgeDot').classList.toggle('up',ready);
  $('bridgeDot').classList.toggle('active',active);

  txt('voiceTitle', stage==='speaking' ? say('正在收音','Receiving audio') :
      stage==='draining' ? say('正在播放尾音','Finishing audio') :
      ready && blocked ? say('检查激活键','Check the shortcut') :
      ready && s.desk?.shortcutRoute==='audioOnly' ? say('按住传输音频','Hold to stream audio') :
      ready ? say('按住说话，松开结束','Hold to talk, release to finish') :
      say('设置语音输入','Set up voice input'));
  txt('voiceHint', ready && route ? route : ready ? say('使用机身的语音键。默认是顶边的 G0。','Use the voice key on the ADV. The default is G0 on the top edge.') :
      say('可以稍后设置，键盘能独立使用。','You can use the keyboard without setting up voice.'));
  const errors = {
    audio:say('请先完成下方的麦克风设置。','Finish microphone setup below.'),
    busy:say('有其他语音桥正在使用设备。请先退出原语音桥。','Another bridge is using this device. Stop that bridge first.'),
    binding:say('请先核对本机匹配编号。','Check the pairing ID on this Mac.'),
    authentication:say('验证失败。请核对匹配编号与设备连接。','Authentication failed. Check the pairing ID and connection.'),
    window:say('先按 Fn + P 开启匹配，再刷新连接。','Press Fn + P to open pairing, then refresh.'),
    pairFailed:say('匹配未完成或已超时。请在机身核对匹配状态。','Pairing was interrupted or timed out. Check the ADV.'),
    mtu:say('蓝牙数据包太小，语音需要至少 99 B 的 MTU。','Voice requires a Bluetooth MTU of at least 99 B.'),
    session:say('设备会话已失效，请重新启用语音。','The session expired. Enable voice again.'),
    output:say('无法打开 BlackHole 2ch。检查双声道配置，必要时重新打开应用。','Cannot open BlackHole 2ch. Check the stereo format and reopen the app if needed.'),
    stream:say('音频输出或蓝牙传输中断。核对听写状态，再重新启用语音。','Audio or Bluetooth stopped. Check dictation before enabling voice again.'),
    disconnected:say('连接已断开。请检查 ADV 的蓝牙状态。','Disconnected. Check Bluetooth on the ADV.')
  };
  const message = failure || errors[v.error];
  const stages = {
    idle:say('语音未启用','Voice is off'), starting:say('正在验证连接','Verifying connection'),
    ready:say('语音桥已就绪','Voice bridge ready'), speaking:say('正在传输语音','Streaming voice'),
    draining:say('正在收尾','Finishing'), pausing:say('收尾后暂停','Pausing after audio'),
    paused:say('语音已暂停','Voice paused'), pairing:say('等待机身确认','Confirm on ADV'),
    paired:say('语音匹配成功','Voice paired'), reconnecting:say('等待设备重连','Waiting to reconnect'),
    error:say('语音未就绪','Voice unavailable')
  };
  const label = external ? say('其他语音桥已就绪','Another bridge is ready') :
      !online && stage!=='reconnecting' ? say('等待 ADV 连接','Waiting for ADV') : stages[stage];
  txt('bridgeState', label);
  const hint = !s.voice ? say('请打开新版设备服务。','Open the updated device service.') :
      external ? errors.busy :
      stage==='reconnecting' ? say('同一设备重新连接后会恢复语音。','Voice will resume on the same ADV.') :
      !online ? say('连接键盘后即可核对语音匹配编号。','Connect the keyboard to check its pairing ID.') :
      message || (stage==='pausing' ? say('请松开语音键。尾音确认后会停止。','Release the voice key. Audio will finish before pausing.') :
      stage==='pairing' ? say('请在「连接与匹配」核对编号。','Check the ID under Connections.') :
      !local ? say('打开「连接与匹配」，在 ADV 上确认匹配编号。','Open Connections and confirm the pairing ID on your ADV.') :
      ready && s.desk?.shortcutRoute==='audioOnly' ? say('在听写应用中选择 ADV 2ch，并在应用中控制听写。','Select ADV 2ch and control dictation in the dictation app.') :
      ready && blocked ? say('语音桥已连接，激活键路径尚未就绪。','The bridge is connected. The shortcut route is not ready.') :
      ready ? say('在听写应用中选择 ADV 2ch。听写开关由 ADV 的快捷键控制。','Select ADV 2ch in your dictation app. The ADV controls the shortcut.') :
      audio!=='ready' ? errors.audio :
      say('启用后，只有使用机身语音键时才传输音频。','Once enabled, audio is sent only when you use the ADV voice key.'));
  txt('bridgeHint',hint);
  if (active || (online && stage==='error')) txt('guide',label+' · '+hint);

  const action = $('voiceAction');
  const needsLink = !online || !local || stage==='pairing';
  action.disabled = (!s.voice || external || (working && stage!=='pairing') ||
      (!owns && !needsLink && (audio!=='ready' || s.mtu<99)));
  txt('voiceAction', owns ? say('暂停语音','Pause voice') :
    stage==='reconnecting' ? say('取消恢复','Cancel resume') :
    needsLink ? t('连接与匹配') : stage==='paused' ? say('恢复语音','Resume voice') : say('启用语音','Enable voice'));
  action.onclick=()=>{
    if(stage==='reconnecting' || owns) send('voice:pause');
    else if(needsLink) document.querySelector('nav [data-page="link"]').click();
    else send('voice:start');
  };
  txt('audioHint', {
    ready:say('ADV 2ch 只接入 BlackHole 2ch，其他音源写入同一通道时会混音。','ADV 2ch uses only BlackHole 2ch. Other sources writing to it will mix in.'),
    missingDriver:say('从官网安装 BlackHole 2ch。按系统提示完成安装或重启，再回来检测。','Install BlackHole 2ch from the official site. Follow the installer, restart if prompted, then check again.'),
    missingChannel:say('BlackHole 2ch 已安装。创建 ADV 2ch 后，听写应用可按这个名称选择麦克风。','BlackHole 2ch is installed. Create ADV 2ch to select it by name in your dictation app.'),
    conflict:say('名称、设备标识或成员冲突。已保留现有设备，请检查音频 MIDI 设置。','Device names, IDs or members conflict. Existing devices are unchanged. Check Audio MIDI Setup.'),
    unavailable:say('无法核对音频设备。请检查 Core Audio 和应用组件。','Cannot verify devices. Check Core Audio and the app installation.'),
    unknown:say('正在检测本机音频设备。','Checking audio devices.')
  }[audio]);
  $('channelName').hidden=audio!=='ready';
  $('driver').hidden=!missing && !create;
  $('driver').disabled=active || working;
  $('recheck').disabled=active;
  txt('driver',missing ? say('安装 BlackHole 2ch ↗','Install BlackHole 2ch ↗') : say('创建 ADV 2ch','Create ADV 2ch'));
  $('driver').onclick=()=>send(missing?'audio:install':'audio:create');
  if(setup){
    action.disabled=!setup.canSwitch&&!(online&&v.pairProtocol==='B1'&&needsLink);
    $('driver').disabled=!setup.canChange;
    $('recheck').disabled=!setup.canCheck;
    if(setup.audioBusy)txt('audioHint',say('正在核对音频设备…','Checking audio devices…'));
    else if(audio==='unknown')txt('audioHint',say('点「重新检测」检查 BlackHole 2ch 和 ADV 2ch。','Check again to inspect BlackHole 2ch and ADV 2ch.'));
    if(setup.bridgeJob)txt('bridgeState',setup.bridgeJob.enable?say('正在启用语音桥','Starting voice bridge'):say('正在暂停语音桥','Pausing voice bridge'));
    if(setup.bridgeError&&!failure)txt('bridgeHint',say('未确认切换结果，请核对设备和语音桥状态。','Change not confirmed. Check the device and bridge status.'));
    if(updateBusy()){
      txt('voiceTitle',say('正在更新固件','Updating firmware'));
      txt('voiceHint',say('请等待固件更新完成后再使用语音。','Wait for the update to finish before dictating.'));
    }
  }
  txt('shortcutHint',say('在 ADV 按 Fn + G。Typeless 先后点按两次，普通模式保持按下。使用快捷键时请切到蓝牙键盘。','Press Fn + G on the ADV. Typeless uses two taps. Hold mode keeps the shortcut pressed. Use Bluetooth keyboard output for shortcuts.'));
  txt('audioPrivacy',say('音频仅在内存中处理。不会读取其他应用的历史或更改系统默认输入输出。','Audio stays in memory. Fovea ADV does not read other apps’ history or change system audio defaults.'));
  $('audioStats').hidden=!stats.rate;
  if(stats.rate){
    const cells = [[say('采样率','Output rate'),stats.rate/1000+' kHz'],[say('已收尾','Drained'),stats.completed],
      [say('取消','Canceled'),stats.aborted],[say('传输失败','Failed'),stats.failed],
      [say('补帧','Concealed frames'),stats.lost],[say('丢弃帧','Dropped frames'),stats.discarded]];
    $('metrics').replaceChildren(...cells.map(([name,value])=>{
      const el=document.createElement('span'),n=document.createElement('b');
      n.textContent=String(value);el.append(name,n);return el;
    }));
    txt('ackHint',say('收尾计数只统计已发出的尾音回执，识别结果请查看听写应用。','Drained counts tail acknowledgments. Check the dictation app for transcription results.'));
  }
  const pairing=stage==='pairing';
  $('pairRow').classList.toggle('hasPairId',!!(pairing&&v.pairTag&&v.pairProtocol==='B1'));
  $('pairRow').hidden=!online || !s.voice;
  const pair = $('pairAction');
  pair.disabled=!pairing && (s.binding!=='window' || owns || working || external);
  txt('pairTitle',pairing && v.pairTag ? v.pairTag+' · '+v.remaining+' s' :
      local ? say('已匹配这台 Mac','Paired with this Mac') : say('匹配语音','Pair voice'));
  txt('pairHint',pairing ? say('核对 ADV 上的编号，一致时单独按 Enter。以机身倒计时为准，按 Esc 取消。','Compare the ID on the ADV and press Enter if it matches. The device timer applies. Press Esc to cancel.') :
      message || (local ? say('无需重复匹配。请前往「语音输入」管理语音桥。','Open Voice input to manage the bridge.') :
      s.binding==='window' ? say('机身已打开匹配窗口。发起匹配后核对两端编号。','The ADV is accepting pairing. Start pairing, then compare both IDs.') :
      say('请在 ADV 按 Fn + P 打开匹配窗口。若要放弃机身待确认的请求，请按 Esc。','Press Fn + P on the ADV to open pairing. Press Esc to dismiss a pending request.')));
  txt('pairAction',pairing ? say('停止等待','Stop waiting') : say('发起匹配','Pair voice'));
  if(v.pairProtocol==='B1'){
    if(pairing&&v.pairTag){
      txt('pairTitle',say('核对编号 ','Compare IDs ')+v.pairTag);
      txt('pairHint',say('编号一致时，在倒计时内单按 Enter。停止等待后，仍需在 ADV 按 Esc 取消。','If the IDs match, press Enter before the timer expires. To cancel, press Esc on the ADV even if you stopped waiting here.'));
    }
    else if(stage==='starting')txt('pairHint',say('正在等待 ADV 显示匹配编号…','Waiting for the ADV to display its pairing ID…'));
    else if(s.binding==='pending')txt('pairHint',say('请在 ADV 按 Esc 取消待处理请求，再按 Fn + P 重新匹配。','Press Esc on the ADV to dismiss the pending request, then Fn + P to pair again.'));
    else if(s.binding==='window')txt('pairHint',say('先点「发起匹配」，再核对两端的 M 编号。机身确认后会替换原有语音匹配。','Select Pair voice and compare the M IDs. Confirming on the ADV replaces any previous voice pairing.'));
  }
  pair.onclick=()=>send(pairing?'voice:cancel':'voice:bind');
}
