'use strict';
const {test} = require('node:test');
const assert = require('node:assert/strict');
const {readFileSync} = require('node:fs');
const {join} = require('node:path');
const {JSDOM} = require('jsdom');
const html=readFileSync(join(__dirname,'../ui/index.html'),'utf8');
const script=readFileSync(join(__dirname,'../ui/app.js'),'utf8');
const flush=async()=>{ for(let i=0;i<12;i++) await new Promise(resolve=>setImmediate(resolve)); };

function setup(state) {
  const dom=new JSDOM(html,{url:'http://localhost/',runScripts:'outside-only'});
  const w=dom.window; state.timers={}; w.setInterval=(fn,ms)=>{ state.timers[ms]=fn; return 0; }; Object.defineProperty(w.document,'visibilityState',{value:'visible',configurable:true});
  const device={id:'d',ip:'10.0.0.2',mac:'02:00:00:00:00:01',observed:true,last_seen_ms:1000,label:'Equipo',hostname:null,last_event:'reachable',last_event_ms:2000};
  const invoke=async (cmd,args={})=>{
    switch(cmd) {
      case 'open_database': { const recovered=state.running?1:0; state.running=false; return recovered; }
      case 'export_probes': state.export=args; return 2;
      case 'get_settings': return state.settings || {interval_secs:60,timeout_ms:1000,rate_per_second:10,threshold:3,retention_days:0,concurrency:1};
      case 'update_settings': state.settings=args.settings; return null;
      case 'capabilities': return {icmp:true,discovery:true};
      case 'interfaces': return [{id:'fixture',address:'10.0.0.1',prefix:24}];
      case 'networks': return [{id:'n',interface:'fixture',cidr:'10.0.0.0/24'}];
      case 'devices': return [{...device,current_state:state.currentState || 'unknown'}];
      case 'alerts': return state.read ? [] : [{id:'1',device:'Equipo',kind:'reachable',occurred_at_ms:2000,read_at_ms:null}];
      case 'network_summary': return {observed:1,manual:0,unread:state.read?0:1};
      case 'acknowledge': state.read=true; return true;
      case 'job_status': return {state:state.running?'running':'cancelled',message:state.running?'En curso':'Detenido'};
      case 'device_report': state.lastReport=args; return {metrics:[{method:'ICMP',responses:2,average_ms:5,icmp_loss:0}],history:[],has_more:false};
      case 'latency_series': return [{at_ms:1000,latency_ms:4},{at_ms:2000,latency_ms:6}];
      case 'prepare_job': state.preview=args.request; return {token:'token',summary:'Interfaz fixture; ICMP; 10.0.0.2'};
      case 'confirm_job': assert.equal(args.response,'SI'); assert.equal(args.token,'token'); state.running=true; state.starts++; return null;
      case 'stop_job': state.running=false; return null;
      default: throw new Error(`Comando inesperado: ${cmd}`);
    }
  };
  w.__TAURI__={core:{invoke}}; w.eval(script);
  const $=id=>w.document.getElementById(id);
  return {w,$,dom};
}
async function open(ui) {
  ui.$('path').value='/fixture.sqlite';
  const submitter=ui.$('open-form').querySelector('[type=submit]');
  ui.$('open-form').dispatchEvent(new ui.w.SubmitEvent('submit',{bubbles:true,cancelable:true,submitter}));
  await flush();
}

test('sesión simulada: inventario, gráfica, autorización, parada y recuperación',async()=>{
  const state={running:false,starts:0,read:false};
  const first=setup(state); await open(first);
  assert.equal(first.$('summary-observed').textContent,'1');
  assert.equal(first.$('summary-unread').textContent,'1');
  assert.match(first.$('topology-nodes').textContent,/Equipo/);
  const topologyName=first.$('topology-nodes').querySelector('button').getAttribute('aria-label');
  assert.match(topologyName,/Equipo · 10\.0\.0\.2/); assert.match(topologyName,/Observado/); assert.match(topologyName,/Sin resultado reciente/);
  assert.match(first.$('inventory-rows').querySelector('button').getAttribute('aria-label'),/Equipo · 10\.0\.0\.2/);
  first.$('inventory-rows').querySelector('button').click(); await flush();
  assert.match(first.$('metrics-content').textContent,/ICMP/);
  assert.equal(first.$('latency-content').querySelectorAll('circle').length,2);
  const checkbox=first.$('devices').querySelector('input'); checkbox.checked=true;
  first.$('monitor').click(); await flush();
  assert.equal(first.$('authorization').hidden,false);
  assert.deepEqual(Array.from(state.preview.devices),['d']);
  assert.equal(state.starts,0);
  first.$('confirmation').value='SI'; first.$('authorization-form').dispatchEvent(new first.w.Event('submit',{bubbles:true,cancelable:true})); await flush();
  assert.equal(state.starts,1); assert.equal(first.$('summary-stop').disabled,false);
  first.$('summary-stop').click(); await flush();
  assert.equal(state.running,false); assert.equal(first.$('summary-stop').disabled,true);
  const acknowledge=first.$('alerts').querySelector('button'); acknowledge.click(); await flush();
  assert.equal(first.$('summary-unread').textContent,'0');
  state.running=true; first.dom.window.close();
  const reopened=setup(state); await open(reopened);
  assert.equal(reopened.$('recovery-message').hidden,false);
  assert.match(reopened.$('recovery-message').textContent,/1 trabajos interrumpidos/);
  assert.equal(state.starts,1); assert.equal(state.running,false);
  assert.match(reopened.$('inventory-rows').textContent,/Equipo/);
  reopened.dom.window.close();
});


