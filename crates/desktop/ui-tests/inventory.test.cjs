'use strict';
const {test}=require('node:test');
const assert=require('node:assert/strict');
const {readFileSync}=require('node:fs');
const {join}=require('node:path');
const {JSDOM}=require('jsdom');
const html=readFileSync(join(__dirname,'../ui/index.html'),'utf8');
const script=readFileSync(join(__dirname,'../ui/app.js'),'utf8');
const flush=async()=>{for(let i=0;i<12;i++) await new Promise(resolve=>setImmediate(resolve));};

test('filtra inventario y guarda etiqueta y clasificación',async()=>{
  const dom=new JSDOM(html,{url:'http://localhost/',runScripts:'outside-only'}), w=dom.window;
  let deleted=0;
  const item={id:'d',ip:'10.0.0.2',mac:'02:00:00:00:00:01',observed:true,last_seen_ms:1000,label:null,known:false,hostname:null,last_event:null};
  w.setInterval=()=>0;
  w.__TAURI__={core:{invoke:async(cmd,args={})=>{
    switch(cmd) {
      case 'open_database': return 0;
      case 'get_settings': return {interval_secs:60,timeout_ms:1000,rate_per_second:10,threshold:3,concurrency:1,retention_days:0};
      case 'capabilities': return {icmp:true,discovery:true};
      case 'interfaces': return [{id:'fixture',address:'10.0.0.1',prefix:24}];
      case 'networks': return [{id:'n',interface:'fixture',cidr:'10.0.0.0/24'}];
      case 'devices': return [item];
      case 'alerts': return [];
      case 'network_summary': return {observed:1,manual:0,unread:0};
      case 'job_status': return {state:'idle',message:'Sin trabajo'};
      case 'device_report': return {metrics:[],history:[],has_more:false};
      case 'delete_probe_history': assert.equal(args.network,'n'); assert.equal(args.confirmation,'BORRAR'); deleted++; return 3;
      case 'update_device_metadata': assert.equal(args.network,'n'); assert.equal(args.device,'d'); item.label=args.label; item.known=args.known; return null;
      default: throw new Error(`Comando inesperado ${cmd}`);
    }
  }}};
  w.eval(script); const $=id=>w.document.getElementById(id);
  $('path').value='/fixture.sqlite'; const submitter=$('open-form').querySelector('[type=submit]');
  $('open-form').dispatchEvent(new w.SubmitEvent('submit',{bubbles:true,cancelable:true,submitter})); await flush();
  $('inventory-filter').value='NO EXISTE'; $('inventory-filter').dispatchEvent(new w.Event('input'));
  assert.match($('inventory-empty').textContent,/coincide/); assert.equal($('inventory-table-wrap').hidden,true);
  $('inventory-filter').value='10.0.0.2'; $('inventory-filter').dispatchEvent(new w.Event('input'));
  $('inventory-rows').querySelector('button').click(); await flush();
  $('device-label').value='Oficina'; $('device-known').checked=true;
  $('device-metadata-form').dispatchEvent(new w.SubmitEvent('submit',{bubbles:true,cancelable:true,submitter:$('device-metadata-form').querySelector('button')})); await flush();
  assert.equal(item.label,'Oficina'); assert.equal(item.known,true); assert.match($('inventory-rows').textContent,/Oficina/); assert.match($('detail-fields').textContent,/Conocido/);
  $('cleanup-from').value='2026-01-01 00:00'; $('cleanup-until').value='2026-02-01 00:00';
  const openCleanup=()=> $('cleanup-form').dispatchEvent(new w.SubmitEvent('submit',{bubbles:true,cancelable:true,submitter:$('cleanup-prepare')}));
  openCleanup(); assert.equal($('cleanup-dialog').hidden,false); assert.equal(w.document.activeElement,$('cleanup-confirmation')); assert.equal(deleted,0);
  $('cleanup-cancel').click(); assert.equal(deleted,0); assert.equal(w.document.activeElement,$('cleanup-prepare'));
  openCleanup(); $('cleanup-confirmation').value='incorrecto';
  $('cleanup-confirm-form').dispatchEvent(new w.Event('submit',{bubbles:true,cancelable:true})); await flush(); assert.equal(deleted,0);
  $('cleanup-confirmation').value='BORRAR'; $('cleanup-confirmation').dispatchEvent(new w.Event('input'));
  $('cleanup-confirm-form').dispatchEvent(new w.Event('submit',{bubbles:true,cancelable:true})); await flush();
  assert.equal(deleted,1); assert.match($('cleanup-message').textContent,/3 sondeos/); assert.equal($('cleanup-dialog').hidden,true);
  dom.window.close();
});
