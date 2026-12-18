// Static community portraits and brand marks. See ADV-Theme-Credits.md.
// Cache independent native LCD and high-density picker rasters.
const AdvArt=(()=>{
 const sources=/* THEME_MEDIA */{}
 // Preserve the original twelve theme identifiers in every preview.
 const fovea=12
 const groups=[['经典',[fovea,0,1,2,3,4,5]],['Agent',[6,7,8]],['二次元',[9,10,11]]]
 const designs=[
  {name:'Codex',sub:'OpenAI',tint:'#eaf3ff',art:[['openai-blossom','OpenAI Blossom']]},
  {name:'Claude Code',sub:'Anthropic',tint:'#fff0e8',art:[['claude-color','Claude']]},
  {name:'DeepSeek',sub:'深度求索',tint:'#eef1ff',art:[['deepseek-color','蓝鲸']]},
  {name:'Codex 娘',sub:'Codex',tint:'#e5f5ff',
   art:[['codex','机械龙娘',222,0,193],['codex-alt','法典魔导师',211,0,199]],state:{done:1}},
  {name:'Claude 娘',sub:'Claude Code',tint:'#fff0e5',
   art:[['claude','思考',66,0,378],['claude-waiting','招手',66,0,378],['claude-done','完成',66,0,378]],state:{wait:1,done:2}},
  {name:'鲸鱼娘',sub:'DeepSeek',tint:'#e6f5ff',
   art:[['whale','开心'],['whale-determined','认真'],['whale-sleepy','困倦']],state:{wait:1,fail:1,idle:2,stop:2}},
  {name:'Fovea ADV',tint:'#fff3be',art:[['fovea','Fovea ADV']]}
 ]
 designs.forEach((design,i)=>{
  const {accent,bg}=AdvTheme.pets[i+6]
  Object.assign(design,{ink:accent,bg})
 })
 const design=id=>designs[id-6]
 const group=id=>groups.findIndex(([,ids])=>ids.includes(id))
 const current=(id,poses={},state)=>{
  const entry=design(id)
  return entry.art[poses[id]]||entry.art[entry.state?.[state]??0]
 }
 const tiles=new Map()
 function raster(w,h){
  const canvas=document.createElement('canvas')
  canvas.width=w;canvas.height=h
  const g=canvas.getContext('2d',{willReadFrequently:true})
  g.imageSmoothingQuality='high'
  return g
 }
 function logo(img){
  // Measure the visible SVG, excluding transparent artboard margins.
  // Keep the vector's aspect ratio and draw the final size directly from it.
  const n=512,g=raster(n,n)
  g.drawImage(img,0,0,n,n)
  const pixels=g.getImageData(0,0,n,n).data
  let top=n,bottom=0,left=n,right=0
  for(let i=0;i<n*n;i++){
   if(pixels[4*i+3]<64)continue
   const x=i%n,y=Math.floor(i/n)
   top=Math.min(top,y);bottom=Math.max(bottom,y+1)
   left=Math.min(left,x);right=Math.max(right,x+1)
  }
  if(bottom<=top)throw Error('Empty SVG')
  return h=>{
   const scale=h/(bottom-top),w=2*Math.ceil((right-left)*scale/2)
   const dest=raster(w,h)
   dest.drawImage(img,(w-(left+right)*scale)/2,-top*scale,n*scale,n*scale)
   return dest.canvas
  }
 }
 function portrait(image,key,n,x=0,y=0,side=512){
  const g=raster(n,n)
  g.drawImage(image,x,y,side,side,0,0,n,n)
  const frame=g.getImageData(0,0,n,n),pixels=frame.data
  // Treat white paper connected to the perimeter as the display background.
  // This leaves the isolated whites of the coat and face visible.
  if(key==='codex'||key==='codex-alt'){
   const stack=[]
   for(let i=0;i<n;i++)stack.push(i,n*(n-1)+i,n*i,n*i+n-1)
   const seen=new Uint8Array(n*n)
   while(stack.length){
    const p=stack.pop(),a=p*4
    if(seen[p])continue
    seen[p]=1
    if(pixels[a+3]>80&&Math.min(pixels[a],pixels[a+1],pixels[a+2])<231)continue
    pixels[a+3]=0
    if(p%n)stack.push(p-1)
    if((p+1)%n)stack.push(p+1)
    if(p>=n)stack.push(p-n)
    if(p<n*(n-1))stack.push(p+n)
   }
  }
  // The whole LCD, including this art, is quantized once after compositing.
  g.putImageData(frame,0,0)
  return g.canvas
 }
 async function decode(key){
  const img=new Image()
  img.src=sources[key]
  await img.decode()
  return img
 }
 function fit(image,width,lcd=false){
  const height=Math.round(width*image.naturalHeight/image.naturalWidth)
  const g=raster(width,height)
  g.drawImage(image,0,0,width,height)
  if(lcd){
   // Use coverage at native LCD size for crisp ink, white and yellow.
   // Subpixel greys would otherwise pick up false colours in RGB332.
   const pixels=g.getImageData(0,0,width,height),rgba=pixels.data
   for(let p=0;p<rgba.length;p+=4){
    if(rgba[p+3]<128){rgba[p+3]=0;continue}
    const light=rgba[p]>128
    const gold=light&&rgba[p]-rgba[p+2]>96
    rgba[p]=light?255:0
    rgba[p+1]=gold?200:rgba[p]
    rgba[p+2]=gold?0:rgba[p]
    rgba[p+3]=255
   }
   g.putImageData(pixels,0,0)
  }
  return g.canvas
 }
 let type
 function wordmark(ctx,x,y){
  if(!type)return
  ctx.drawImage(type,x,y+1)
  // Complete the Fovea ADV name within 90 LCD pixels, clear of the clock.
  ctx.fillStyle='#ffc800'
  ctx.fillRect(x+61,y+1,28,16)
  ctx.fillRect(x+60,y+2,30,14)
  const inset=Math.floor((30-AdvLCD.width('ADV'))/2)
  AdvLCD.label(ctx,x+60+inset,y+1,1,'#12110f','ADV')
 }
 const ready=Promise.all(designs.flatMap((entry,i)=>entry.art.map(async([key,,x,y,side])=>{
  const img=await decode(key)
  if(key==='fovea'){
   tiles.set(key,[fit(img,82,true),fit(img,118)])
   type=fit(await decode('fovea-wordmark'),56,true)
  }else if(i<3){
   const mark=logo(img)
   const thumb=key==='openai-blossom'?logo(await decode('openai-blossom-black')):mark
   tiles.set(key,[mark(50),thumb(72)])
  }else{
   tiles.set(key,[84,128].map(n=>portrait(img,key,n,x,y,side)))
  }
 })))
 function draw(ctx,id,cx,cy,poses,state,preview=false,lift=0){
  const [key]=current(id,poses,state),tile=tiles.get(key)?.[+preview]
  if(!tile)return
  const bust=!preview&&(id===9||id===10||key==='whale-determined')
  if(bust)cy=71
  const x=Math.round(cx-tile.width/2),y=Math.round(cy-tile.height/2)
  ctx.drawImage(tile,x,y)
  // These tiles end mid-shoulder. Keep the lower edge anchored while the head rises.
  if(bust&&lift>0)ctx.drawImage(tile,0,tile.height-1,tile.width,1,x,y+tile.height,tile.width,lift)
 }
 // Reuse cropped brand artwork on the compact task list, including the
 // black Codex mark for light backgrounds and highlighted rows.
 function brandMark(id,light=true){
  const key=design(id).art[0][0]
  return tiles.get(key)?.[+light]
 }
 return {groups,group,designs,design,ready,draw,current,fovea,wordmark,brandMark}
})()
