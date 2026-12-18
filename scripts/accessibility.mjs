import {withRegister} from './window.mjs';
import {readFileSync} from 'node:fs';
import {randomUUID} from 'node:crypto';
import assert from 'node:assert/strict';

const axe=readFileSync('node_modules/axe-core/axe.min.js','utf8');
await withRegister(async page=>{
  const violations=new Map();
  const idle=()=>page.waitForSelector('#root:not(.busy)');
  const act=async(a,k)=>{
    await page.locator('[data-act="'+a+'"]'+(k?'[data-key="'+k+'"]':'')).first().click();
    await idle();
  };
  const test=async name=>{
    await page.evaluate(()=>Promise.all(document.getAnimations().map(a=>a.finished.catch(()=>{}))));
    const issues=await page.evaluate(async()=>{
      const {violations}=await axe.run(document,{runOnly:{
        type:'tag',values:['wcag2a','wcag2aa','wcag21a','wcag21aa','wcag22aa']
      },resultTypes:['violations']});
      return violations.flatMap(v=>v.nodes.map(n=>[v.id,n.target.join(' '),n.failureSummary]));
    });
    for(const [rule,selector,reason] of issues){
      const key=[rule,reason].join(' ');
      if(!violations.has(key))violations.set(key,[name,selector]);
    }
  };
  await page.waitForSelector('.welcome-box');
  await page.evaluate(axe);
  await test('setup');
  await page.evaluate(password=>window.__TAURI__.core.invoke('request',{action:'setup',
    data:{username:'owner',display_name:'Owner',business:'Orchid Market',code:'USD',symbol:'$',language:'en',decimals:2,item:'Tea',price:350,table:'Window',password}
  }),randomUUID());
  await page.reload();
  await page.waitForSelector('.workspace');
  await idle();
  await page.evaluate(axe);
  for(const [language,theme] of [['en','light'],['ar','dark']]){
    await page.locator('[name=locale]').selectOption(language);
    await idle();
    if(await page.locator('html').getAttribute('data-theme')!==theme)await act('theme');
    for(const key of ['dashboard','pos','orders','tables','catalog','employees','attendance','payroll','reports','users','audit','settings']){
      await act('navigate',key);
      if(key==='pos')await act('add_item');
      await test(language+' '+key);
      if(key==='pos'){
        await act('pay');
        await test(language+' payment');
        await act('close');
      }
      if(key==='catalog'){
        await act('new_record','item');
        await test(language+' item');
        await act('close');
      }
      if(key==='settings'){
        for(const tab of ['policy','appearance','backup']){
          await act('tab',tab);
          await test(language+' '+tab);
        }
      }
    }
    console.log(language,theme,'checked');
  }
  for (const [issue,[name,selector]] of violations) console.error(name,selector,issue);
  assert.equal(violations.size,0);
  console.log('No automated WCAG A or AA violations in tested views');
});
