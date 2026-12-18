import {withRegister} from './window.mjs';
import {execFileSync} from 'node:child_process';
import {randomUUID} from 'node:crypto';
import assert from 'node:assert/strict';

const measure=pid=>JSON.parse(execFileSync('powershell.exe',['-NoProfile','-ExecutionPolicy','Bypass','-File','scripts/memory.ps1','-RegisterId',String(pid)],{encoding:'utf8',windowsHide:true}));
const summarise=samples=>{
  const sorted=samples.slice().sort((a,b)=>a-b);
  const pct=p=>Number(sorted[Math.ceil(sorted.length*p)-1].toFixed(1));
  return {count:samples.length,medianMs:pct(.5),p95Ms:pct(.95),maxMs:pct(1)};
};
await withRegister(async(page,root,child)=>{
  await page.waitForSelector('.welcome-box');
  await page.evaluate(async password=>{
    const call=(action,data={})=>window.__TAURI__.core.invoke('request',{action,data});
    await call('setup',{username:'owner',password,display_name:'Owner',business:'Orchid Market',code:'USD',symbol:'$',language:'en',decimals:2});
    const category=await call('record_save',{kind:'category',data:{name:{en:'Coffee',ar:'قهوة'},color:'#a86342'}});
    for(let i=1;i<=120;i++){
      const data={name:{en:'Coffee '+i,ar:'قهوة '+i},sku:'C-'+i,barcode:'7490000'+i,category:category.id,prices:{USD:250+i},stock:100,track:true};
      await call('record_save',{kind:'item',data});
    }
  },randomUUID());
  await page.reload();
  await page.waitForSelector('.workspace');
  await page.locator('.sidebar [data-act=navigate][data-key=pos]').click();
  await page.waitForSelector('.product');
  await page.waitForTimeout(700);
  const memory=measure(child.pid);
  const times=await page.evaluate(async()=>{
    const get=s=>document.querySelector(s);
    const frame=()=>new Promise(r=>requestAnimationFrame(r));
    const time=async(operation,finished)=>{
      await frame();
      const start=performance.now();
      operation();
      do{
        await frame();
        if(performance.now()-start>2000)throw Error('Action timed out '+get('.notice.error').textContent);
      }while(get('#root.busy') || !finished());
      return performance.now()-start;
    };
    const qty=()=>Number(get('.stepper strong')?.textContent||0);
    const output={add:[],quantity:[],scan:[],checkout:[],checkoutIpc:[]};
    const native=window.invokeRegister;
    window.invokeRegister=async(action,input)=>{
      const start=performance.now();
      const result=await native(action,input);
      if(action==='checkout')output.checkoutIpc.push(performance.now()-start);
      return result;
    };
    for(let i=0;i<20;i++){
      let old=qty();
      output.add.push(await time(()=>get('.product').click(),()=>qty()===old+1));
      old=qty();
      output.quantity.push(await time(()=>get('[data-act=plus]').click(),()=>qty()===old+1));
      const previous=get('.amount-due').textContent;
      output.scan.push(await time(()=>{
        const field=get('#scan');
        field.value='7490000120';
        field.form.requestSubmit();
      },()=>get('.amount-due').textContent!==previous));
      get('[data-act=pay]').click();
      const opened=performance.now();
      while(!get('dialog[open] [name=tendered]')){
        if(performance.now()-opened>2000)throw Error('Payment dialog did not open');
        await frame();
      }
      output.checkout.push(await time(()=>get('dialog [type=submit]').click(),()=>!!get('.receipt-paper')));
      await time(()=>get('dialog [data-act=close]').click(),()=>!get('dialog[open]'));
    }
    return output;
  });
  const sales=await page.evaluate(()=>window.__TAURI__.core.invoke('request',{action:'orders',data:{status:'paid'}}));
  assert.equal(sales.rows.length,20);
  for(const row of sales.rows)assert.equal(row.total,872);
  console.log(JSON.stringify({memory,timings:Object.fromEntries(Object.entries(times).map(([key,samples])=>[key,summarise(samples)]))},null,2));
});
