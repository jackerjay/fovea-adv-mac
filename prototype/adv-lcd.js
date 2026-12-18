// DOT R2 · M5GFX 0.3.1, Font0 and efontCN_16. See scripts/adv_font_cache.py.
/* ADV_FONT_NOTICES */
const AdvLCD=(()=>{
 const font=Uint8Array.from(atob('ADV_FONT_BYTES'),s=>s.charCodeAt(0))
 const index=new Uint32Array(65536)
 const word=p=>font[p]|font[p+1]<<8
 for(let p=1280;p<font.length;p+=35)index[word(p)]=p+2
 // The firmware's 8-bit M5Canvas is RGB332, pushed to the panel as RGB565.
 // Expand the 565 channels by bit replication for the browser's RGBA surface.
 const palette=new Uint8Array(256*3)
 for(let i=0;i<256;i++){
  const r=i>>5,g=i>>2&7,b=i&3
  const r5=r*4+(r>>1),g6=g*9,b5=b*10+(b>>1)
  palette.set([(r5<<3)|(r5>>2),(g6<<2)|(g6>>4),(b5<<3)|(b5>>2)],i*3)
 }
 function putPixels(ctx,raw){
  if(raw.length!==240*135)throw new RangeError('Expected a 240 × 135 RGB332 frame')
  const frame=ctx.createImageData(240,135),data=frame.data
  for(let i=0;i<raw.length;i++){
   const p=raw[i]*3,j=i*4
   data[j]=palette[p];data[j+1]=palette[p+1];data[j+2]=palette[p+2];data[j+3]=255
  }
  ctx.putImageData(frame,0,0)
 }
 function present(ctx){
  const frame=ctx.getImageData(0,0,240,135),data=frame.data
  for(let i=0;i<data.length;i+=4){
   const p=((data[i]&224)|(data[i+1]>>3&28)|(data[i+2]>>6))*3
   data[i]=palette[p];data[i+1]=palette[p+1];data[i+2]=palette[p+2]
   data[i+3]=255
  }
  ctx.putImageData(frame,0,0)
 }
 const advance=(ch,f)=>f===1?font[index[ch.codePointAt(0)]]||16:6*(f||1)
 function width(str,f=1){
  let w=0
  for(const ch of str)w+=advance(ch,f)
  return w
 }
 function label(ctx,x,y,f,ink,str){
  ctx.fillStyle=ink
  for(const ch of str){
   if(x>=240)break
   const code=ch.codePointAt(0),p=index[code]
   const w=advance(ch,f),z=f||1
   if(x+w<=0){x+=w;continue}
   if(f===1&&p){
    for(let row=0;row<16;row++){
     let bits=word(p+1+row*2),u=x
     while(bits){
      if(bits&1)ctx.fillRect(u,y+row,1,1)
      u++;bits>>>=1
     }
    }
   }else if(f!==1&&code<128){
    for(let col=0;col<5;col++){
     const bits=font[code*5+col]
     for(let row=0;row<8;row++)if(bits>>row&1)ctx.fillRect(x+col*z,y+row*z,z,z)
    }
   }else{
    const h=f===1?16:8*z
    ctx.fillRect(x+1,y+1,w-2,1);ctx.fillRect(x+1,y+h-2,w-2,1)
    ctx.fillRect(x+1,y+1,1,h-2);ctx.fillRect(x+w-2,y+1,1,h-2)
   }
   x+=w
  }
 }
 // Each backing canvas has its own clock. Only consecutive frames of the same
 // field keep their position. Leaving a page or receiving new text restarts it.
 const frames=new WeakMap(),reduce=matchMedia('(prefers-reduced-motion: reduce)')
 function begin(ctx,view,paused=false,now=performance.now()){
  const old=frames.get(ctx)
  const same=old?.view===view
  const dt=same&&!paused&&!old.paused&&!reduce.matches?Math.max(0,now-old.now):0
  frames.set(ctx,{view,now,paused,dt,previous:same?old.rows:null,rows:new Map()})
 }
 function overflow(ctx){
  return Array.from(frames.get(ctx)?.rows.values()||[],r=>r.text)
 }
 function line(ctx,str,x,cy,ink,max,align='left',f=1){
  if(max<=0)return
  str=String(str)
  if(width(str,f)>max&&f>1)f=1
  const w=width(str,f),h=f===1?16:(f||1)*8,y=Math.round(cy-h/2)
  const left=align==='right'?x-Math.min(max,w):x
  if(w<=max)return label(ctx,left,y,f,ink,str)
  const frame=frames.get(ctx)
  let offset=0
  if(frame){
   const id=[left,y,max,f].join(','),prev=frame.previous?.get(id)
   const travel=w-max,duration=Math.ceil(travel*1000/24)
   const time=prev?.text===str&&!reduce.matches?(prev.time+frame.dt)%(duration+2400):0
   frame.rows.set(id,{text:str,time})
   offset=Math.min(travel,Math.max(0,Math.floor((time-1200)*24/1000)))
  }
  ctx.save()
  ctx.beginPath();ctx.rect(left,y,max,h);ctx.clip()
  label(ctx,left-offset,y,f,ink,str)
  ctx.restore()
 }
 // The firmware supplies a top-left origin and fixed columns in the status bar.
 function field(ctx,x,y,f,ink,str){
  const end=y===9&&x===48?114:y===9&&x===166?198:x===10&&y===81?78:232
  line(ctx,str,x,y+(f===1?8:(f||1)*4),ink,end-x,'left',f)
 }
 // One LCD pixel per backing pixel, including on Retina and after zoom changes.
 function scale(){
  const ratio=window.devicePixelRatio||1
  const root=document.documentElement.style
  root.setProperty('--lcd-w',240/ratio+'px')
  root.setProperty('--lcd-h',135/ratio+'px')
  root.setProperty('--lcd-photo',850/ratio+'px')
  window.dispatchEvent(new Event('lcdRatio'))
  matchMedia('(resolution: '+ratio+'dppx)').addEventListener('change',scale,{once:true})
 }
 scale()
 return {label,line,field,width,present,putPixels,begin,overflow}
})()
