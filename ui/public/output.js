// WebView2 shapes and lays out Arabic text for both PDF and raster printers.
async function raster(documentNode,width){
  const canvas=document.createElement('canvas');
  const ctx=canvas.getContext('2d',{willReadFrequently:true});
  const rows=[];
  let y=16;
  const pad=12;
  const font=(bold=false)=> (bold?'700 ':'500 ')+(width===384?'20px':'24px')+' DM,Noto,sans-serif';
  for(const slip of documentNode.querySelectorAll('.slip')){
    const rtl=slip.dir==='rtl';
    const logo=slip.querySelector('img');
    if(logo?.complete && logo.naturalWidth){rows.push({logo,y});y+=92;}
    for(const row of slip.querySelectorAll('[data-print-row],hr')){
      if(row.tagName==='HR'){ y+=10;rows.push({rule:true,y});y+=14;continue;}
      const pair=row.classList.contains('receipt-row');
      const title=row.matches('h2,h3');
      ctx.font=font(title);
      const value=pair?row.lastElementChild.textContent:'';
      const limit=width-pad*2-(value?ctx.measureText(value).width+14:0);
      const lines=[];
      let line='';
      const label=pair?row.firstElementChild.textContent:row.textContent;
      for(const character of label){
        if(character==='\n'||(line && ctx.measureText(line+character).width>Math.max(60,limit))){
          lines.push(line);line='';
        }
        if(character!=='\n')line+=character;
      }
      if(line || lines.length===0)lines.push(line);
      if(title)y+=7;
      lines.forEach((text,index)=>{
        rows.push({y,text,value:index===0?value:'',rtl,pair,title});
        y+=width===384?32:39;
      });
    }
    y+=30;
  }
  if(y>16000)throw 'print_failed';
  canvas.width=width;
  canvas.height=y;
  ctx.fillStyle='white';
  ctx.fillRect(0,0,width,y);
  ctx.fillStyle='black';
  ctx.textBaseline='top';
  for(const row of rows){
    if(row.logo){ctx.drawImage(row.logo,(width-80)/2,row.y,80,80);continue;}
    if(row.rule){ctx.fillRect(pad,row.y,width-2*pad,2);continue;}
    ctx.font=font(row.title);
    ctx.direction=row.rtl?'rtl':'ltr';
    ctx.textAlign=row.pair?'start':'center';
    ctx.fillText(row.text,row.pair?(row.rtl?width-pad:pad):width/2,row.y);
    if(row.value){
      ctx.textAlign='end';
      ctx.fillText(row.value,row.rtl?pad:width-pad,row.y,width*0.66);
    }
  }
  const image=ctx.getImageData(0,0,width,y).data;
  const bytes=new Uint8Array(width*y/8);
  for(let index=0;index<width*y;index++){
    if(image[index*4]<158)bytes[index>>3]|=0x80>>(index%8);
  }
  let text='';
  for(let i=0;i<bytes.length;i+=8192)text+=String.fromCharCode(...bytes.subarray(i,i+8192));
  await window.__TAURI__.core.invoke('print_ticket',{width,height:y,pixels:btoa(text)});
}

window.sendOutput = async(action,kind,options,filter,extra)=>{
  const policy=JSON.parse(options) || {};
  const invoke=window.__TAURI__.core.invoke;
  if(action==='show_exports')return invoke('show_exports',{kind});
  if(action==='csv')return invoke('csv',{kind,filter:JSON.parse(filter)});
  const content=document.querySelector(kind==='receipt'?'dialog .printable':'.content .printable');
  if(!content)throw 'print_failed';
  await document.fonts.ready;
  await Promise.all([...content.querySelectorAll('img')].map(img=>img.decode().catch(()=>{})));
  if(action==='print' && kind==='receipt' && policy.printer!=='dialog'){
    await raster(content,policy.receipt_width===58?384:576);
    return;
  }
  const copy=content.cloneNode(true);
  // Only Rust-rendered, escaped rows or charts enter this temporary print copy.
  if(extra && kind==='payroll') copy.querySelector('tbody').innerHTML=extra;
  if(extra && kind==='report') copy.querySelector('.breakdowns').innerHTML=extra;
  copy.id='print-job';
  document.body.append(copy);
  try{
    if(action==='pdf')return await invoke('pdf',{kind});
    window.print();
  }finally{copy.remove();}
};
