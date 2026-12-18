// One custom list per document. Original selects remain the data model.
;(() => {
  'use strict'
  const find = (id) => document.getElementById(id)
  const arrow = '<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4.9 6 8 2.9 11.1 6M4.9 10 8 13.1 11.1 10"/></svg>'
  const check = '<svg viewBox="0 0 18 18" aria-hidden="true"><path d="m3.5 9 3.7 3.6 7.5-7.5"/></svg>'
  let open = null
  const reduceMotion = matchMedia('(prefers-reduced-motion: reduce)')
  function revealOverflow(trigger) {
    const value = trigger.firstChild
    let frame = 0
    function stop() {
      cancelAnimationFrame(frame)
      frame = 0
      value.scrollLeft = 0
    }
    function start() {
      const extra = value.scrollWidth - value.clientWidth
      if (frame || extra <= 0 || reduceMotion.matches) return
      const startAt = performance.now()
      function scroll(now) {
        if (!trigger.isConnected || reduceMotion.matches ||
            !trigger.matches(':hover,:focus-visible')) return stop()
        const phase = (now - startAt) % (extra * 35 + 2000)
        value.scrollLeft = Math.min(extra,Math.max(0,(phase - 1000) / 35))
        frame = requestAnimationFrame(scroll)
      }
      frame = requestAnimationFrame(scroll)
    }
    trigger.addEventListener('mouseenter',start)
    trigger.addEventListener('focus',start)
    trigger.addEventListener('mouseleave',stop)
    trigger.addEventListener('blur',stop)
  }
  function sync(select) {
    const trigger = select.nextElementSibling
    if (!trigger?.classList.contains('dot-trigger')) return
    const value = select.selectedOptions[0]?.label ?? ''
    if (trigger.firstChild.textContent !== value) trigger.firstChild.textContent = value
    if (trigger.disabled !== select.disabled) trigger.disabled = select.disabled
    if (open?.select === select && (select.disabled || select.selectedIndex !== open.selected)) closeList()
  }
  function enhance(select) {
    if (select.closest('.dot-picker') || select.multiple) return
    const box = document.createElement('span')
    box.className = 'dot-picker'
    box.dataset.field = select.id
    const trigger = document.createElement('button')
    const label = select.labels?.[0]
    const name = select.getAttribute('aria-label') || label?.firstChild?.textContent.trim() || select.id
    trigger.type = 'button'
    trigger.className = 'dot-trigger'
    trigger.id = select.id + '-trigger'
    trigger.innerHTML = '<span></span>' + arrow
    revealOverflow(trigger)
    trigger.setAttribute('role','combobox')
    trigger.setAttribute('aria-label',name)
    trigger.setAttribute('aria-haspopup','listbox')
    trigger.setAttribute('aria-expanded','false')
    if (label) label.htmlFor = trigger.id
    select.tabIndex = -1
    select.setAttribute('aria-hidden','true')
    select.setAttribute('inert','')
    select.before(box)
    box.append(select,trigger)
    trigger.addEventListener('click', () => {
      if (open?.trigger === trigger) closeList()
      else show(select,trigger)
    })
    sync(select)
  }
  function place() {
    if (!open) return
    const {trigger,list} = open
    const rect = trigger.getBoundingClientRect()
    if (!rect.width || !rect.height || !trigger.isConnected) return closeList()
    const bounds = trigger.closest('#window')?.getBoundingClientRect()
    const top = Math.max(0,bounds?.top || 0)+8
    const bottom = Math.min(innerHeight,bounds?.bottom || innerHeight)-8
    const gap = 6
    const up = rect.top-top-gap
    const down = bottom-rect.bottom-gap
    const wanted = Math.min(318,list.scrollHeight+2)
    const above = down < wanted && up > down
    const min = Math.min(innerWidth-16,Math.max(148,rect.width))
    list.style.minWidth = min+'px'
    list.style.maxHeight = Math.max(40,Math.min(wanted,above?up:down))+'px'
    const x = Math.max(8,Math.min(rect.left,innerWidth-list.offsetWidth-8))
    const y = above ? rect.top-gap-list.offsetHeight : rect.bottom+gap
    list.style.left = Math.round(x)+'px'
    list.style.top = Math.round(Math.min(Math.max(8,y),innerHeight-list.offsetHeight-8))+'px'
    list.dataset.side = above?'above':'below'
  }
  function focusRow(index,scroll=true) {
    const {trigger,list,select} = open
    const row = list.children[index]
    if (!row || select.options[index].disabled) return
    list.children[open.active]?.removeAttribute('data-active')
    open.active = index
    row.setAttribute('data-active','')
    trigger.setAttribute('aria-activedescendant',row.id)
    if (!scroll) return
    const top = row.offsetTop - 5
    const end = row.offsetTop + row.offsetHeight + 5
    if (top < list.scrollTop) list.scrollTop = top
    else if (end > list.clientHeight+list.scrollTop) list.scrollTop = end-list.clientHeight
  }
  function closeList() {
    if (!open) return
    open.trigger.setAttribute('aria-expanded','false')
    open.trigger.removeAttribute('aria-controls')
    open.trigger.removeAttribute('aria-activedescendant')
    open.list.remove()
    open = null
  }
  function choose(index) {
    const {select,trigger} = open
    if (!select.options[index] || select.options[index].disabled) return
    closeList()
    if (index === select.selectedIndex) return
    select.selectedIndex = index
    select.dispatchEvent(new Event('input',{bubbles:true}))
    select.dispatchEvent(new Event('change',{bubbles:true}))
    // Some settings redraw their inspector or open a shortcut dialog on change.
    // Restore focus to the replacement field only if it belongs to the active view.
    const field = find(select.id)
    if (!field) return
    enhance(field)
    sync(field)
    const next = find(trigger.id)
    const modal = document.querySelector('dialog[open]')
    if (next && (!modal || modal.contains(next))) next.focus({preventScroll:true})
  }
  function show(select,trigger) {
    closeList()
    if (select.disabled || !select.options.length) return
    trigger.focus({preventScroll:true})
    const list = document.createElement('div')
    list.id = select.id + '-list'
    list.className = 'dot-list'
    list.setAttribute('role','listbox')
    list.setAttribute('aria-label',trigger.getAttribute('aria-label'))
    for (const opt of select.options) {
      const row = document.createElement('div')
      row.id = list.id+'-'+opt.index
      row.setAttribute('role','option')
      row.setAttribute('aria-selected',String(opt.selected))
      if (opt.disabled) row.setAttribute('aria-disabled','true')
      row.innerHTML = '<span></span>'+check
      row.firstChild.textContent = opt.label
      row.addEventListener('pointermove', e => {
        if (open?.list === list && e.pointerType !== 'touch' && open.active !== opt.index) focusRow(opt.index,false)
      })
      row.addEventListener('click', () => { if (open?.list === list) choose(opt.index) })
      list.append(row)
    }
    // Portals escape the scrolling panel. A modal must keep its own menu in the top layer.
    ;(trigger.closest('dialog[open]') || document.body).append(list)
    open = {select,trigger,list,active:-1,selected:select.selectedIndex,buffer:'',stamp:0}
    trigger.setAttribute('aria-expanded','true')
    trigger.setAttribute('aria-controls',list.id)
    list.addEventListener('mousedown',e=>e.preventDefault())
    place()
    if (!open) return
    const current = select.selectedOptions[0]
    const index = current && !current.disabled ? current.index : [...select.options].findIndex(o => !o.disabled)
    if (list.children[index]) {
      list.scrollTop = list.children[index].offsetTop-(list.clientHeight-list.children[index].offsetHeight)/2
      focusRow(index)
    }
  }
  function keydown(e) {
    const trigger = e.target.closest?.('.dot-trigger')
    if (!trigger || e.metaKey || e.ctrlKey || e.isComposing) return
    if (e.key === 'Tab') { closeList(); return }
    const printable = e.key.length === 1 && e.key !== ' ' && !e.altKey
    if (!['ArrowUp','ArrowDown','Home','End','Enter',' ','Escape','PageDown','PageUp'].includes(e.key) && !printable) return
    if (e.key === 'Escape' && !open) return
    e.preventDefault()
    e.stopPropagation()
    if (e.key === 'Escape') { closeList(); return }
    if (!open) {
      show(trigger.previousElementSibling,trigger)
      if (!open || ['Enter',' ','ArrowUp','ArrowDown'].includes(e.key)) return
    }
    const {select,active,list} = open
    if (e.key === 'Enter' || e.key === ' ') { if (!e.repeat) choose(active); return }
    const enabled = [...select.options].filter(o=>!o.disabled).map(o=>o.index)
    if (!enabled.length) return
    const i = enabled.indexOf(active)
    if (printable) {
      const ch = e.key.toLowerCase()
      const now = performance.now()
      const next = now-open.stamp < 700 ? open.buffer+ch : ch
      const findMatch = q => {
        const start = i+(q.length===1 ? 1 : 0)
        return enabled.slice(start).concat(enabled.slice(0,start)).find(n=>{
          const opt = select.options[n]
          return [opt.label,opt.value].some(s=>s.toLowerCase().startsWith(q))
        })
      }
      let hit = findMatch(next)
      open.buffer = next
      if (hit === undefined) { hit=findMatch(ch);open.buffer=ch }
      open.stamp=now
      if (hit !== undefined) focusRow(hit)
      return
    }
    const page = Math.max(1,Math.floor(list.clientHeight/36)-1)
    const dest = {Home:0,End:enabled.length-1,ArrowUp:i-1,ArrowDown:i+1,PageUp:i-page,PageDown:i+page}[e.key]
    focusRow(enabled[Math.max(0,Math.min(enabled.length-1,dest))])
  }
  window.addEventListener('keydown',keydown,true)
  document.addEventListener('pointerdown',e=>{
    if (open && !open.list.contains(e.target) && !open.trigger.contains(e.target)) closeList()
  },true)
  document.addEventListener('focusin',e=>{
    if (open && open.trigger !== e.target && !open.list.contains(e.target)) closeList()
  },true)
  document.addEventListener('scroll',e=>{
    if (open && !open.list.contains(e.target)) closeList()
  },true)
  document.addEventListener('change',e=>{if (e.target.matches('select')) sync(e.target)},true)
  window.addEventListener('blur',closeList)
  window.addEventListener('resize',place)
  const syncAll = () => document.querySelectorAll('select').forEach(s=>{enhance(s);sync(s)})
  syncAll()
  // The host replaces entire panels, and the LCD simulator can change several
  // selects at once with its physical keys. No polling or duplicate controls.
  const observer = new MutationObserver(records=>{
    if (open && (!open.trigger.isConnected || !open.trigger.getClientRects().length)) closeList()
    for (const rec of records) {
      if (rec.target.matches?.('select,option')) {
        const s = rec.target.closest('select')
        if (s) sync(s)
      }
      for (const el of rec.addedNodes) {
        if (el.nodeType !== 1) continue
        if (el.matches('select')) enhance(el)
        else el.querySelectorAll('select').forEach(enhance)
      }
    }
  })
  observer.observe(document.body,{childList:true,subtree:true,attributes:true,attributeFilter:['disabled','hidden']})
  window.syncDotPickers=syncAll
})()

