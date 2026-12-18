// Native browser APIs for files, Explorer drops and WebView2 camera capture.
const invoke = (action, data) => window.__TAURI__.core.invoke('request',{action,data});
const thumbnails = new Map();
const inflight = new Set();

function displayThumbnails() {
  const pending = new Set();
  for(const img of document.querySelectorAll('img[data-photo]:not([src])')) {
    const key = img.dataset.photo;
    if (thumbnails.has(key)) img.src = thumbnails.get(key);
    else if(key && !inflight.has(key)) pending.add(key);
  }
  const keys = [...pending].slice(0,80);
  if(!keys.length) return;
  keys.forEach(key => inflight.add(key));
  invoke('images',{keys}).then(result => {
    for (const key of keys) {
      if(thumbnails.size >= 240) thumbnails.delete(thumbnails.keys().next().value);
      if(result[key]) thumbnails.set(key,result[key]);
    }
    for(const img of document.querySelectorAll('img[data-photo]:not([src])')) {
      if (thumbnails.has(img.dataset.photo)) img.src = thumbnails.get(img.dataset.photo);
    }
    if(pending.size > keys.length) displayThumbnails();
  }).catch(()=>{}).finally(()=>keys.forEach(key=>inflight.delete(key)));
}
let scheduled = false;
const observer = new MutationObserver(() => {
  if(scheduled) return;
  scheduled = true;
  requestAnimationFrame(() => {
    scheduled = false;
    if(!document.querySelector('.workspace')) thumbnails.clear();
    displayThumbnails();
  });
});
observer.observe(document.body, {childList:true,subtree:true});

const encode = file => new Promise((resolve,reject) => {
  const reader = new FileReader();
  reader.onload = () => resolve(reader.result.split(',')[1]);
  reader.onerror = reject;
  reader.readAsDataURL(file);
});

function preview(box,key){
  const entry = document.createElement('div');
  entry.className = 'photo-preview';
  const image = document.createElement('img');
  image.dataset.photo=key;
  image.alt='';
  const remove = document.createElement('button');
  remove.type='button';
  remove.dataset.removePhoto = key;
  remove.title=box.dataset.remove;
  remove.textContent='×';
  entry.append(image,remove);
  box.querySelector('.previews').append(entry);
}

async function upload(box,files){
  const status=box.querySelector('[role=alert]');
  const values=box.querySelector('[name=photos]');
  const keys=JSON.parse(values.value);
  const submit=box.closest('form').querySelector('[type=submit]');
  if(box.classList.contains('loading-file')) return;
  status.textContent='';
  box.classList.add('loading-file');
  submit.disabled=true;
  try{
    for(const file of files){
      if(file.size>8388608){status.textContent=box.dataset.large;break;}
      if(keys.length>=(box.dataset.upload==='item'?8:1)){status.textContent=box.dataset.full;break;}
      const key=await invoke('upload',{kind:box.dataset.upload,content:await encode(file)});
      keys.push(key);
      values.value=JSON.stringify(keys);
      preview(box,key);
    }
  }catch(error){status.textContent=error==='photo_large'?box.dataset.large:box.dataset.invalid;}
  finally{box.classList.remove('loading-file');submit.disabled=false;}
}

let camera;
function stopCamera(){
  camera?.getTracks().forEach(track=>track.stop());
  camera=undefined;
}
document.addEventListener('close', stopCamera,true);
document.addEventListener('click', async event => {
  const box=event.target.closest('[data-upload]');
  if(!box)return;
  const remove=event.target.closest('[data-remove-photo]');
  if(remove){
    const values=box.querySelector('[name=photos]');
    values.value=JSON.stringify(JSON.parse(values.value).filter(key=>key!==remove.dataset.removePhoto));
    remove.closest('.photo-preview').remove();
  }
  const screen=box.querySelector('.camera-box');
  const video=box.querySelector('video');
  if(event.target.closest('[data-camera]')){
    if(camera){stopCamera();screen.hidden=true;return;}
    try{
      camera=await navigator.mediaDevices.getUserMedia({video:true,audio:false});
      if(!box.isConnected || !box.closest('dialog[open]')){stopCamera();return;}
      screen.hidden=false;
      video.srcObject=camera;
    }catch{box.querySelector('[role=alert]').textContent=box.dataset.cameraError;}
  }
  if(event.target.closest('[data-capture]') && video.videoWidth){
    const frame=document.createElement('canvas');
    frame.width=video.videoWidth;
    frame.height=video.videoHeight;
    frame.getContext('2d').drawImage(video,0,0);
    frame.toBlob(blob=>upload(box,[blob]),'image/jpeg',0.95);
    stopCamera();
    screen.hidden=true;
  }
});
document.addEventListener('change', event=>{
  const input=event.target;
  if(input.matches('[data-upload] input[type=file]')){
    upload(input.closest('[data-upload]'),Array.from(input.files));
    input.value='';
  }
});
for(const name of ['dragover','dragleave','drop']){
  document.addEventListener(name,event=>{
    event.preventDefault();
    const box=event.target.closest('[data-upload]');
    if(!box)return;
    box.classList.toggle('over',name==='dragover');
    if(name==='drop')upload(box,Array.from(event.dataTransfer.files));
  });
}
