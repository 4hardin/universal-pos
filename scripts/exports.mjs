import {withRegister} from './window.mjs';
import {readFileSync,readdirSync} from 'node:fs';
import {join} from 'node:path';
import assert from 'node:assert/strict';

await withRegister(async(page,root)=>{
  await page.waitForSelector('.welcome-box');
  await page.evaluate(async ()=>{
    const call=(action,data={})=>window.__TAURI__.core.invoke('request',{action,data});
    await call('setup',{business_mode:'retail',pin:'1458',display_name:'Owner',business:'Orchid Market',code:'USD',symbol:'$',decimals:2,language:'en'});
    const cfg=await call('config');
    const today=window.registerClock(0).slice(0,10);
    for(let n=1;n<=61;n++){
      const employee=await call('record_save',{kind:'employee',data:{name:{en:'Staff '+n},role:'Manager',hire_date:today}});
      await call('reward',{employee:employee.id,day:today,kind:'bonus',amount:100,reason:'Monthly reward'});
    }
    const kind=name=>cfg.records.find(r=>r.kind===name).id;
    for(let n=1;n<=35;n++){
      const item=await call('record_save',{kind:'item',data:{name:{en:'Product '+n,ar:'منتج '+n},sku:'SKU-'+n,prices:{USD:n*100}}});
      const sale={token:crypto.randomUUID(),currency:cfg.base,order_type:kind('order_type'),lines:[{item:item.id,quantity:1,price:n*100}]};
      await call('checkout',{cart:sale,expected_total:n*100,mode:'paid',payments:[{method:kind('method'),amount:n*100,tendered:n*100}]});
    }
  });
  await page.reload();
  await page.waitForSelector('.workspace');
  await page.evaluate(()=>{
    const observer=new MutationObserver(records=>{
      for(const record of records)for(const element of record.addedNodes){
        if(element.id==='print-job')window.lastPrint={
          people:element.querySelectorAll('tbody tr').length,
          products:element.querySelectorAll('.groups:first-child .group-row').length,
          text:element.textContent
        };
      }
    });
    observer.observe(document.body,{childList:true});
  });
  const act=async(name,key)=>{
    await page.locator('[data-act="'+name+'"]'+(key?'[data-key="'+key+'"]':'')).first().click();
    await page.waitForSelector('#root:not(.busy)');
    assert.equal(await page.locator('.notice.error').textContent(),'');
  };
  const folder=join(root,'roaming','Universal POS','Exports');
  const output=(name,ext)=>readFileSync(join(folder,readdirSync(folder).find(f=>f.startsWith(name+'-')&&f.endsWith('.'+ext))));
  await act('navigate','payroll');
  assert.equal(await page.locator('tbody tr').count(),50);
  assert.match(await page.locator('.stat-grid').textContent(),/61.00/);
  await act('paginate','1');
  assert.equal(await page.locator('tbody tr').count(),11);
  assert.match(await page.locator('.stat-grid').textContent(),/61.00/);
  await act('csv');
  await act('pdf');
  assert.equal((await page.evaluate(()=>window.lastPrint)).people,61);
  assert.equal(output('payroll','csv').toString().trim().split('\n').length,62);
  assert.equal(output('payroll','pdf').subarray(0,4).toString(),'%PDF');
  console.log('Payroll from page 2 contains all 61 employees and period totals');
  await act('navigate','reports');
  await page.locator('[name=item_query]').fill('SKU-1');
  await page.locator('[data-form=run_report] [type=submit]').click();
  await page.waitForSelector('#root:not(.busy)');
  assert.equal(await page.locator('.groups:first-child .group-row').count(),11);
  await act('navigate','reports');
  await act('csv');
  await act('pdf');
  const chart=await page.evaluate(()=>window.lastPrint);
  assert.equal(chart.products,35);
  assert.match(chart.text,/Product 1/);
  assert.doesNotMatch(chart.text,/Sales by order type/);
  assert.doesNotMatch(output('report','csv').toString(),/Sales by order type/);
  assert.match(output('report','csv').toString(),/Product 35/);
  assert.equal(output('report','pdf').subarray(0,4).toString(),'%PDF');
  console.log('Filter, full 35-item sales breakdown, CSV and PDF passed');
});
