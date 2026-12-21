// Compare both canvases against the exact packet delivered in this JS turn.
// Retain only timing, route and ticket, never pixels, transcripts, or device names.
let checkedTicket = 0;
const requestedAt = new Map(), frameTimes = [];
function markPreviewRequest(ticket) {
  if (!requestedAt.has(ticket)) requestedAt.set(ticket, performance.now());
}
function checkCanvas({screen, ticket, generation}) {
  if (page!=='screen' || (!window.testDisplay && document.hidden) ||
      generation!==state.generation || ticket!==checkedTicket+1 ||
      !requestedAt.has(ticket) || !$('sourceCaption').textContent.includes(screen.route)) return;
  const elapsed = Math.round(performance.now() - requestedAt.get(ticket));
  const pixels = atob(screen.pixels);
  if (pixels.length!==240*135) return;
  for (const canvas of [$('previewLCD'), $('deviceLCD')]) {
    if (canvas.width !== 240 || canvas.height !== 135) return;
    const data = canvas.getContext('2d').getImageData(0, 0, 240, 135).data;
    for (let p=0; p<pixels.length; p++) {
      const i=p*4;
      const actual = (data[i]&224) | (data[i+1]>>3&28) | (data[i+2]>>6);
      if (actual!==pixels.charCodeAt(p) || data[i+3]!==255) return;
      if (!window.testLive) {
        const x=p%240, y=Math.floor(p/240);
        const expected = y<105 ? [255,252,31,28,227,224,3,0][Math.floor(x/30)] :
          255*((Math.floor(x/15)+Math.floor((y-105)/15))%2);
        if (actual!==expected) return;
      }
    }
  }
  frameTimes.push([screen.route, elapsed]);
  checkedTicket = ticket;
}
document.addEventListener('DOMContentLoaded', async () => {
  const report = step => window.__TAURI__.core.invoke('window_check', {step, frameTimes});
  const waitFor = predicate => new Promise((resolve, reject) => {
    const start = Date.now();
    const timer = setInterval(() => {
      if (predicate()) { clearInterval(timer); resolve(); }
      else if (Date.now() - start > 7200) { clearInterval(timer); reject(); }
    }, 55);
  });
  let hidden = 0;
  document.addEventListener('visibilitychange',()=>{if(document.hidden) hidden++});
  const frameVisible = n => () => (window.testDisplay || !document.hidden) &&
    page==='screen' && checkedTicket===n;
  let stage='startup';
  try {
    await waitFor(() => (window.testLive || state.firmware==='0.4.77') &&
      !!live4?.screen && (window.testDisplay || !document.hidden));
    await report('start');
    if (!window.testLive) {
      const about = $('aboutDialog');
      for (const english of [true,false]) {
        stage = english ? 'menu-en' : 'menu-zh';
        goPage('prefs');
        document.querySelector(english?'[data-lang=en]':'[data-lang=zh-CN]').click();
        goPage('home');
        await report(stage);
        await waitFor(() => about.open);
        if (page!=='home' || !$('aboutFirmware').textContent.includes('0.4.77')) throw new Error(stage);
        $('aboutClose').click();
        goPage('prefs');
        $('aboutOpen').click();
        if (!about.open || document.querySelectorAll('dialog[open]').length!==1) throw new Error(stage);
        $('aboutClose').click();
      }
    }
    stage='first frame';
    goPage('screen');
    await waitFor(frameVisible(1));
    const view = $('previewLCD');
    const {width, height} = view.getBoundingClientRect();
    const ratio = window.devicePixelRatio || 1;
    const rendering = getComputedStyle(view).imageRendering;
    stage = 'size '+width+'x'+height+' DPR '+ratio+' '+rendering;
    if (Math.round(width*ratio)!==480 || Math.round(height*ratio)!==270 || rendering!=='pixelated') {
      throw new Error(stage);
    }
    await report('first');
    stage='second frame';
    goPage('keys');
    await new Promise(resolve => setTimeout(resolve, 850));
    goPage('screen');
    await waitFor(frameVisible(2));
    if (!window.testDisplay) {
      stage='restore from minimize';
      const before = hidden;
      await report('minimize');
      await waitFor(() => hidden>before && frameVisible(3)());
      stage='restore from app hide';
      const priorHide = hidden;
      await report('hide');
      await waitFor(() => hidden>priorHide && frameVisible(4)());
    }
    stage='settings on reopen';
    await report(window.testDisplay?'close-simulated':'close');
    await waitFor(() => page==='prefs' && (window.testDisplay || !document.hidden));
    stage='home from the native tray after a second close';
    await report(window.testDisplay?'home-simulated':'home');
    await waitFor(() => page==='home' && (window.testDisplay || !document.hidden));
    if (!window.testLive) {
      stage='history status matches the native tray';
      goPage('voice');
      await waitFor(() => state.history?.card==='sending' &&
        /正在写入 SD 卡|Writing to the SD card/.test($('voiceLogHint').textContent));
      await report('tray');
    }
    stage='frame after reopen';
    goPage('screen');
    await waitFor(frameVisible(window.testDisplay?3:5));
    goPage('home');
    await new Promise(resolve => setTimeout(resolve, 750));
    await report(window.testDisplay?'pass-simulated':'pass');
  } catch {
    await report('failed '+stage+' hidden='+document.hidden);
  }
});
