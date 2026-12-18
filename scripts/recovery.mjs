import {withRegister} from './window.mjs';
import {once} from 'node:events';
import assert from 'node:assert/strict';
import {randomUUID} from 'node:crypto';
import {readdirSync,readFileSync} from 'node:fs';
import {join} from 'node:path';

const secret=randomUUID();
const call=(page,action,data={})=>page.evaluate(([action,data])=>window.__TAURI__.core.invoke('request',{action,data}),[action,data]);
const root=await withRegister(async(page,root,child)=>{
  await page.waitForSelector('.welcome-box');
  await call(page,'setup',{username:'owner',display_name:'Owner',business:'Orchid Market',password:secret,code:'USD',symbol:'$',decimals:2,language:'en',item:'Tea',price:500});
  await page.reload();
  const click=async(name,key)=>{
    await page.locator('[data-act="'+name+'"]'+(key ? '[data-key="'+key+'"]':'')).first().click();
    await page.waitForSelector('#root:not(.busy)');
  };
  await click('navigate','settings');
  await click('tab','backup');
  await click('backup_create');
  const path=join(root,'roaming','Universal POS','Backups');
  const zip=readdirSync(path).find(f=>f.endsWith('-manual.zip'));
  assert.equal(readFileSync(join(path,zip)).subarray(0,2).toString(),'PK');
  await call(page,'record_save',{kind:'item',data:{name:{en:'After snapshot'},prices:{USD:100}}});
  assert.equal((await call(page,'records',{kind:'item'})).rows.length,2);
  await click('restore',zip);
  await page.locator('dialog [name=secret]').fill('bad password');
  await page.locator('dialog [type=submit]').click();
  await page.waitForSelector('.dialog-error:not(:empty)');
  assert.equal(child.exitCode,null);
  await page.locator('dialog [name=secret]').fill(secret);
  const exited=once(child,'exit',{signal:AbortSignal.timeout(18000)});
  await page.locator('dialog [type=submit]').click().catch(e=>{
    if(!e.message.includes('has been closed'))throw e;
  });
  assert.equal((await exited)[0],0);
  assert(readdirSync(path).some(f=>f.endsWith('-safety.zip')));
});
await withRegister(async page=>{
  await page.waitForSelector('[data-form=login]');
  await page.locator('[name=username]').fill('owner');
  await page.locator('[name=secret]').fill(secret);
  await page.locator('form [type=submit]').click();
  await page.waitForSelector('.workspace');
  const result=await call(page,'records',{kind:'item'});
  assert.equal(result.rows.length,1);
  assert.equal(result.rows[0].data.name.en,'Tea');
  assert((await call(page,'audit')).some(e=>e.action==='restore'));
  console.log('Settings backup, password check, safety copy, restore, restart and audit passed');
},root);
