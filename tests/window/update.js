// Runs in the throwaway Tauri window only. Use the real page controls and
// leave progress reporting to the device owner's observer connection.
document.addEventListener('DOMContentLoaded', async () => {
  const report = step => window.__TAURI__.core.invoke('update_probe', {step});
  let at = 'ready';
  const wait = async predicate => {
    const until = Date.now()+10000;
    while (!await predicate()) {
      if (Date.now()>until) throw new Error(at);
      await new Promise(resolve=>setTimeout(resolve,55));
    }
  };
  const online = action => !$('onlineAction').disabled && $('onlineAction').dataset.action===action;
  const click = async action => {
    await wait(()=>report('focused'));
    if (!online(action)) throw new Error(action);
    $('onlineAction').click();
  };
  try {
    await wait(()=>state.verified && state.firmware==='0.4.3' && state.desk?.slot==='app0' &&
      channelState.track==='preview' && channelState.configured && usbInstallReady());
    prefs('zh-CN','menu');
    document.querySelector('nav [data-page=firmware]').click();
    await wait(()=>page==='firmware' && fwMode==='normal' && online('check'));
    const config=state.desk.config, generation=state.generation;
    at='checking';
    await click('check');
    await wait(()=>channelState.stage==='found' && online('download'));
    const {version,build,bytes}=channelState;
    at='downloading';
    await click('download');
    await wait(()=>channelState.stage==='verified' && online('review'));
    at='first review';
    await click('review');
    await wait(()=>report('cancelled'));
    await wait(()=>channelState.stage==='verified' && online('review') && !updateBusy());
    if (state.nativeApproval || channelState.url || channelState.package) throw new Error('payload');
    at='retry';
    await wait(()=>report('retry'));
    await click('review');
    for (const [step,label] of [['confirm','请在 ADV 上按回车'],['write','正在写入备用分区'],
      ['verify','正在读回校验'],['restart','等待重启并核对版本'],['complete','更新完成']]) {
      at=step;
      await wait(()=>state.update?.stage===step && $('normalStatus').textContent.includes(label));
      const u=state.update;
      if (u.version!==version || u.build!==build || u.total!==bytes-128) throw new Error('identity');
      if (step!=='complete' && (!$('fwRescue').disabled || !$('normalChoose').disabled ||
          !$('onlineAction').disabled)) throw new Error('interlock');
      if (step==='write' || step==='verify') {
        const bar=$('normalProgress');
        if (bar.hidden || bar.value!==Math.floor(u.bytes*100/u.total) || u.bytes<=0 ||
            !$('normalHint').textContent.includes(u.bytes.toLocaleString('en-US'))) throw new Error('bytes');
      }
      if (step==='restart' && state.phase==='online') throw new Error('reboot');
      if (step==='complete' && (state.generation===generation || state.firmware!==version ||
          state.firmwareBuild!==build || state.desk.slot!=='app1' || config!==state.desk.config ||
          !state.verified || state.binding!=='local' || !state.desk.wired)) throw new Error('readback');
      await report(step);
    }
  } catch (error) {
    await report('failed '+at+' '+String(error).slice(0,60)+' channel '+channelState.stage);
  }
});
