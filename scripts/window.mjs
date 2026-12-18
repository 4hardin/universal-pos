import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdtempSync, mkdirSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { createServer } from 'node:net';
import { setTimeout as delay } from 'node:timers/promises';
import { chromium } from 'playwright-core';

// A disposable WebView2 profile and loopback debugging port belong solely to this child.
export async function withRegister(scenario, profile) {
  const root = profile ?? mkdtempSync(resolve('target/acceptance-'));
  const socket = createServer();
  socket.listen(0, '127.0.0.1');
  await once(socket, 'listening');
  const {port} = socket.address();
  socket.close();
  const exe = resolve(process.env.POS_TEST_EXE || 'target/debug/universal-pos.exe');
  mkdirSync(join(root, 'roaming'), {recursive:true});
  const child = spawn(exe, [], {
    windowsHide: true,
    stdio: ['ignore','pipe','pipe'],
    env: {
      ...process.env,
      APPDATA: join(root,'roaming'),
      WEBVIEW2_USER_DATA_FOLDER: join(root,'webview'),
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--remote-debugging-port='+port
    }
  });
  child.stderr.pipe(process.stderr);
  child.stdout.pipe(process.stdout);
  let browser;
  try {
    const endpoint = 'http://127.0.0.1:'+port;
    for (let i=0; i<160; i++) {
      if (child.exitCode !== null) throw Error('Register exited '+child.exitCode);
      const response = await fetch(endpoint+'/json/list').catch(() => null);
      if (response?.ok && (await response.json()).length) break;
      await delay(125);
    }
    browser = await chromium.connectOverCDP(endpoint, {timeout:8000});
    const ctx = browser.contexts()[0];
    const page = ctx.pages()[0] ?? await ctx.waitForEvent('page');
    page.setDefaultTimeout(8000);
    page.on('pageerror', e => console.error('WebView2 error', e));
    page.on('console', msg => { if (['warning','error'].includes(msg.type())) console.error(msg.text()) });
    await scenario(page, root, child);
  } finally {
    await browser?.close().catch(() => {});
    if(child.exitCode === null && child.signalCode === null){
      const exited=once(child,'exit');
      child.kill();
      await exited;
    }
  }
  return root;
}
