// Menu geometry, bitmaps and control order from M5Stack's CardputerADV User Demo, revision 9d71903.
// This is a local UI replay. No ESP-NOW, IR, keyboard, network scan, or storage access.
function createUserDemo(ctx,assets,keys,layout){
const programs=[
 ['Scan','scan','Wi-Fi 扫描界面。这里仅展示扫描和无结果两种状态。'],
 ['Record','record','打开即显示波形，按 Enter 回放。原厂录音与键盘是两个独立应用。'],
 ['Chat','chat','ESP-NOW 聊天界面。输入仅显示在屏幕上，不会发送。'],
 ['Remote','ir','原厂红外遥控器的输入提示。这里只展示起始画面。'],
 ['REPL','repl','PikaScript 交互解释器的起始画面。页面不会执行代码。'],
 ['SetWiFi','set_wifi','原厂无线网络设置的起始画面。此处不接收账号或密码。'],
 ['Clock','timer','这里显示尚未校时的运行时长视图。'],
 ['Keyboard','keyboard','可选择蓝牙键盘或 USB 键盘。方向键切换，按 Enter 确认。'],
 ['IMU','imu','加速度与角速度示例，姿态面板取自官方固件资源。'],
 ['SDCard','tf','原厂 SD 卡信息页。这里展示未插卡时的提示。'],
 ['StringIR','stringir_toolkit','StringIR 文字工具的初始界面，仅预览排版。'],
 ['LoRaChat','chat_lora','LoRa 聊天应用。这里展示未连接扩展模块的画面。'],
 ['GPS','gps','定位应用。这里展示未连接扩展模块的画面。']
];
let selection=1,opened=false,keyboardMode=0,kbdActive=false,quiet=false,playing=0,when=0,typed='',offset=0;
const decoded={};
function bitmap(name,x,y,w,h){
 let img=decoded[name];
 if(!img){
  let raw=atob(assets[name]);if(raw.length!==2*w*h)throw Error('Invalid asset '+name);
  img=ctx.createImageData(w,h);
  for(let i=0;i<w*h;i++){
   let word=raw.charCodeAt(2*i)*256+raw.charCodeAt(2*i+1);
   img.data[i*4]=(word>>11)*255/31;img.data[i*4+1]=((word>>5)&63)*255/63;
   img.data[i*4+2]=(word&31)*255/31;img.data[i*4+3]=255;
  }
  decoded[name]=img;
 }
 ctx.putImageData(img,x,y)
}
function round(x,y,w,h,r,color){ctx.fillStyle=color;ctx.beginPath();ctx.roundRect(x,y,w,h,r);ctx.fill()}
function stockText(s,x,y,color='#f4f4f4',center=false,size=13){
 ctx.textAlign=center?'center':'left';ctx.textBaseline='top';ctx.font=size+'px Menlo,monospace';ctx.fillStyle=color;
 ctx.fillText(s,x,y+1);ctx.textAlign='left'
}
function bars(){
 round(4,6,28,123,14,'#d3d3d3');round(41,4,194,18,9,'#99ff00');
 [ [29,'Aa','Aa0'],[28,'fn','fn0'],[42,'crtl','ctrl0'],[43,'opt','opt1'],[44,'alt','alt0'] ].forEach(([k,a,b],i)=>bitmap(keys.has(k)?a:b,7,20+20*i,22,17));
 bitmap('wifi4',51,5,16,16);if(quiet)bitmap('quiet',69,5,16,16);bitmap('bat2',195,5,32,16);
 stockText('up 0:'+String(Math.floor(performance.now()/60000)%60).padStart(2,'0'),138,5,'black',true,13);
 stockText('84',212,9,'#121212',true,9)
}
function draw(tick){
 ctx.fillStyle='#333';ctx.fillRect(0,0,240,135);bars();
 if(!opened){
  for(let j=-1;j<=1;j++){
   let item=programs[selection+j];if(!item)continue;
   let big=j===0,x=138+68*j,y=big?38:46,side=big?64:48;
   round(x-side/2,y,side,side,8,'#e6e6e6');
   bitmap(item[1]+(big?'_big':'_small'),x-side/2+4,y+4,side-8,side-8);
   stockText(item[0],x,y+side+5,'#e6e6e6',true,13)
  }
 }else{
   const orange='#ffa600',cyan='#00ffff',red='#ff5555',g='#00ef5b';
   const txt=(s,x=0,y=0,color='white',size=13)=>stockText(s,x+36,y+26,color,false,size);
   let seconds=Math.floor(performance.now()/1000);
   switch(selection){
    case 0: if(Date.now()-when<1400)txt('Scanning WiFi...',10,5,orange);else txt('No WiFi networks found',0,0,red);break;
    case 1:
      if(playing>Date.now())txt('playing',10,0,orange);
      else {txt('Press enter to play',10,0,orange);
       ctx.fillStyle='#fff';
       for(let i=0;i<194;i++){const phase=i*.41+tick*.52,y=88+Math.round((Math.sin(phase)+.35*Math.sin(3.2*phase))*(2+17*Math.pow(Math.sin(i*.045+tick*.07),4)));ctx.fillRect(i+46,y,2,2)}}
      break;
    case 2:ctx.fillStyle='#606060';ctx.fillRect(36,26,204,20);txt('>>> '+typed.slice(-18)+(tick%10>4?'_':''),5,0);txt('Chat ready...',0,22,'#979797');break;
    case 3:['Input NEC message in:','addr(dec),data(dec)','e.g. 16,1','Hit Enter to send'].forEach((s,i)=>txt(s,0,i*16,i?cyan:orange));break;
    case 4:txt('PikaScript v1.12.0',0,0,orange);txt('>>> _',0,16);break;
    case 5:txt('WiFi SSID:',0,0,orange);txt('>>> _',0,16);break;
    case 6:txt('System Uptime',10,5,'#ffff00');stockText(new Date(seconds*1000).toISOString().slice(11,19),138,60,orange,true,26);stockText('Set WiFi for real time',138,100,'white',true);break;
    case 7:
      if(kbdActive){txt('Keyboard Mode Active',0,0,g);txt('Type to send keys...',0,16,cyan);txt('Disconnected',0,32,red)}
      else{txt('[Select Keyboard Type]',0,0,orange);round(46,56+30*keyboardMode,100,20,4,'#69b38c');txt('BLE Keyboard',10,30);txt('USB Keyboard',10,60)}break;
    case 8:bitmap('imu_panel',127,29,100,100);['AX: 0.0','AY: 0.0','AZ: 1.0','GX: 0.0','GY: 0.0','GZ: 0.0'].forEach((s,i)=>txt(s,6,[2,18,34,54,70,86][i],i<3?cyan:orange));ctx.fillStyle='#fff';ctx.fillRect(151,79,52,1);ctx.fillRect(177,53,1,52);break;
    case 9:txt('SD Card Info:',0,0,orange);txt('SD Card Not Found',0,24,red);break;
    case 10:txt('_',5,10);txt('< Normal >',5,40,cyan);txt('FN+Arrow: navigate',5,70,orange);txt('Enter: send',5,86,orange);break;
    case 11:case 12:['Init Cap LoRa868...','Cap init failed.','Cap LoRa868 is required.','Please connect it','to continue.'].forEach((s,i)=>txt(s,0,i*16,i===1?red:orange));break;
   }
 }
}
function press(i){
 const step=[39,52].includes(i)?-1:[53,54].includes(i)?1:0;
 if(i===-1){opened=false;kbdActive=false;typed='';playing=0}
 else if(!opened){if(step)selection=(selection+step+13)%13;if(i===15)quiet=!quiet;if(i===41){when=Date.now();opened=true;keyboardMode=0;typed=''}}
 else if(selection===7&&!kbdActive){if(step)keyboardMode=1-keyboardMode;else if(i===41)kbdActive=true}
 else if(selection===1&&i===41)playing=Date.now()+1000;
 else if(selection===2){if(i===41)typed='';else if(i===13)typed=typed.slice(0,-1);else if(i===55)typed+=' ';else if(layout[i]?.length===1)typed=(typed+layout[i]).slice(-18)}
}
return {programs,draw,press,open(i){selection=i;press(-1);press(41)},
 get status(){return {selection,opened,kbdActive}}}
}
