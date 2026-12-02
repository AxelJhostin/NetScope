'use strict';
const {test} = require('node:test');
const assert = require('node:assert/strict');
const {readFileSync} = require('node:fs');
const {join} = require('node:path');
const {JSDOM} = require('jsdom');
const axe = require('axe-core');
const html=readFileSync(join(__dirname,'../ui/index.html'),'utf8');
const script=readFileSync(join(__dirname,'../ui/app.js'),'utf8');
const style=readFileSync(join(__dirname,'../ui/style.css'),'utf8');
const flush=async()=>{ for(let i=0;i<12;i++) await new Promise(resolve=>setImmediate(resolve)); };

function setup(state) {
  const dom=new JSDOM(html,{url:'http://localhost/',runScripts:'outside-only'});
  const w=dom.window; state.timers={}; w.setInterval=(fn,ms)=>{ state.timers[ms]=fn; return 0; }; Object.defineProperty(w.document,'visibilityState',{value:'visible',configurable:true});
  const stylesheet=w.document.createElement('style'); stylesheet.textContent=style; w.document.head.append(stylesheet);
  const device={id:'d',ip:'10.0.0.2',mac:'02:00:00:00:00:01',observed:true,last_seen_ms:1000,label:'Equipo',hostname:null,last_event:'reachable',last_event_ms:2000};
  const invoke=async (cmd,args={})=>{
    switch(cmd) {
      case 'open_database': { const recovered=state.running?1:0; state.running=false; return recovered; }
      case 'export_probes': state.export=args; return 2;
      case 'get_settings': return state.settings || {interval_secs:60,timeout_ms:1000,rate_per_second:10,threshold:3,retention_days:0,concurrency:1};
      case 'update_settings': state.settings=args.settings; return null;
      case 'capabilities': return {icmp:true,discovery:true};
      case 'interfaces': return [{id:'fixture',address:'10.0.0.1',prefix:24}];
      case 'networks': return state.networks || [{id:'n',interface:'fixture',cidr:'10.0.0.0/24'}];
      case 'devices': {
        if(state.devicesError) throw new Error('Inventario no disponible');
        if(state.pendingDevices) return state.pendingDevices;
        return (state.devicesByNetwork?.[args.network] || state.devices || [{current_state:state.currentState || 'unknown'}]).map(item=>({...device,...item}));
      }
      case 'alerts': return state.read ? [] : [{id:'1',device:'Equipo',kind:'reachable',occurred_at_ms:2000,read_at_ms:null}];
      case 'network_summary': return {observed:1,manual:0,unread:state.read?0:1};
      case 'acknowledge': state.read=true; return true;
      case 'job_status': return {state:state.running?'running':'cancelled',message:state.running?'En curso':'Detenido'};
      case 'device_report': state.lastReport=args; return {metrics:[{method:'ICMP',responses:2,average_ms:5,icmp_loss:0}],history:[],has_more:false};
      case 'latency_series': return [{at_ms:1000,latency_ms:4},{at_ms:2000,latency_ms:6}];
      case 'prepare_job': state.preview=args.request; return {token:'token',summary:'Interfaz fixture; ICMP; 10.0.0.2'};
      case 'confirm_job': assert.equal(args.response,'SI'); assert.equal(args.token,'token'); state.running=true; state.starts++; return state.pendingConfirmation || null;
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

async function start(ui) {
  ui.$('devices').querySelector('input').checked=true; ui.$('monitor').click(); await flush();
  ui.$('confirmation').value='SI';
  ui.$('authorization-form').dispatchEvent(new ui.w.Event('submit',{bubbles:true,cancelable:true})); await flush();
}
function counts(ui) { return ['response','no_response','local_error','unknown'].map(state=>ui.$(`summary-${state}`).textContent); }

test('resumen cuenta la red completa, distingue resultados y descarta vigencia al detener',async()=>{
  const state={running:false,starts:0,devices:[
    {id:'a',ip:'10.0.0.2',current_state:'response'},
    {id:'b',ip:'10.0.0.3',current_state:'no_response'},
    {id:'c',ip:'10.0.0.4',current_state:'local_error'},
    {id:'d',ip:'10.0.0.5',current_state:'unknown'}
  ]};
  const ui=setup(state); await open(ui);
  assert.deepEqual(counts(ui),['0','0','0','4']);
  await start(ui); assert.deepEqual(counts(ui),['1','1','1','1']);
  ui.$('inventory-filter').value='10.0.0.2'; ui.$('inventory-filter').dispatchEvent(new ui.w.Event('input'));
  assert.equal(ui.$('inventory-rows').children.length,1); assert.deepEqual(counts(ui),['1','1','1','1']);
  state.devices[0].current_state='unknown'; state.timers[5000](); await flush();
  assert.deepEqual(counts(ui),['0','1','1','2']);
  ui.$('summary-stop').focus(); ui.$('summary-stop').click(); await flush();
  assert.deepEqual(counts(ui),['0','0','0','4']); assert.equal(ui.w.document.activeElement,ui.$('summary-job'));
  assert.match(ui.$('summary-job').getAttribute('aria-label'),/Sesión actual: Detenido/);
  ui.dom.window.close();
});

test('resumen invalida cargas tardías y errores, y se recupera al actualizar',async()=>{
  const state={running:false,starts:0,currentState:'response'}; const ui=setup(state); await open(ui); await start(ui);
  assert.deepEqual(counts(ui),['1','0','0','0']);
  let resolveOld; state.pendingDevices=new Promise(resolve=>{resolveOld=resolve;}); state.timers[5000](); await flush();
  state.pendingDevices=null; state.currentState='unknown'; ui.$('summary-stop').click(); await flush();
  resolveOld([{id:'d',ip:'10.0.0.2',current_state:'response'}]); await flush();
  assert.deepEqual(counts(ui),['0','0','0','1']);
  state.devicesError=true; ui.$('refresh').click(); await flush();
  assert.deepEqual(counts(ui),['—','—','—','—']); assert.match(ui.$('summary-results-message').textContent,/no disponibles/);
  state.devicesError=false; ui.$('refresh').click(); await flush(); assert.deepEqual(counts(ui),['0','0','0','1']);
  ui.dom.window.close();
});

test('resumen se aísla al cambiar de red y representa un inventario vacío',async()=>{
  const state={running:false,starts:0,networks:[{id:'n',interface:'fixture',cidr:'10.0.0.0/24'},{id:'other',interface:'fixture',cidr:'10.0.1.0/24'}],devicesByNetwork:{n:[{id:'d',ip:'10.0.0.2',current_state:'unknown'}],other:[]}};
  const ui=setup(state); await open(ui); assert.deepEqual(counts(ui),['0','0','0','1']);
  ui.$('network').value='other'; ui.$('network').dispatchEvent(new ui.w.Event('change')); await flush();
  assert.deepEqual(counts(ui),['0','0','0','0']);
  ui.$('network').value='n'; ui.$('network').dispatchEvent(new ui.w.Event('change')); await flush();
  assert.deepEqual(counts(ui),['0','0','0','1']); ui.dom.window.close();
});

test('el sondeo periódico no repite avisos sin cambios ni roba el foco',async()=>{
  const state={running:false,starts:0}; const ui=setup(state); await open(ui); await start(ui);
  let changes=0; const observer=new ui.w.MutationObserver(records=>{changes+=records.length;});
  observer.observe(ui.$('job-message'),{childList:true,subtree:true}); observer.observe(ui.$('summary-results-message'),{childList:true,subtree:true});
  observer.observe(ui.$('summary-job'),{childList:true,attributes:true,subtree:true});
  ui.$('inventory-filter').focus(); state.timers[1000](); state.timers[5000](); await flush();
  state.timers[1000](); state.timers[5000](); await flush();
  assert.equal(changes,0); assert.equal(ui.w.document.activeElement,ui.$('inventory-filter'));
  observer.disconnect(); ui.dom.window.close();
});

test('autorización permite recorrer el alcance con teclado y protege una confirmación en curso',async()=>{
  const state={running:false,starts:0}; const ui=setup(state); await open(ui);
  ui.$('devices').querySelector('input').checked=true; ui.$('monitor').focus(); ui.$('monitor').click(); await flush();
  assert.equal(ui.$('authorization').getAttribute('aria-describedby'),'authorization-description authorization-summary');
  ui.$('confirm-auth').focus(); ui.$('authorization').dispatchEvent(new ui.w.KeyboardEvent('keydown',{key:'Tab',bubbles:true,cancelable:true}));
  assert.equal(ui.w.document.activeElement,ui.$('authorization-summary'));
  ui.$('authorization').dispatchEvent(new ui.w.KeyboardEvent('keydown',{key:'Tab',shiftKey:true,bubbles:true,cancelable:true}));
  assert.equal(ui.w.document.activeElement,ui.$('confirm-auth'));
  let finish; state.pendingConfirmation=new Promise(resolve=>{finish=resolve;}); ui.$('confirmation').value='SI';
  const submit=()=>ui.$('authorization-form').dispatchEvent(new ui.w.Event('submit',{bubbles:true,cancelable:true}));
  submit(); submit(); await flush(); assert.equal(state.starts,1); assert.equal(ui.$('authorization-form').getAttribute('aria-busy'),'true');
  ui.$('authorization').dispatchEvent(new ui.w.KeyboardEvent('keydown',{key:'Escape',bubbles:true,cancelable:true}));
  assert.equal(ui.$('authorization').hidden,false); assert.equal(ui.w.document.querySelector('.app').inert,true);
  finish(); await flush(); assert.equal(ui.$('authorization').hidden,true); assert.equal(ui.w.document.querySelector('.app').inert,false);
  assert.equal(ui.w.document.body.classList.contains('modal-open'),false); ui.dom.window.close();
});

test('fechas inválidas enfocan y describen el campo; el detalle anuncia un resumen breve',async()=>{
  const state={running:false,starts:0}; const ui=setup(state); await open(ui);
  ui.$('export-from').value='2026-02-30 00:00'; ui.$('export-until').value='2026-03-01 00:00';
  ui.$('export-form').dispatchEvent(new ui.w.SubmitEvent('submit',{bubbles:true,cancelable:true,submitter:ui.$('export-form').querySelector('button')})); await flush();
  assert.equal(ui.w.document.activeElement,ui.$('export-from')); assert.equal(ui.$('export-from').getAttribute('aria-invalid'),'true');
  assert.equal(ui.$('export-from').getAttribute('aria-describedby'),'export-message');
  ui.$('inventory-rows').querySelector('button').click(); await flush();
  assert.equal(ui.$('detail-title').parentElement.hasAttribute('aria-live'),false);
  assert.equal(ui.$('metrics-content').hasAttribute('aria-live'),false);
  assert.equal(ui.$('device-activity').getAttribute('aria-busy'),'false'); assert.match(ui.$('report-message').textContent,/Métricas cargadas/);
  assert.equal(ui.$('main-content').tabIndex,-1); ui.dom.window.close();
});

test('axe revisa semántica de la pantalla y el diálogo; contraste se comprueba por separado',async()=>{
  const state={running:false,starts:0}; const ui=setup(state); await open(ui);
  // jsdom has no drawing/layout engine. Report canvas as unsupported; never use
  // this environment to claim that axe's color-contrast rule was exercised.
  ui.w.HTMLCanvasElement.prototype.getContext=()=>null;
  ui.w.eval(axe.source);
  const check=async()=>{const result=await ui.w.axe.run(ui.w.document,{rules:{'color-contrast':{enabled:false}}}); assert.equal(result.violations.length,0,JSON.stringify(result.violations.map(v=>({id:v.id,nodes:v.nodes.map(n=>n.target)}))));};
  await check(); ui.$('devices').querySelector('input').checked=true; ui.$('monitor').click(); await flush(); await check();
  ui.dom.window.close();
});

test('contraste de alertas, controles y foco supera los mínimos sobre sus superficies',async()=>{
  const ui=setup({running:false,starts:0});
  function luminance(color) {
    const values=color.match(/[\d.]+/g).slice(0,3).map(Number).map(v=>{v/=255; return v<=0.04045?v/12.92:((v+0.055)/1.055)**2.4;});
    return values[0]*0.2126+values[1]*0.7152+values[2]*0.0722;
  }
  function contrast(a,b) { const values=[luminance(a),luminance(b)].sort((a,b)=>b-a); return (values[0]+0.05)/(values[1]+0.05); }
  for(const cls of ['pill unread','pill read','button primary','button secondary']) {
    const sample=ui.w.document.createElement('span'); sample.className=cls; ui.w.document.body.append(sample);
    const computed=ui.w.getComputedStyle(sample);
    assert.ok(contrast(computed.color,computed.backgroundColor)>=4.5,`${cls}: texto insuficiente`); sample.remove();
  }
  const input=ui.w.getComputedStyle(ui.$('path'));
  assert.ok(contrast(input.borderTopColor,input.backgroundColor)>=3,'borde de entrada');
  const rules=[...ui.w.document.styleSheets].flatMap(sheet=>Array.from(sheet.cssRules || []));
  const focus=rules.find(rule=>rule.selectorText===':focus-visible'); assert.ok(focus);
  const sample=ui.w.document.createElement('span'); sample.style.color=focus.style.outline.match(/#[0-9a-f]{6}/i)[0]; ui.w.document.body.append(sample);
  assert.ok(contrast(ui.w.getComputedStyle(sample).color,'rgb(255, 255, 255)')>=3,'foco visible');
  ui.dom.window.close();
});
