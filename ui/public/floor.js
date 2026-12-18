// Store positions relative to the usable area, including the tile dimensions.
export function floorControls(callback){
  let drag;
  let moved=false;
  document.addEventListener('pointerdown', event=>{
    const tile=event.target.closest('.dining-table.movable');
    if(!tile || !event.isPrimary || event.button!==0)return;
    const bounds=tile.getBoundingClientRect();
    drag={tile,area:tile.parentElement.getBoundingClientRect(),bounds,x:event.clientX,y:event.clientY};
    moved=false;
    tile.setPointerCapture(event.pointerId);
  });
  document.addEventListener('pointermove',event=>{
    if(!drag || !event.isPrimary)return;
    const {tile,bounds,area,x,y}=drag;
    if(!moved && Math.hypot(event.clientX-x,event.clientY-y)<6)return;
    moved=true;
    const clamp=n=>Math.min(1,Math.max(0,n));
    const left=clamp((bounds.left-area.left+event.clientX-x)/(area.width-bounds.width));
    const top=clamp((bounds.top-area.top+event.clientY-y)/(area.height-bounds.height));
    const rtl=document.documentElement.dir==='rtl';
    const inline=rtl?1-left:left;
    tile.style.setProperty('--x',inline*100+'%');
    tile.style.setProperty('--dx',(rtl?inline:-inline)*100+'%');
    tile.style.setProperty('--y',top*100+'%');
    tile.classList.add('dragging');
    drag.coords=[tile.dataset.key,Math.round(inline*1000),Math.round(top*1000)];
  });
  document.addEventListener('pointerup',event=>{
    if(!drag||!event.isPrimary)return;
    const {tile,coords}=drag;
    drag=undefined;
    tile.classList.remove('dragging');
    if(coords)callback('position',coords.join(','));
    setTimeout(()=>{moved=false;},0);
  });
  document.addEventListener('pointercancel',()=>{
    if(drag)drag.tile.classList.remove('dragging');
    drag=undefined;
    moved=false;
  });
  document.addEventListener('click',event=>{
    if(moved && event.target.closest('.movable')){
      event.preventDefault();
      event.stopImmediatePropagation();
      moved=false;
    }
  },true);
}