test('configuración persiste y el diálogo devuelve el foco al control que lo abrió',async()=>{
  const state={running:false,starts:0,read:false};
  const ui=setup(state); await open(ui);
  ui.$('interval').value='90'; ui.$('rate').value='4';
  ui.$('settings-form').dispatchEvent(new ui.w.Event('submit',{bubbles:true,cancelable:true})); await flush();
  assert.equal(state.settings.interval_secs,90); assert.equal(state.settings.rate_per_second,4);
  ui.$('devices').querySelector('input').checked=true; ui.$('monitor').click(); await flush();
  assert.equal(ui.$('authorization').getAttribute('role'),'dialog');
  assert.equal(ui.w.document.activeElement,ui.$('confirmation'));
  ui.$('authorization').dispatchEvent(new ui.w.KeyboardEvent('keydown',{key:'Escape',bubbles:true}));
  assert.equal(ui.w.document.activeElement,ui.$('monitor'));
  ui.dom.window.close();
  const reopened=setup(state); await open(reopened);
  assert.equal(reopened.$('interval').value,'90'); assert.equal(reopened.$('rate').value,'4');
  reopened.dom.window.close();
});


test('exportar valida fechas y conserva el rango seleccionado',async()=>{
  const state={running:false,starts:0,read:false}; const ui=setup(state); await open(ui);
  ui.$('export-from').value='2026-02-30 00:00'; ui.$('export-until').value='2026-03-01 00:00';
  const submitter=ui.$('export-form').querySelector('button');
  ui.$('export-form').dispatchEvent(new ui.w.SubmitEvent('submit',{bubbles:true,cancelable:true,submitter})); await flush();
  assert.equal(state.export,undefined); assert.match(ui.$('export-message').textContent,/válido/);
  ui.$('export-from').value='2026-02-01 00:00';
  ui.$('export-form').dispatchEvent(new ui.w.SubmitEvent('submit',{bubbles:true,cancelable:true,submitter})); await flush();
  assert.equal(state.export.network,'n'); assert.ok(state.export.fromMs<state.export.untilMs);
  assert.match(ui.$('export-message').textContent,/2 sondeos/); ui.dom.window.close();
});

test('la actualización conserva el foco y reconocer devuelve el foco a la actividad',async()=>{
  const state={running:false,starts:0,read:false}; const ui=setup(state); await open(ui);
  const button=ui.$('alerts').querySelector('button'); button.focus();
  ui.$('refresh').click(); await flush();
  const updated=ui.$('alerts').querySelector('button');
  assert.notEqual(updated,button); assert.equal(ui.w.document.activeElement,updated);
  updated.click(); await flush();
  assert.equal(state.read,true); assert.equal(ui.w.document.activeElement,ui.$('activity-title'));
  assert.equal(ui.$('count').getAttribute('role'),'status');
  assert.equal(ui.$('alerts').parentElement.hasAttribute('aria-live'),false);
  ui.dom.window.close();
});


test('el filtro temporal mantiene límites estables y reinicia el cursor',async()=>{
  const state={running:false,starts:0,read:false}; const ui=setup(state); await open(ui);
  ui.$('inventory-rows').querySelector('button').click(); await flush();
  assert.equal(state.lastReport.fromMs,0);
  ui.$('history-period').value='7'; ui.$('history-period').dispatchEvent(new ui.w.Event('change',{bubbles:true})); await flush();
  assert.equal(state.lastReport.untilMs-state.lastReport.fromMs,7*86400000); assert.equal(state.lastReport.after,'0');
  const {fromMs,untilMs}=state.lastReport; ui.$('history-kind').value='events'; ui.$('history-kind').dispatchEvent(new ui.w.Event('change',{bubbles:true})); await flush();
  assert.equal(state.lastReport.fromMs,fromMs); assert.equal(state.lastReport.untilMs,untilMs); assert.equal(state.lastReport.kind,'events');
  ui.dom.window.close();
});


test('resultados recientes se actualizan sin perder selección ni foco',async()=>{
  const state={running:false,starts:0,read:false}; const ui=setup(state); await open(ui);
  assert.match(ui.$('inventory-rows').textContent,/Sin resultado reciente/);
  const check=ui.$('devices').querySelector('input'); check.checked=true;
  ui.$('monitor').click(); await flush(); ui.$('confirmation').value='SI';
  ui.$('authorization-form').dispatchEvent(new ui.w.Event('submit',{bubbles:true,cancelable:true})); await flush();
  const button=ui.$('inventory-rows').querySelector('button'); button.focus();
  state.currentState='response'; state.timers[5000](); await flush();
  assert.match(ui.$('inventory-rows').textContent,/Respuesta reciente/);
  assert.match(ui.$('topology-nodes').querySelector('button').getAttribute('aria-label'),/Respuesta reciente/);
  assert.equal(ui.w.document.activeElement,ui.$('inventory-rows').querySelector('button'));
  assert.equal(ui.$('devices').querySelector('input').checked,true);
  state.currentState='no_response'; state.timers[5000](); await flush();
  assert.match(ui.$('inventory-rows').textContent,/Sin respuesta reciente/);
  assert.doesNotMatch(ui.$('inventory-rows').textContent,/Desconectado/);
  state.currentState='local_error'; state.timers[5000](); await flush();
  assert.match(ui.$('inventory-rows').textContent,/Error local reciente/);
  state.currentState='unknown'; ui.$('summary-stop').click(); await flush();
  assert.match(ui.$('inventory-rows').textContent,/Sin resultado reciente/);
  assert.equal(ui.$('devices').querySelector('input').checked,true); ui.dom.window.close();
});
