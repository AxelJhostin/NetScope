'use strict';
const invoke = window.__TAURI__.core.invoke;
const $ = id => document.getElementById(id);
const ui = { network: $('network'), wrap: $('network-wrap'), alerts: $('alerts'), empty: $('empty'), error: $('error'), refresh: $('refresh'), previous: $('previous'), next: $('next') };
let capabilities = {icmp:true,discovery:true};
let inventory = [], selectedDevice = '', deviceRefreshSequence=0, renderedDeviceNetwork='', inventoryFingerprint='';
let historyCursors=['0'], historyPage=0, historyMore=false, reportSequence=0, reportBusy=false, chartSequence=0, summarySequence=0, summaryNetwork='';
let historyFrom=0, historyUntil=Number.MAX_SAFE_INTEGER;

let network = '', networks = [], interfaces = [], cursors = ['0'], page = 0, current = [], busy = false, jobRunning = false, lastJob = '';
const date = value => { const d = new Date(value); return Number.isNaN(d.valueOf()) ? 'Fecha no disponible' : new Intl.DateTimeFormat('es', {dateStyle:'medium',timeStyle:'short'}).format(d); };
function error(message) { ui.error.textContent = message; ui.error.hidden = !message; }
function make(tag, cls, text) { const el = document.createElement(tag); if (cls) el.className = cls; if (text != null) el.textContent = text; return el; }
const pendingAlerts = new Set();
function render() {
  const focusedRow = document.activeElement && document.activeElement.closest('#alerts .alert-row');
  const focusedId = focusedRow && focusedRow.dataset.alertId;
  const focusedButton = focusedRow && document.activeElement.tagName === 'BUTTON';
  ui.alerts.replaceChildren(); ui.empty.hidden = current.length !== 0;
  if (!current.length) { ui.empty.querySelector('h3').textContent = 'No hay alertas en esta página'; ui.empty.querySelector('p').textContent = 'Los cambios detectados aparecerán aquí cuando estén disponibles.'; }
  const countText = `${current.length} ${current.length === 1 ? 'alerta' : 'alertas'}`;
  if ($('count').textContent !== countText) $('count').textContent = countText;
  $('page-info').textContent = `Página ${page + 1}`; ui.previous.disabled = busy || page === 0; ui.next.disabled = busy || current.length < 50;
  for (const alert of current) {
    const row = make('li','alert-row'), warning = alert.kind === 'no_response', observed = alert.kind === 'new_device';
    row.dataset.alertId=String(alert.id); row.tabIndex=-1;
    const icon = make('div', `icon${warning ? ' warning' : observed ? ' observed' : ''}`, warning ? '!' : observed ? '◎' : '✓'); icon.setAttribute('aria-hidden','true');
    const details = make('div','details');
    details.append(make('strong','',warning ? 'Sin respuesta' : alert.kind === 'reachable' ? 'Dispositivo alcanzable' : alert.kind === 'new_device' ? 'Nuevo dispositivo observado' : 'Cambio de estado'));
    details.append(make('small','',`${alert.device ? `Dispositivo ${alert.device}` : 'Dispositivo desconocido'} · ${date(alert.occurred_at_ms)}${observed ? ' · La entrada ARP puede ser antigua' : ''}`));
    const right = make('div','alert-right'); right.append(make('span',`pill ${alert.read_at_ms == null ? 'unread' : 'read'}`,alert.read_at_ms == null ? 'Pendiente' : 'Reconocida'));
    if (alert.read_at_ms == null) { const button = make('button','button secondary','Reconocer'); button.type='button'; button.setAttribute('aria-label', `Reconocer alerta ${alert.id}`); button.setAttribute('aria-disabled',String(pendingAlerts.has(String(alert.id)))); button.addEventListener('click', async () => { const key=String(alert.id); if(pendingAlerts.has(key)) return; pendingAlerts.add(key); button.setAttribute('aria-disabled','true'); try { const ok = await invoke('acknowledge',{network,id:alert.id}); if (!ok) throw new Error('La alerta ya no está disponible.'); await load(); } catch(e) { error(String(e)); } finally { pendingAlerts.delete(key); const row=[...ui.alerts.children].find(item=>item.dataset.alertId===key); const currentButton=row && row.querySelector('button'); if(currentButton) currentButton.setAttribute('aria-disabled','false'); } }); right.append(button); }
    row.append(icon,details,right); ui.alerts.append(row);
  }
  if(focusedId) {
    const row=[...ui.alerts.children].find(item=>item.dataset.alertId===focusedId);
    if(row) (focusedButton && row.querySelector('button') || row).focus();
    else $('activity-title').focus();
  }
}
async function load() {
  if (!network || busy) return;
  busy=true; ui.refresh.disabled=true; ui.network.disabled=true; render();
  try { current = await invoke('alerts',{network,after:cursors[page]}); error(''); $('list-subtitle').textContent = 'Cambios de disponibilidad guardados en esta red.'; }
  catch(e) { error(String(e)); }
  finally { busy=false; ui.refresh.disabled=false; ui.network.disabled=jobRunning; render(); refreshSummary(); }
}
function optionFor(item) { const option=document.createElement('option'); option.value=JSON.stringify({id:item.id,address:item.address}); option.textContent=`${item.id} · ${item.address}/${item.prefix}`; return option; }
function interfaceChoice() { try { return JSON.parse($('job-interface').value); } catch { throw new Error('Selecciona una dirección IPv4 disponible para esta red.'); } }
function updateControls() {
  const disabled = jobRunning || !network || !$('job-interface').value;
  $('discover').disabled=disabled || !capabilities.discovery; $('monitor').disabled=disabled; $('stop').disabled=!jobRunning;
  $('device-metadata-form').querySelectorAll('input,button').forEach(el => { el.disabled=jobRunning; });
  $('cleanup-form').querySelectorAll('input,button').forEach(el => { el.disabled=jobRunning; });
  $('settings-form').querySelectorAll('input,button').forEach(el => { el.disabled=jobRunning; });
  $('target-form').querySelector('[type=submit]').disabled=jobRunning; $('manual-target').disabled=jobRunning;
  $('new-db').disabled=jobRunning; $('browse').disabled=jobRunning; $('open-form').querySelector('[type=submit]').disabled=jobRunning;
  $('network-form').querySelector('[type=submit]').disabled=jobRunning; $('reload-interfaces').disabled=jobRunning;
  $('job-interface').disabled=jobRunning; ui.network.disabled=jobRunning;
  document.querySelectorAll('#devices input').forEach(el => { el.disabled=jobRunning; });
  $('icmp').disabled=jobRunning || !capabilities.icmp; $('tcp-enable').disabled=jobRunning; $('tcp-port').disabled=jobRunning || !$('tcp-enable').checked;
}
function chooseJobInterface() {
  $('job-interface').replaceChildren(); const selected=networks.find(item=>item.id===network);
  for (const item of interfaces.filter(item=>selected && item.id===selected.interface)) $('job-interface').append(optionFor(item));
  updateControls();
}
async function refreshInterfaces() {
  interfaces=await invoke('interfaces'); $('new-interface').replaceChildren();
  for (const item of interfaces) $('new-interface').append(optionFor(item));
  if (!interfaces.length) { const option=make('option','','No hay interfaces IPv4 privadas disponibles'); option.value=''; $('new-interface').append(option); }
  chooseJobInterface();
}
function displayName(device) { return device.label || device.hostname || device.ip; }
function accessibleDeviceName(device) { const name=displayName(device); return name===device.ip ? name : `${name} · ${device.ip}`; }
function recentResult(device) { return ({response:'Respuesta reciente',no_response:'Sin respuesta reciente',local_error:'Error local reciente',unknown:'Sin resultado reciente'})[device.current_state] || 'Sin resultado reciente'; }
function lastEvent(device) {
  if (!device.last_event) return 'Sin eventos de disponibilidad';
  const state = device.last_event === 'reachable' ? 'Alcanzable' : device.last_event === 'no_response' ? 'Sin respuesta' : 'Estado no disponible';
  return `${state} · ${date(device.last_event_ms)}`;
}
function openDevice(id) { updateHistoryWindow(); selectedDevice=id; const item=inventory.find(device=>device.id===id); $('device-label').value=item?.label || ''; $('device-known').checked=!!item?.known; $('device-metadata-message').textContent=''; historyCursors=['0']; historyPage=0; renderInventory(); $('detail-title').focus(); loadReport(); }
function renderInventory() {
  const active=document.activeElement; const focusedButton=active && active.closest('button[data-device-id]'); const focusedId=focusedButton && focusedButton.dataset.deviceId; const focusSection=focusedButton && focusedButton.closest('#topology-nodes') ? 'topology-nodes' : 'inventory-rows';
  const rows=$('inventory-rows'); rows.replaceChildren();
  $('inventory-section').hidden=!network; $('topology-section').hidden=!network;
  const selectedNetwork=networks.find(item=>item.id===network); $('topology-network').textContent=selectedNetwork ? `Red ${selectedNetwork.cidr}` : 'Red seleccionada';
  const nodes=$('topology-nodes'); nodes.replaceChildren();
  if(!inventory.length) nodes.append(make('p','','Aún no hay dispositivos ni destinos guardados.'));
  for(const item of inventory) { const node=make('button','topology-node'); node.type='button'; node.dataset.deviceId=item.id; node.setAttribute('aria-label',`Ver detalle de ${accessibleDeviceName(item)} · ${item.observed?'Observado':'Manual · no observado'} · ${recentResult(item)}`); node.append(make('strong','',displayName(item)),make('span','',`${item.ip} · ${item.observed?'Observado':'Manual · no observado'} · ${recentResult(item)}`)); node.addEventListener('click',()=>openDevice(item.id)); nodes.append(node); }
  const term=$('inventory-filter').value.trim().toLocaleLowerCase('es');
  const visible=inventory.filter(item=>[item.label,item.hostname,item.ip,item.mac].some(value=>value && value.toLocaleLowerCase('es').includes(term)));
  $('inventory-count').textContent=`${visible.length} ${visible.length===1?'dispositivo':'dispositivos'}`;
  $('inventory-empty').textContent=inventory.length ? 'Ningún dispositivo coincide con la búsqueda.' : 'Todavía no hay dispositivos ni destinos guardados en esta red.';
  $('inventory-empty').hidden=visible.length>0; $('inventory-table-wrap').hidden=visible.length===0;
  const device=inventory.find(item=>item.id===selectedDevice);
  if (!device) { selectedDevice=''; chartSequence++; }
  $('detail-content').hidden=!device; $('detail-placeholder').hidden=!!device;
  if (device) {
    $('detail-address').textContent=displayName(device);
    const fields=$('detail-fields'); fields.replaceChildren();
    const pairs=[['Dirección IPv4',device.ip],['Dirección MAC',device.mac || 'No disponible'],['Nombre',device.hostname || 'No disponible'],['Clasificación',device.known ? 'Conocido' : 'Sin marcar'],['Procedencia',device.observed ? 'Caché ARP · observación pasiva' : 'Agregado manualmente · no observado'],['Última observación',device.observed ? date(device.last_seen_ms) : 'No observado'],['Último resultado reciente de sesión',recentResult(device)],['Último evento registrado',lastEvent(device)]];
    for (const [key,value] of pairs) { fields.append(make('dt','',key),make('dd','',value)); }
  }
  for (const item of visible) {
    const row=document.createElement('tr');
    const address=document.createElement('td'); address.append(make('strong','',displayName(item))); if(displayName(item)!==item.ip) address.append(make('small','',item.ip));
    const source=make('td','',item.observed ? 'Observado · ARP' : 'Manual · no observado');
    const result=make('td','',recentResult(item));
    const seen=make('td','',item.observed ? date(item.last_seen_ms) : 'No observado');
    const action=document.createElement('td'); const button=make('button','button secondary detail-button','Ver detalle'); button.type='button'; button.dataset.deviceId=item.id; button.setAttribute('aria-label',`Ver detalle de ${accessibleDeviceName(item)}`); button.setAttribute('aria-pressed',String(item.id===selectedDevice)); button.addEventListener('click',()=>openDevice(item.id)); action.append(button);
    row.append(address,source,result,seen,action); rows.append(row);
  }
  if(focusedId) { const match=[...$(focusSection).querySelectorAll('button[data-device-id]')].find(el=>el.dataset.deviceId===focusedId); if(match) match.focus(); else $('inventory-filter').focus(); }
}
$('inventory-filter').addEventListener('input',renderInventory);
$('device-metadata-form').addEventListener('submit',async event=>{
  event.preventDefault(); if(jobRunning || !network || !selectedDevice) return;
  const selected=selectedDevice, activeNetwork=network, button=event.submitter; button.disabled=true;
  try { await invoke('update_device_metadata',{network:activeNetwork,device:selected,label:$('device-label').value,known:$('device-known').checked});
    if(network!==activeNetwork || selectedDevice!==selected) return;
    await refreshDevices(); $('device-metadata-message').textContent='Dispositivo actualizado.';
  } catch(e) { $('device-metadata-message').textContent=String(e); } finally { button.disabled=jobRunning; }
});
const number = new Intl.NumberFormat('es', {maximumFractionDigits:2});
async function loadReport() {
  if (!network || !selectedDevice) return;
  const seq=++reportSequence, selected=selectedDevice, activeNetwork=network, kind=$('history-kind').value;
  reportBusy=true; $('history-previous').disabled=true; $('history-next').disabled=true;
  $('metrics-content').replaceChildren(make('p','','Cargando métricas…')); $('history-content').replaceChildren(make('p','','Cargando historial…'));
  try {
    const result=await invoke('device_report',{network:activeNetwork,device:selected,kind,after:historyCursors[historyPage],fromMs:historyFrom,untilMs:historyUntil});
    if (seq!==reportSequence || selectedDevice!==selected || network!==activeNetwork || $('history-kind').value!==kind) return;
    const metrics=$('metrics-content'); metrics.replaceChildren();
    updateLatencyMethods(result.metrics);
    if (!result.metrics.length) metrics.append(make('p','','Aún no hay sondeos guardados para este dispositivo.'));
    else {
      const list=make('ul','metric-list');
      for (const metric of result.metrics) { const row=make('li','metric-row'); const loss=metric.icmp_loss===null ? '' : ` · Pérdida ICMP: ${number.format(metric.icmp_loss*100)} %`; row.append(make('strong','',metric.method),make('span','',`Respuestas: ${metric.responses} · Latencia media: ${metric.average_ms===null?'Sin datos':`${number.format(metric.average_ms)} ms`}${loss}`)); list.append(row); }
      metrics.append(list);
    }
    const history=$('history-content'); history.replaceChildren();
    if (!result.history.length) history.append(make('p','','No hay registros de este tipo para mostrar.'));
    else { const list=make('ul','history-list'); for (const item of result.history) { const row=make('li','history-row'); row.append(make('span','',item.description),make('small','',`${date(item.at_ms)}${item.extra ? ` · ${item.extra}` : ''}`)); list.append(row); } history.append(list); }
    historyMore=result.has_more; $('history-page').textContent=`Página ${historyPage+1}`;
    if (result.history.length) historyCursors[historyPage+1]=result.history[result.history.length-1].id;
  } catch(e) { if(seq===reportSequence) { chartSequence++; $('latency-method').replaceChildren(make('option','','Sin datos')); $('latency-method').disabled=true; $('latency-content').replaceChildren(make('p','','No se pudo cargar la gráfica.')); $('metrics-content').replaceChildren(make('p','', 'No se pudieron cargar las métricas.')); $('history-content').replaceChildren(make('p','',String(e))); historyMore=false; } }
  finally { if(seq===reportSequence) { reportBusy=false; $('history-previous').disabled=historyPage===0; $('history-next').disabled=!historyMore; } }
}
function updateLatencyMethods(metrics) {
  const select=$('latency-method'), previous=select.value;
  select.replaceChildren();
  for (const item of metrics) {
    const match=item.method.match(/^TCP (\d+)$/); const value=item.method==='ICMP'?'icmp':match?`tcp:${match[1]}`:'';
    if (!value) continue;
    const option=make('option','',item.method); option.value=value; select.append(option);
  }
  if (!select.options.length) { const option=make('option','','Sin datos'); option.value=''; select.append(option); select.disabled=true; chartSequence++; $('latency-content').replaceChildren(make('p','','Sin respuestas para graficar.')); return; }
  select.disabled=false; if ([...select.options].some(option=>option.value===previous)) select.value=previous;
  loadLatency();
}
async function loadLatency() {
  const seq=++chartSequence, selected=selectedDevice, activeNetwork=network, value=$('latency-method').value;
  if (!selected || !activeNetwork || !value) return;
  const [method,portText]=value.split(':');
  $('latency-content').replaceChildren(make('p','','Cargando gráfica…'));
  try {
    const points=await invoke('latency_series',{network:activeNetwork,device:selected,method,port:portText?Number(portText):null});
    if (seq!==chartSequence || selected!==selectedDevice || activeNetwork!==network || value!==$('latency-method').value) return;
    const container=$('latency-content'); container.replaceChildren();
    if (!points.length) { container.append(make('p','','No hay respuestas para este método.')); return; }
    const max=Math.max(1,...points.map(point=>point.latency_ms)), ns='http://www.w3.org/2000/svg';
    const svg=document.createElementNS(ns,'svg'); svg.setAttribute('viewBox','0 0 600 180'); svg.setAttribute('class','latency-chart'); svg.setAttribute('role','img');
    svg.setAttribute('aria-label',`Latencia de ${$('latency-method').selectedOptions[0].textContent}: ${points.length} respuestas. Los valores detallados están en la tabla.`);
    for (const y of [20,90,160]) { const line=document.createElementNS(ns,'line'); line.setAttribute('x1','20'); line.setAttribute('x2','580'); line.setAttribute('y1',String(y)); line.setAttribute('y2',String(y)); line.setAttribute('class','grid'); svg.append(line); }
    const coords=points.map((p,i)=>[points.length===1?300:20+i*560/(points.length-1),160-p.latency_ms/max*140]);
    if(coords.length>1) { const line=document.createElementNS(ns,'polyline'); line.setAttribute('points',coords.map(pair=>pair.join(',')).join(' ')); line.setAttribute('class','line'); svg.append(line); }
    for (const [x,y] of coords) { const dot=document.createElementNS(ns,'circle'); dot.setAttribute('cx',String(x)); dot.setAttribute('cy',String(y)); dot.setAttribute('r','3'); dot.setAttribute('class','dot'); svg.append(dot); }
    const scale=make('div','latency-scale'); scale.append(make('span','',`0–${number.format(max)} ms`),make('span','',`${date(points[0].at_ms)} → ${date(points[points.length-1].at_ms)}`));
    const note=make('p','','Solo se representan respuestas; los intentos sin respuesta aparecen en el historial.');
    const details=make('details','latency-table-wrap'); details.append(make('summary','','Ver datos de la gráfica'));
    const table=make('table','latency-table'); const caption=make('caption','sr-only','Valores de latencia en orden de registro'); const head=document.createElement('thead'); const header=document.createElement('tr'); for(const name of ['Fecha','Latencia']) { const th=make('th','',name); th.scope='col'; header.append(th); } head.append(header); const body=document.createElement('tbody');
    for(const point of points) { const row=document.createElement('tr'); row.append(make('td','',date(point.at_ms)),make('td','',`${number.format(point.latency_ms)} ms`)); body.append(row); } table.append(caption,head,body); details.append(table); container.append(svg,scale,note,details);
  } catch(e) { if(seq===chartSequence) $('latency-content').replaceChildren(make('p','','No se pudo cargar la gráfica.')); }
}
$('latency-method').addEventListener('change',loadLatency);
async function refreshSummary() {
  const selected=network, seq=++summarySequence; $('summary').hidden=!selected;
  if(!selected) return;
  if (summaryNetwork!==selected) { summaryNetwork=selected; for(const id of ['summary-observed','summary-manual','summary-unread']) $(id).textContent='—'; }
  try { const result=await invoke('network_summary',{network:selected}); if(seq!==summarySequence || selected!==network) return; $('summary-observed').textContent=String(result.observed); $('summary-manual').textContent=String(result.manual); $('summary-unread').textContent=String(result.unread); }
  catch(e) { if(seq===summarySequence) { for(const id of ['summary-observed','summary-manual','summary-unread']) $(id).textContent='—'; } }
}
$('summary-stop').addEventListener('click',()=> $('stop').click());
$('history-kind').addEventListener('change',()=>{ historyCursors=['0']; historyPage=0; loadReport(); });
function updateHistoryWindow() { const days=Number($('history-period').value); historyUntil=days ? Date.now()+1 : Number.MAX_SAFE_INTEGER; historyFrom=days ? Math.max(0,historyUntil-days*86400000) : 0; }
$('history-period').addEventListener('change',()=>{ updateHistoryWindow(); historyCursors=['0']; historyPage=0; loadReport(); });
$('history-previous').addEventListener('click',()=>{ if(!reportBusy && historyPage>0) { historyPage--; loadReport(); } });
$('history-next').addEventListener('click',()=>{ if(!reportBusy && historyMore) { historyPage++; loadReport(); } });
async function refreshDevices() {
  const container=$('devices'), seq=++deviceRefreshSequence; if (!network) { inventory=[]; selectedDevice=''; renderedDeviceNetwork=''; container.replaceChildren(); renderInventory(); return; }
  const requestedNetwork=network; const result=await invoke('devices',{network:requestedNetwork});
  if (network!==requestedNetwork || seq!==deviceRefreshSequence) return;
  const fingerprint=JSON.stringify(result); if(renderedDeviceNetwork===network && inventoryFingerprint===fingerprint) return;
  const selected=renderedDeviceNetwork===network ? new Set([...container.querySelectorAll('input:checked')].map(el=>el.value)) : new Set();
  const focused=container.contains(document.activeElement) ? document.activeElement.value : null;
  inventory=result; inventoryFingerprint=fingerprint; renderedDeviceNetwork=network; container.replaceChildren();
  if (!result.length) container.append(make('p','','No hay dispositivos observados en esta red.'));
  for (const device of result) { const label=make('label','device'); const check=document.createElement('input'); check.type='checkbox'; check.value=device.id; check.checked=selected.has(device.id); check.disabled=jobRunning; label.append(check,make('span','',`${device.ip} · ${device.observed ? (device.mac || 'MAC desconocida') : 'Agregado manualmente · no observado'}`)); container.append(label); }
  if(focused) { const replacement=[...container.querySelectorAll('input')].find(el=>el.value===focused); if(replacement && !replacement.disabled) replacement.focus(); }
  renderInventory();
}

