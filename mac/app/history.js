// Only the visible history page requests text. Status notifications carry metadata only.
const historyView={locale:'', menu:'', revision:'', offset:0, ticket:0, timer:0, toast:0};
const historyLocales={zh_CN:'简体中文',zh_TW:'繁體中文',en_US:'English (US)',en_GB:'English (UK)'};
function enableHistory(){
  if(historyView.locale)send('history:enable:'+historyView.locale);
}
function historyCopied(ok){
  if(page!=='records')return;
  clearTimeout(historyView.toast);
  txt('logStatus',ok?t('已复制文字'):phrase('复制失败','Copy failed'));
  historyView.toast=setTimeout(()=>{historyView.toast=0;renderHistory(state)},1600);
}
function emptyHistory(title,detail,label='',action=null,primary=false){
  $('historyRows').replaceChildren();
  $('historyPages').hidden=true;
  $('historyEmpty').hidden=false;
  txt('logTitle',title);txt('logDetail',detail);
  const button=$('logAction');
  button.hidden=!label;button.textContent=label;button.onclick=action;
  button.classList.toggle('primary',primary);
}
function requestHistory(offset=0){
  if(page!=='records'||!state.history?.count)return;
  historyView.offset=offset;
  send('history:page:'+(++historyView.ticket)+':'+offset+':'+$('findRecord').value.trim());
}
function receiveHistory(ticket,rows,failed){
  if(page!=='records'||ticket!==historyView.ticket)return;
  const v=historyView;
  if(failed){
    emptyHistory(phrase('无法读取记录','Unable to read history'),'',t('重新检测'),()=>requestHistory(v.offset));
    return;
  }
  if(!rows.length){
    if(v.offset){requestHistory(v.offset-20);return}
    emptyHistory(t('没有找到相关记录'),t('换个关键词，或清除搜索条件。'),t('清除搜索'),()=>{
      $('findRecord').value='';requestHistory();
    });
    return;
  }
  $('historyEmpty').hidden=true;
  $('historyRows').replaceChildren(...rows.slice(0,20).map(row=>{
    const entry=node4('article','logEntry'),body=node4('div','grow');
    const mode=row.mode===1?'Typeless':row.mode===0?phrase('普通长按','Hold'):'';
    const date=new Date(row.time*1000).toLocaleString(language,{dateStyle:'medium',timeStyle:'medium',hour12:false});
    const duration=(row.duration/1000).toLocaleString(language,{maximumFractionDigits:1})+' '+t('秒');
    const meta=node4('div','logMeta'),buttons=node4('div','logAction');
    meta.append(node4('time','',date),node4('span','',[mode,duration].filter(Boolean).join(' · ')),
      node4('span','deviceSource',row.device),node4('span','',phrase('本地转写','On-device')+' · '+(historyLocales[row.locale]||row.locale)));
    body.append(node4('p','textBody',row.text),meta);
    buttons.append(mapIcon4(icon('copy'),t('复制文字'),()=>send('history:copy:'+row.id)),
      mapIcon4(icon('trash'),t('删除此条记录'),()=>send('history:delete:'+row.id)));
    entry.append(body,buttons);return entry;
  }));
  $('historyPages').hidden=!v.offset&&rows.length<=20;
  $('logBack').disabled=!v.offset;$('logNext').disabled=rows.length<=20;
  txt('logBack',phrase('上一页','Previous'));txt('logNext',phrase('下一页','Next'));
  txt('logPage',String(v.offset/20+1));
}
$('logBack').onclick=()=>{requestHistory(historyView.offset-20);$('page').scrollTop=0};
$('logNext').onclick=()=>{requestHistory(historyView.offset+20);$('page').scrollTop=0};
$('findRecord').oninput=()=>{
  ++historyView.ticket;
  clearTimeout(historyView.timer);
  historyView.timer=setTimeout(()=>requestHistory(),150);
};
$('clearLogs').onclick=()=>send('history:clear:'+state.history.revision);

