import init from './pos.js';
import './media.js';
import './output.js';
import {floorControls} from './floor.js';
window.transactionToken = () => crypto.randomUUID();
window.paymentPreview = (label,value) => {
  const row = document.querySelector('.change-preview');
  if(row){row.firstElementChild.textContent=label;row.lastElementChild.textContent=value;}
};

document.addEventListener('input',event=>{
  if(!event.target.matches('.translation-filter')) return;
  const query=event.target.value.toLocaleLowerCase();
  for(const field of document.querySelectorAll('[data-search]')){
    field.hidden=!field.dataset.search.toLocaleLowerCase().includes(query);
  }
});

document.addEventListener('click', event => {
  const key = event.target.closest('.pin-pad [data-digit]');
  if (!key || document.querySelector('#root.busy')) return;
  const field = key.form.elements.secret;
  const digit = key.dataset.digit;
  if (digit === 'clear') field.value = '';
  else if (digit === 'erase') field.value = field.value.slice(0,-1);
  else if (field.value.length < field.maxLength) field.value += digit;
  field.focus({preventScroll:true});
  field.dispatchEvent(new Event('input',{bubbles:true}));
});

document.addEventListener('input', event => {
  const field = event.target;
  if (!event.isComposing && field.matches('.signin-form [name=secret][maxlength="4"]') &&
      /^[0-9٠-٩۰-۹]{4}$/.test(field.value)) field.form.requestSubmit();
});

window.invokeRegister = async (action, input) => {
  const data = JSON.parse(input);
  if (action === 'login' || action === 'unlock') {
    const secret = document.querySelector('.signin-form [name=secret]');
    if (secret) {
      secret.value = '';
      secret.focus({preventScroll:true});
    }
  }
  const result = await window.__TAURI__.core.invoke('request', {action,data});
  return JSON.stringify(result);
};

window.registerForm = target => {
  const form = target.closest('form');
  if (!form) return '{}';
  const values = Object.fromEntries(new FormData(form));
  for (const node of form.querySelectorAll('input[type=checkbox]:enabled')) {
    values[node.name] = node.checked;
  }
  return JSON.stringify(values);
};

window.registerClock = seconds => {
  const time = seconds ? new Date(seconds * 1000) : new Date();
  const local = new Date(time.getTime() - time.getTimezoneOffset() * 60000);
  return local.toISOString().slice(0,16).replace('T',' ');
};

const systemTheme = matchMedia('(prefers-color-scheme: dark)');
let followSystem = true;
window.isDarkTheme = () => document.documentElement.dataset.theme === 'dark';
window.selectSearch = () => requestAnimationFrame(() => {
  if (document.querySelector('dialog[open]')) return;
  const field = document.getElementById('scan');
  field?.focus({preventScroll:true});
  field?.select();
});
window.currentSearch = query => {
  const field = document.getElementById('scan');
  if (!field || document.activeElement !== field || field.value.trim() !== query || document.querySelector('dialog[open]')) return false;
  const {selectionStart,selectionEnd,value} = field;
  requestAnimationFrame(() => {
    const fresh = document.getElementById('scan');
    if (fresh && fresh !== field && fresh.value === query) {
      fresh.value = value;
      fresh.setSelectionRange(selectionStart,selectionEnd);
    }
  });
  return true;
};

// Replacing translated markup must preserve the operator's unfinished input.
// Restore on the DOM update. A delayed animation frame could overwrite newer input.
window.keepFormState = () => {
  const scope = document.querySelector('#entry, .content');
  if (!scope) return;
  const forms = () => [...scope.querySelectorAll('form')];
  const state = forms().map(form => ({
    kind: form.dataset.form,
    controls: [...form.elements].map(el => {
      if (!el.name || el.type === 'file' || el.name === 'locale' ||
          (form.dataset.form === 'wizard' && el.name === 'language')) return null;
      return {name:el.name, type:el.type, value:el.value, checked:el.checked};
    })
  }));
  const rendered = new MutationObserver(() => {
    rendered.disconnect();
    forms().forEach((form,i) => {
      if (!state[i] || form.dataset.form !== state[i].kind) return;
      [...form.elements].forEach((node,j) => {
        const old = state[i].controls[j];
        if (!old || node.name !== old.name || node.type !== old.type) return;
        if (node.type === 'checkbox' || node.type === 'radio') node.checked = old.checked;
        else node.value = old.value;
      });
    });
  });
  rendered.observe(scope,{childList:true,subtree:true});
  requestAnimationFrame(() => rendered.disconnect());
};