async function refreshNetworks(preferred='') {
  let all=[], after=''; for (let i=0;i<10;i++) { const batch=await invoke('networks',{after}); all.push(...batch); if(batch.length<100) break; after=batch[batch.length-1].id; }
  networks=all; ui.network.replaceChildren();
  for (const item of all) { const option=document.createElement('option'); option.value=item.id; option.textContent=`${item.interface} · ${item.cidr}`; ui.network.append(option); }
  ui.wrap.hidden=all.length===0; $('job-controls').hidden=all.length===0; $('network-note').textContent=all.length>=1000 ? 'Se muestran las primeras 1000 redes.' : '';
  if (!all.length) { network=''; summarySequence++; $('summary').hidden=true; current=[]; ui.refresh.disabled=true; $('list-subtitle').textContent='Esta base todavía no contiene redes.'; $('devices').replaceChildren(); inventory=[]; selectedDevice=''; renderInventory(); render(); updateControls(); return; }
  reportSequence++; selectedDevice=''; inventoryFingerprint=''; network=all.some(item=>item.id===preferred) ? preferred : all[0].id; ui.network.value=network; page=0; cursors=['0']; chooseJobInterface(); await refreshDevices(); await load();
}
async function openedDatabase() {
  summarySequence++; reportSequence++; chartSequence++; summaryNetwork=''; $('summary').hidden=true;
  $('connection').textContent='Conectada'; $('connection').className='pill connected'; $('setup').hidden=false;
  $('settings').hidden=false; $('export-section').hidden=false; $('cleanup-section').hidden=false; const settings=await invoke('get_settings'); for(const [id,key] of [['interval','interval_secs'],['timeout','timeout_ms'],['rate','rate_per_second'],['threshold','threshold'],['retention','retention_days'],['concurrency','concurrency']]) $(id).value=settings[key]; $('settings-message').textContent='';
  capabilities=await invoke('capabilities'); $('simulation-note').hidden=!capabilities.simulated; if(!capabilities.icmp) { $('icmp').checked=false; $('tcp-enable').checked=true; } $('platform-note').textContent=capabilities.discovery ? '' : 'En Windows, el monitoreo usa TCP. Agrega los destinos manualmente; ICMP y descubrimiento ARP aún no están disponibles.';
  await refreshInterfaces(); await refreshNetworks(); await refreshJob();
}
$('export-form').addEventListener('submit',async event=>{ event.preventDefault(); const parseLocal=value=>{ const match=/^(\d{4})-(\d{2})-(\d{2}) (\d{2}):(\d{2})$/.exec(value); if(!match) return NaN; const [,y,m,d,h,min]=match.map(Number); const date=new Date(y,m-1,d,h,min); return date.getFullYear()===y && date.getMonth()===m-1 && date.getDate()===d && date.getHours()===h && date.getMinutes()===min ? date.getTime() : NaN; }; const fromMs=parseLocal($('export-from').value), untilMs=parseLocal($('export-until').value); if(!network || !Number.isFinite(fromMs) || !Number.isFinite(untilMs) || fromMs<0 || untilMs<=fromMs) { $('export-message').textContent='Selecciona una red y un rango de fechas válido.'; return; } const button=event.submitter; button.disabled=true; try { const count=await invoke('export_probes',{network,fromMs,untilMs}); $('export-message').textContent=count===null?'Exportación cancelada.':`Se exportaron ${count} sondeos.`; } catch(e) { $('export-message').textContent=String(e); } finally { button.disabled=false; } });
let pendingCleanup=null, cleanupBusy=false;
function closeCleanup() { if(cleanupBusy) return; pendingCleanup=null; $('cleanup-dialog').hidden=true; document.querySelector('.app').inert=false; $('cleanup-prepare').focus(); }
$('cleanup-form').addEventListener('submit',event=>{
  event.preventDefault(); if(jobRunning) return;
  const parse=value=>{ const m=/^(\d{4})-(\d{2})-(\d{2}) (\d{2}):(\d{2})$/.exec(value); if(!m) return NaN; const [,y,month,d,h,min]=m.map(Number); const date=new Date(y,month-1,d,h,min); return date.getFullYear()===y && date.getMonth()===month-1 && date.getDate()===d && date.getHours()===h && date.getMinutes()===min ? date.getTime() : NaN; };
  const fromMs=parse($('cleanup-from').value), untilMs=parse($('cleanup-until').value);
  if(!network || !Number.isFinite(fromMs) || !Number.isFinite(untilMs) || fromMs<0 || untilMs<=fromMs) { $('cleanup-message').textContent='Selecciona una red y un rango válido.'; return; }
  const selected=networks.find(item=>item.id===network); pendingCleanup={network,fromMs,untilMs};
  $('cleanup-summary').textContent=`Red: ${selected ? selected.interface+' · '+selected.cidr : 'seleccionada'}. Desde ${$('cleanup-from').value} hasta ${$('cleanup-until').value}, sin incluir la fecha final.`;
  $('cleanup-confirmation').value=''; $('cleanup-message').textContent=''; $('cleanup-dialog').hidden=false; document.querySelector('.app').inert=true; $('cleanup-confirmation').focus();
});
$('cleanup-cancel').addEventListener('click',closeCleanup);
$('cleanup-dialog').addEventListener('keydown',event=>{ if(event.key==='Escape') { event.preventDefault(); closeCleanup(); } if(event.key==='Tab') { const focusable=[$('cleanup-confirmation'),$('cleanup-cancel'),$('cleanup-confirm')].filter(el=>!el.disabled), at=focusable.indexOf(document.activeElement); if(event.shiftKey && at<=0) { event.preventDefault(); focusable[focusable.length-1].focus(); } else if(!event.shiftKey && at===focusable.length-1) { event.preventDefault(); focusable[0].focus(); } } });
$('cleanup-confirm-form').addEventListener('submit',async event=>{
  event.preventDefault(); if(cleanupBusy || !pendingCleanup) return;
  if($('cleanup-confirmation').value!=='BORRAR') { $('cleanup-confirmation').setCustomValidity('Escribe BORRAR para confirmar.'); $('cleanup-confirmation').reportValidity(); return; }
  cleanupBusy=true; $('cleanup-confirm').disabled=true; $('cleanup-cancel').disabled=true;
  try { const count=await invoke('delete_probe_history',{...pendingCleanup,confirmation:'BORRAR'}); $('cleanup-message').textContent=`Se borraron ${count} sondeos.`; if(selectedDevice) await loadReport(); }
  catch(e) { $('cleanup-message').textContent=String(e); }
  finally { cleanupBusy=false; $('cleanup-confirm').disabled=false; $('cleanup-cancel').disabled=false; closeCleanup(); }
});
$('cleanup-confirmation').addEventListener('input',()=> $('cleanup-confirmation').setCustomValidity(''));
$('settings-form').addEventListener('submit',async event=>{ event.preventDefault(); if(jobRunning) return; const settings={interval_secs:Number($('interval').value),timeout_ms:Number($('timeout').value),rate_per_second:Number($('rate').value),threshold:Number($('threshold').value),retention_days:Number($('retention').value),concurrency:Number($('concurrency').value)}; try { await invoke('update_settings',{settings}); $('settings-message').textContent='Configuración guardada. Prepara una nueva autorización para aplicarla.'; error(''); } catch(e) { $('settings-message').textContent=String(e); } });
$('browse').addEventListener('click', async () => { try { const path=await invoke('choose_database'); if(path) $('path').value=path; } catch(e) { error(String(e)); } });
$('new-db').addEventListener('click', async () => { try { const path=await invoke('choose_new_database'); if(!path) return; await invoke('create_database',{path}); $('recovery-message').hidden=true; $('path').value=path; error(''); await openedDatabase(); } catch(e) { error(String(e)); } });
$('open-form').addEventListener('submit', async event => { event.preventDefault(); if(busy || jobRunning) return; const button=event.submitter; button.disabled=true; error(''); try { const recovered=await invoke('open_database',{path:$('path').value.trim()}); $('recovery-message').hidden=!recovered; $('recovery-message').textContent=recovered ? `Se recuperaron ${recovered} trabajos interrumpidos. Sus resultados se conservaron; es necesaria una nueva autorización para reiniciar.` : ''; await openedDatabase(); } catch(e) { error(String(e)); } finally { button.disabled=jobRunning; } });
$('reload-interfaces').addEventListener('click', async () => { try { await refreshInterfaces(); } catch(e) { error(String(e)); } });
$('target-form').addEventListener('submit', async event => { event.preventDefault(); if(jobRunning || !network) return; try { const selected=interfaceChoice(); await invoke('add_target',{network,interfaceId:selected.id,address:selected.address,target:$('manual-target').value.trim()}); $('manual-target').value=''; error(''); await refreshDevices(); } catch(e) { error(String(e)); } });
$('network-form').addEventListener('submit', async event => { event.preventDefault(); if(jobRunning) return; try { const selected=JSON.parse($('new-interface').value); const id=await invoke('create_network',{interfaceId:selected.id,address:selected.address,cidr:$('cidr').value.trim()}); $('cidr').value=''; error(''); await refreshNetworks(id); } catch(e) { error(String(e)); } });
ui.network.addEventListener('change', async () => { if(busy || jobRunning) return; network=ui.network.value; summarySequence++; $('summary').hidden=true; reportSequence++; chartSequence++; selectedDevice=''; inventory=[]; renderedDeviceNetwork=''; inventoryFingerprint=''; renderInventory(); page=0; cursors=['0']; chooseJobInterface(); try { await refreshDevices(); await load(); } catch(e) { error(String(e)); } });
$('job-interface').addEventListener('change',updateControls);
$('tcp-enable').addEventListener('change',updateControls);
ui.refresh.addEventListener('click', () => load());
ui.previous.addEventListener('click', async () => { if(page>0 && !busy) { page--; await load(); } });
ui.next.addEventListener('click', async () => { if(current.length===50 && !busy) { cursors[page+1]=current[current.length-1].id; page++; await load(); } });
let pendingToken='', authorizationOrigin=null;
async function requestAuthorization(kind) {
  if(jobRunning || !network) return;
  try {
    const selected=interfaceChoice(); const icmp=kind==='monitoring' && $('icmp').checked; const tcpEnabled=kind==='monitoring' && $('tcp-enable').checked;
    const port=tcpEnabled ? Number($('tcp-port').value) : null;
    if(tcpEnabled && (!Number.isInteger(port) || port<1 || port>65535)) throw new Error('Introduce un puerto TCP entre 1 y 65535.');
    const devices=kind==='monitoring' ? Array.from(document.querySelectorAll('#devices input:checked'),el=>el.value) : [];
    const preview=await invoke('prepare_job',{request:{kind,network,interface_id:selected.id,address:selected.address,icmp,tcp_port:port,devices}});
    authorizationOrigin=$(kind==='discovery'?'discover':'monitor'); pendingToken=preview.token; $('authorization-summary').textContent=preview.summary; $('confirmation').value=''; error(''); $('authorization').hidden=false; document.querySelector('.app').inert=true; $('confirmation').focus();
  } catch(e) { error(String(e)); }
}
$('discover').addEventListener('click',()=>requestAuthorization('discovery'));
$('monitor').addEventListener('click',()=>requestAuthorization('monitoring'));
function closeAuthorization() { pendingToken=''; $('authorization').hidden=true; document.querySelector('.app').inert=false; if(authorizationOrigin && !authorizationOrigin.disabled) authorizationOrigin.focus(); }
$('cancel-auth').addEventListener('click',closeAuthorization);
$('authorization').addEventListener('keydown',event=>{
  if(event.key==='Escape') { event.preventDefault(); closeAuthorization(); }
  if(event.key==='Tab') { const focusable=[$('confirmation'),$('cancel-auth'),$('confirm-auth')].filter(el=>!el.disabled); const at=focusable.indexOf(document.activeElement); if(event.shiftKey && at<=0) { event.preventDefault(); focusable[focusable.length-1].focus(); } else if(!event.shiftKey && at===focusable.length-1) { event.preventDefault(); focusable[0].focus(); } }
});
$('authorization-form').addEventListener('submit', async event => { event.preventDefault(); const response=$('confirmation').value; if(response.trim()!=='SI') { $('confirmation').setCustomValidity('Escribe SI para autorizar.'); $('confirmation').reportValidity(); return; } $('confirmation').setCustomValidity(''); const button=$('confirm-auth'); button.disabled=true; try { await invoke('confirm_job',{token:pendingToken,response}); pendingToken=''; $('authorization').hidden=true; document.querySelector('.app').inert=false; $('job-message').focus(); jobRunning=true; updateControls(); await refreshJob(); } catch(e) { $('authorization').hidden=true; document.querySelector('.app').inert=false; pendingToken=''; if(authorizationOrigin) authorizationOrigin.focus(); error(String(e)); } finally { button.disabled=false; } });
$('confirmation').addEventListener('input',()=> $('confirmation').setCustomValidity(''));
$('stop').addEventListener('click', async () => { try { await invoke('stop_job'); await refreshJob(); } catch(e) { error(String(e)); } });
async function refreshJob() { try { const status=await invoke('job_status'); const wasRunning=jobRunning; jobRunning=status.state==='running' || status.state==='stopping'; $('job-message').textContent=status.message; $('summary-job').textContent=jobRunning ? (status.state==='stopping'?'Deteniendo':'En curso') : status.state==='failed'?'Error':status.state==='completed'?'Finalizado':status.state==='cancelled'?'Detenido':'Sin trabajo activo'; $('summary-stop').disabled=!jobRunning; $('job-badge').textContent=jobRunning ? (status.state==='stopping'?'Deteniendo':'En curso') : status.state==='failed'?'Error':status.state==='completed'?'Finalizado':status.state==='cancelled'?'Detenido':'Sin trabajo activo'; $('job-badge').className=`pill ${jobRunning?'connected':'neutral'}`; updateControls(); if(wasRunning && !jobRunning && status.state!==lastJob && network) { await refreshDevices(); await load(); } lastJob=status.state; } catch(e) { error(String(e)); } }
setInterval(()=>{ if(!$('setup').hidden) refreshJob(); },1000);
setInterval(()=>{ if(network && jobRunning && document.visibilityState==='visible') refreshDevices().catch(e=>error(String(e))); },5000);
setInterval(()=>{ if(network && page===0 && !busy && document.visibilityState==='visible') load(); },10000);