const cardActive=['checking','ready','sending','saved'];
const cardStopped=['missing','readOnly','changed','full','failed','busy','interrupted'];
const canStartCard=card=>card==='off'||cardStopped.includes(card);
function voiceHistoryHint(h,description){
  if(h.protocol!=='H1'||!h.enabled)return description;
  let status;
  switch(h.card){
    case 'checking':status=phrase('正在检查 SD 卡。','Checking the SD card.');break;
    case 'ready':status=phrase('新听写将同时保存到 SD 卡。','New transcripts will also be saved to the SD card.');break;
    case 'sending':status=phrase('正在写入 SD 卡。','Writing to the SD card.');break;
    case 'saved':status=phrase('最近的 SD 卡副本已校验。','Latest SD card copy verified.');break;
    default:status=cardStopped.includes(h.card)?phrase('SD 卡复制已停止。','SD card copies stopped.'):'';
  }
  return status?phrase('Mac 保存文字和听写信息。','Mac saves text and dictation details. ')+status:description;
}
function renderCard(h,s){
  const row=$('cardRow'), button=$('cardSwitch'), card=h.card;
  row.hidden=h.protocol!=='H1'||!card;
  if(row.hidden){button.disabled=true;button.onclick=null;return}
  const title=phrase('同时保存到 ADV 的 SD 卡','Save a copy on the ADV SD card');
  const running=!!h.enabled&&cardActive.includes(card);
  const allowed=canStartCard(card);
  const notes={
    unsupported:s.verified?phrase('需要支持 SD 卡副本的 ADV 固件。','Requires ADV firmware with SD card support.'):
      phrase('连接并验证 ADV 后可查看 SD 卡支持情况。','Connect and verify your ADV to check SD card support.'),
    cable:phrase('用 USB 连接并验证 ADV 后可开启。','Connect and verify your ADV over USB to enable copies.'),
    off:phrase('开启后只复制新听写的最终文字。文件不加密。','Only new transcripts are copied. Files are unencrypted.'),
    checking:phrase('正在检查 SD 卡能否写入…','Checking whether the SD card is writable…'),
    ready:phrase('仅复制新听写。断开 USB 或换卡后需重新开启。','New transcripts only. Enable again after disconnecting USB or changing cards.'),
    sending:phrase('已保存到 Mac，正在写入 SD 卡…','Saved on this Mac. Copying to the SD card…'),
    saved:phrase('副本已校验，保存在 SD 卡的 FOVEA 文件夹。','Copy verified and saved in the FOVEA folder on your SD card.'),
    missing:phrase('无法读取 SD 卡。请确认已插入可用的 FAT 卡，再开启。','Cannot read the card. Insert a supported FAT card and enable again.'),
    changed:phrase('SD 卡已更换，复制已停止。请确认新卡后重新开启。','Card changed. Check the new card and enable copies again.'),
    readOnly:phrase('SD 卡不可写。请换用可写的卡后重新开启。','The card is read-only. Insert a writable card and enable again.'),
    full:phrase('SD 卡空间不足。请清理空间后重新开启。','Card full. Free up space and enable copies again.'),
    failed:phrase('未能确认写入，请检查卡片后重新开启。','Could not verify the copy. Check the card and enable again.'),
    busy:phrase('设备繁忙，已停止复制。请在空闲时重新开启。','ADV busy. Copies stopped. Enable again when idle.'),
    interrupted:phrase('复制中断，请检查卡片后重新开启。','Copy interrupted. Check the card and enable again.')
  };
  txt('cardTitle',title);
  txt('cardHint',allowed&&!h.enabled?phrase('先开启 Mac 听写记录。','Enable history on this Mac first.'):notes[card]||notes.unsupported);
  $('cardIcon').classList.toggle('enabled',running&&card!=='checking');
  button.disabled=!running&&(!allowed||!h.enabled||!s.verified||s.desk?.wifiBusy||s.desk?.privateScreen);
  button.setAttribute('aria-busy',String(card==='checking'));
  button.setAttribute('aria-checked',String(running));
  button.setAttribute('aria-label',title);
  button.onclick=()=>send(running?'history:cardOff':'history:cardOn');
}
function renderHistory(s){
  const h=s.history||{},v=historyView,enabled=!!h.enabled,locales=h.locales||[];
  if(enabled||!locales.includes(v.locale))v.locale=locales.includes(h.locale)?h.locale:locales[0]||'';
  const available=!!v.locale&&(!enabled||locales.includes(h.locale));
  const waiting=h.protocol==='H1'&&!enabled&&!s.verified;
  const description=waiting?phrase('请先连接已匹配的 ADV，再开启记录。','Connect a paired ADV to enable history.'):
    enabled&&h.protocol==='H1'?phrase('只保存文字和听写信息。重启设备服务后需重新开启。','Saves text and dictation details only. Enable again after a service restart.'):
    enabled?t('仅保存最终文字，不保留音频。'):h.count?t('已暂停新增，已有记录仍可查看。'):t('默认关闭。开启后仅保存识别文字，不保留音频。');
  const modelHint=phrase('需要 macOS 26 或更新版本及已安装的中文或英文语音模型。','Requires macOS 26 or newer and an installed Chinese or English speech model.');
  const unavailable=s.history?modelHint:phrase('等待支持听写记录的设备服务。','Waiting for a service with history support.');
  for(const id of ['historySwitch','voiceHistorySwitch']){
    const button=$(id);
    button.setAttribute('aria-checked',String(enabled));
    button.setAttribute('aria-label',t('在 Mac 上保存听写记录'));
    button.disabled=waiting||!enabled&&!available;
    button.onclick=enabled?()=>send('history:off'):enableHistory;
  }
  txt('showRecords',t('查看记录'));
  txt('voiceLogHint',voiceHistoryHint(h,available?description:unavailable));
  if(page!=='records'||document.hidden&&h.protocol==='H1'){
    if(v.revision){
      ++v.ticket;clearTimeout(v.timer);clearTimeout(v.toast);v.toast=0;v.revision='';v.offset=0;
      $('historyRows').replaceChildren();$('findRecord').value='';
    }
    return;
  }
  renderCard(h,s);
  $('historyIcon').classList.toggle('enabled',enabled);
  txt('historyHint',description);
  txt('recognizerTitle',phrase('本地转写','On-device transcription'));
  txt('recognizerNote',available?phrase('使用 Mac 的语音模型，文字可能与 Typeless 润色后的结果不同。','Uses your Mac’s speech model. Text may differ from the edited result in Typeless.'):unavailable);
  const menu=[language,...locales,v.locale,enabled].join('/');
  if(v.menu!==menu){
    v.menu=menu;
    const field=available?mapDrop4(locales.map((l,i)=>[i,historyLocales[l]]),locales.indexOf(v.locale),i=>{
      if(enabled){
        send('history:enable:'+locales[i]);
        $('historyLocale').selectedIndex=locales.indexOf(h.locale);window.syncDotPickers();
      }else v.locale=locales[i];
    },phrase('转写语言','Transcription language'),false,'historyLocale'):
      btn4(t('重新检测'),()=>send('history:check'));
    $('recognizerMenu').replaceChildren(field);
  }
  $('findRecord').placeholder=t('搜索文字');
  $('findRecord').setAttribute('aria-label',t('搜索听写记录'));
  $('clearLogs').title=phrase('清空 Mac 上的全部记录','Clear all history on this Mac');
  txt('logCount',String(h.count||0)+phrase(' 条',''));
  document.querySelector('#records .historyFilters').hidden=!h.count;
  const errors={
    storage:phrase('记录存储失败，请检查磁盘空间和访问权限。','Check free space and folder permissions. History storage failed.'),
    skipped:phrase('本次听写未保存。','This dictation could not be saved.'),
    empty:phrase('没有识别出文字，本次未保存。','No speech recognized. Nothing was saved.'),
    recognition:phrase('本地转写失败，未保存这条记录。','Local transcription failed. This entry was not saved.')
  };
  const pending=phrase('正在本地转写…','Transcribing on this Mac…');
  // A disconnected ADV no longer reports C1. Copies on a previous card remain.
  const scope=h.protocol==='H1'?
    phrase('此处只管理 Mac 上的记录。删除或清空不会移除 SD 卡上的副本。','These controls manage Mac history only. Deleting entries keeps any SD card copies.'):
    phrase('记录仅保存在这台 Mac 上。关闭记录后，已有内容仍可查看和删除。','History stays on this Mac. You can still view or delete entries after switching it off.');
  if(!v.toast)txt('logStatus',errors[h.error]||(h.pending?pending:scope));
  $('logStatus').parentNode.classList.toggle('issue',!!h.error);
  const key=[language,h.revision,h.count].join('/');
  if(h.count){
    if(key!==v.revision){v.revision=key;requestHistory(v.offset)}
    return;
  }
  if(v.revision!==key){
    ++v.ticket;v.revision=key;v.offset=0;$('findRecord').value='';
  }
  if(!available)emptyHistory(phrase('本地转写暂不可用','Transcription unavailable'),unavailable);
  else if(waiting)emptyHistory(t('听写记录已关闭'),description);
  else if(!enabled)emptyHistory(t('听写记录已关闭'),t('开启后，可以在这里查找和复制听写过的文字。'),t('开启记录'),enableHistory,true);
  else if(h.pending)emptyHistory(pending,phrase('完成后，文字会出现在这里。','The result will appear here.'));
  else if(!s.voiceReady||!['ready','speaking','draining'].includes(s.voice?.stage))
    emptyHistory(t('等待下一次听写'),phrase('连接已匹配的 ADV 并启用语音桥。','Connect a paired ADV and enable the voice bridge.'),t('设置语音'),()=>$('toVoice').click());
  else emptyHistory(t('还没有听写记录'),phrase('按住 ADV 的语音键说话，松开后等待本地转写完成。','Hold the ADV voice key to speak, then release it to transcribe.'));
}
