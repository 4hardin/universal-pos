import {withRegister} from './window.mjs';
import {randomUUID} from 'node:crypto';
import assert from 'node:assert/strict';

await withRegister(async page=>{
  const secret=randomUUID();
  const call=(action,data={})=>page.evaluate(([action,data])=>window.__TAURI__.core.invoke('request',{action,data}),[action,data]);
  await page.waitForSelector('.welcome-box');
  await call('setup',{username:'owner',password:secret,display_name:'Owner',business:'Test',language:'en',code:'USD',symbol:'$',decimals:2,item:'Sample',price:100});
  const policy=(await call('config')).policy;
  await call('settings_save',{key:'policy',value:{...policy,idle_minutes:1}});
  await page.reload();
  await page.waitForSelector('.workspace');
  await page.locator('.sidebar [data-key=pos]').click();
  await page.locator('.product').click();
  await page.waitForSelector('.cart-line');
  const start=Date.now();
  await page.waitForSelector('form[data-form=unlock]',{timeout:85000});
  const seconds=(Date.now()-start)/1000;
  assert(seconds>=54);
  assert.equal(await page.locator('.workspace').count(),0);
  assert.equal(await call('config').then(()=>false,e=>e==='locked'),true);
  await page.locator('[name=secret]').fill(secret);
  await page.locator('form [type=submit]').click();
  await page.waitForSelector('.cart-line');
  console.log('Idle lock after '+seconds.toFixed(1)+' seconds, native denial and cart recovery passed');
});