window.registerListen = callback => {
  systemTheme.addEventListener('change', event => {
    if (!followSystem) return;
    document.documentElement.dataset.theme = event.matches ? 'dark' : 'light';
    callback('system_theme','');
  });
  let searchTimer;
  document.addEventListener('input', event => {
    const field = event.target;
    if (field.id !== 'scan') return;
    clearTimeout(searchTimer);
    if (event.isComposing) return;
    const value = field.value;
    searchTimer = setTimeout(() => {
      if (field.isConnected && field === document.activeElement && value === field.value)
        callback('live_search', value);
    }, 135);
  });
  document.addEventListener('submit', () => clearTimeout(searchTimer), true);
  floorControls(callback);
  let active = false;
  for (const name of ['pointerdown','keydown','wheel','input','pointermove']) {
    document.addEventListener(name, event => { if(event.isTrusted) active = true; }, {passive:true});
  }
  setInterval(() => { callback(active ? 'touch' : 'heartbeat',''); active=false; }, 5000);
  setInterval(() => callback('refresh',''),30000);
  document.addEventListener('keydown', event => {
    const scan=document.querySelector('#scan');
    if(event.key === 'Enter') clearTimeout(searchTimer);
    if(scan && !document.querySelector('dialog[open]') && ['F2','F4','F6','F8'].includes(event.key)){
      event.preventDefault();
      if(event.key==='F2')window.selectSearch();
      else callback({F4:'hold',F6:'send_order',F8:'pay'}[event.key],'');
      return;
    }
    if(event.ctrlKey && event.key.toLowerCase()==='l') {
      event.preventDefault();
      callback('lock','');
    }
  });
  document.querySelector('dialog')?.addEventListener('cancel', event => {
    event.preventDefault();
    callback('close','');
  });
};

window.registerTheme = (language,rtl,theme,options) => {
  const root = document.documentElement;
  root.dir = rtl ? 'rtl' : 'ltr';
  root.lang = language;
  const prefs = JSON.parse(options) || {};
  const selected = theme && theme !== 'system' ? theme : prefs.theme || 'system';
  followSystem = selected === 'system';
  root.dataset.theme = followSystem ? (systemTheme.matches ? 'dark':'light') : selected;
  root.classList.toggle('still',!!prefs.reduce_motion);
  root.dataset.accent = prefs.accent || 'violet';
};

window.registerDialog = show => {
  const modal = document.querySelector('dialog');
  if (!modal) return;
  if (show) {
    if(!modal.open) modal.showModal();
    modal.scrollTop = 0;
    requestAnimationFrame(() => modal.querySelector('input:not([type=hidden]),select')?.focus({preventScroll:true}));
  } else modal.close();
};
window.focusControl = selector => requestAnimationFrame(() => {
  if(!document.querySelector('dialog[open]'))document.querySelector(selector)?.focus({preventScroll:true});
});
window.toggleSecret = target => {
  const field = target.closest('.input-wrap').querySelector('input');
  field.type = field.type==='password' ? 'text' : 'password';
};

const reducedMotion = matchMedia('(prefers-reduced-motion: reduce)');
document.addEventListener('click', event => {
  if (!event.target.closest('[data-act=navigate]')) return;
  const section = document.querySelector('.content');
  if (!section) return;
  section.scrollTop = 0;
  if (!reducedMotion.matches && !document.documentElement.classList.contains('still')) {
    section.animate([{opacity:.55,translate:'0 4px'}, {opacity:1,translate:'0 0'}],
      {duration:165, easing:'ease-out'});
  }
});

await init();
