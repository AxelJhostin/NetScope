'use strict';
const invoke = window.__TAURI__.core.invoke;
const $ = id => document.getElementById(id);
const ui = { network: $('network'), wrap: $('network-wrap'), alerts: $('alerts'), empty: $('empty'), error: $('error'), refresh: $('refresh'), previous: $('previous'), next: $('next') };
let capabilities = {icmp:true,discovery:true};
let inventory = [], selectedDevice = '';
let historyCursors=['0'], historyPage=0, historyMore=false, reportSequence=0, reportBusy=false;

let network = '', networks = [], interfaces = [], cursors = ['0'], page = 0, current = [], busy = false, jobRunning = false, lastJob = '';
const date = value => { const d = new Date(value); return Number.isNaN(d.valueOf()) ? 'Fecha no disponible' : new Intl.DateTimeFormat('es', {dateStyle:'medium',timeStyle:'short'}).format(d); };
function error(message) { ui.error.textContent = message; ui.error.hidden = !message; }
function make(tag, cls, text) { const el = document.createElement(tag); if (cls) el.className = cls; if (text != null) el.textContent = text; return el; }
function render() {
  ui.alerts.replaceChildren(); ui.empty.hidden = current.length !== 0;
  if (!current.length) { ui.empty.querySelector('h3').textContent = 'No hay alertas en esta página'; ui.empty.querySelector('p').textContent = 'Los cambios detectados aparecerán aquí cuando estén disponibles.'; }
  $('count').textContent = `${current.length} ${current.length === 1 ? 'alerta' : 'alertas'}`;
  $('page-info').textContent = `Página ${page + 1}`; ui.previous.disabled = busy || page === 0; ui.next.disabled = busy || current.length < 50;
  for (const alert of current) {
    const row = make('li','alert-row'), warning = alert.kind === 'no_response', observed = alert.kind === 'new_device';
    const icon = make('div', `icon${warning ? ' warning' : observed ? ' observed' : ''}`, warning ? '!' : observed ? '◎' : '✓'); icon.setAttribute('aria-hidden','true');
    const details = make('div','details');
    details.append(make('strong','',warning ? 'Sin respuesta' : alert.kind === 'reachable' ? 'Dispositivo alcanzable' : alert.kind === 'new_device' ? 'Nuevo dispositivo observado' : 'Cambio de estado'));
    details.append(make('small','',`${alert.device ? `Dispositivo ${alert.device}` : 'Dispositivo desconocido'} · ${date(alert.occurred_at_ms)}${observed ? ' · La entrada ARP puede ser antigua' : ''}`));
    const right = make('div','alert-right'); right.append(make('span',`pill ${alert.read_at_ms == null ? 'unread' : 'read'}`,alert.read_at_ms == null ? 'Pendiente' : 'Reconocida'));
    if (alert.read_at_ms == null) { const button = make('button','button secondary','Reconocer'); button.type='button'; button.setAttribute('aria-label', `Reconocer alerta ${alert.id}`); button.addEventListener('click', async () => { button.disabled=true; try { const ok = await invoke('acknowledge',{network,id:alert.id}); if (!ok) throw new Error('La alerta ya no está disponible.'); await load(); } catch(e) { error(String(e)); button.disabled=false; } }); right.append(button); }
    row.append(icon,details,right); ui.alerts.append(row);
  }
}
async function load() {
  if (!network || busy) return;
  busy=true; ui.refresh.disabled=true; ui.network.disabled=true; render();
  try { current = await invoke('alerts',{network,after:cursors[page]}); error(''); $('list-subtitle').textContent = 'Cambios de disponibilidad guardados en esta red.'; }
  catch(e) { error(String(e)); }
  finally { busy=false; ui.refresh.disabled=false; ui.network.disabled=jobRunning; render(); }
}
function optionFor(item) { const option=document.createElement('option'); option.value=JSON.stringify({id:item.id,address:item.address}); option.textContent=`${item.id} · ${item.address}/${item.prefix}`; return option; }
function interfaceChoice() { try { return JSON.parse($('job-interface').value); } catch { throw new Error('Selecciona una dirección IPv4 disponible para esta red.'); } }
function updateControls() {
  const disabled = jobRunning || !network || !$('job-interface').value;
  $('discover').disabled=disabled || !capabilities.discovery; $('monitor').disabled=disabled; $('stop').disabled=!jobRunning;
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
function lastEvent(device) {
  if (!device.last_event) return 'Sin eventos de disponibilidad';
  const state = device.last_event === 'reachable' ? 'Alcanzable' : device.last_event === 'no_response' ? 'Sin respuesta' : 'Estado no disponible';
  return `${state} · ${date(device.last_event_ms)}`;
}
function renderInventory() {
  const rows=$('inventory-rows'); rows.replaceChildren();
  $('inventory-section').hidden=!network;
  $('inventory-count').textContent=`${inventory.length} ${inventory.length===1?'dispositivo':'dispositivos'}`;
  $('inventory-empty').hidden=inventory.length>0; $('inventory-table-wrap').hidden=inventory.length===0;
  const device=inventory.find(item=>item.id===selectedDevice);
  if (!device) selectedDevice='';
  $('detail-content').hidden=!device; $('detail-placeholder').hidden=!!device;
  if (device) {
    $('detail-address').textContent=displayName(device);
    const fields=$('detail-fields'); fields.replaceChildren();
    const pairs=[['Dirección IPv4',device.ip],['Dirección MAC',device.mac || 'No disponible'],['Nombre',device.hostname || 'No disponible'],['Procedencia',device.observed ? 'Caché ARP · observación pasiva' : 'Agregado manualmente · no observado'],['Última observación',device.observed ? date(device.last_seen_ms) : 'No observado'],['Último evento registrado',lastEvent(device)]];
    for (const [key,value] of pairs) { fields.append(make('dt','',key),make('dd','',value)); }
  }
  for (const item of inventory) {
    const row=document.createElement('tr');
    const address=document.createElement('td'); address.append(make('strong','',displayName(item))); if(displayName(item)!==item.ip) address.append(make('small','',item.ip));
    const source=make('td','',item.observed ? 'Observado · ARP' : 'Manual · no observado');
    const seen=make('td','',item.observed ? date(item.last_seen_ms) : 'No observado');
    const action=document.createElement('td'); const button=make('button','button secondary detail-button','Ver detalle'); button.type='button'; button.setAttribute('aria-label',`Ver detalle de ${displayName(item)}`); button.setAttribute('aria-pressed',String(item.id===selectedDevice)); button.addEventListener('click',()=>{selectedDevice=item.id; historyCursors=['0']; historyPage=0; renderInventory(); $('detail-title').focus(); loadReport();}); action.append(button);
    row.append(address,source,seen,action); rows.append(row);
  }
}
const number = new Intl.NumberFormat('es', {maximumFractionDigits:2});
async function loadReport() {
  if (!network || !selectedDevice) return;
  const seq=++reportSequence, selected=selectedDevice, activeNetwork=network, kind=$('history-kind').value;
  reportBusy=true; $('history-previous').disabled=true; $('history-next').disabled=true;
  $('metrics-content').replaceChildren(make('p','','Cargando métricas…')); $('history-content').replaceChildren(make('p','','Cargando historial…'));
  try {
    const result=await invoke('device_report',{network:activeNetwork,device:selected,kind,after:historyCursors[historyPage]});
    if (seq!==reportSequence || selectedDevice!==selected || network!==activeNetwork || $('history-kind').value!==kind) return;
    const metrics=$('metrics-content'); metrics.replaceChildren();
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
  } catch(e) { if(seq===reportSequence) { $('metrics-content').replaceChildren(make('p','', 'No se pudieron cargar las métricas.')); $('history-content').replaceChildren(make('p','',String(e))); historyMore=false; } }
  finally { if(seq===reportSequence) { reportBusy=false; $('history-previous').disabled=historyPage===0; $('history-next').disabled=!historyMore; } }
}
$('history-kind').addEventListener('change',()=>{ historyCursors=['0']; historyPage=0; loadReport(); });
$('history-previous').addEventListener('click',()=>{ if(!reportBusy && historyPage>0) { historyPage--; loadReport(); } });
$('history-next').addEventListener('click',()=>{ if(!reportBusy && historyMore) { historyPage++; loadReport(); } });
async function refreshDevices() {
  const container=$('devices'); if (!network) { inventory=[]; selectedDevice=''; container.replaceChildren(); renderInventory(); return; }
  const requestedNetwork=network; const result=await invoke('devices',{network:requestedNetwork});
  if (network!==requestedNetwork) return;
  inventory=result; container.replaceChildren();
  if (!result.length) container.append(make('p','','No hay dispositivos observados en esta red.'));
  for (const device of result) { const label=make('label','device'); const check=document.createElement('input'); check.type='checkbox'; check.value=device.id; check.disabled=jobRunning; label.append(check,make('span','',`${device.ip} · ${device.observed ? (device.mac || 'MAC desconocida') : 'Agregado manualmente · no observado'}`)); container.append(label); }
  renderInventory();
}

async function refreshNetworks(preferred='') {
  let all=[], after=''; for (let i=0;i<10;i++) { const batch=await invoke('networks',{after}); all.push(...batch); if(batch.length<100) break; after=batch[batch.length-1].id; }
  networks=all; ui.network.replaceChildren();
  for (const item of all) { const option=document.createElement('option'); option.value=item.id; option.textContent=`${item.interface} · ${item.cidr}`; ui.network.append(option); }
  ui.wrap.hidden=all.length===0; $('job-controls').hidden=all.length===0; $('network-note').textContent=all.length>=1000 ? 'Se muestran las primeras 1000 redes.' : '';
  if (!all.length) { network=''; current=[]; ui.refresh.disabled=true; $('list-subtitle').textContent='Esta base todavía no contiene redes.'; $('devices').replaceChildren(); inventory=[]; selectedDevice=''; renderInventory(); render(); updateControls(); return; }
  reportSequence++; selectedDevice=''; network=all.some(item=>item.id===preferred) ? preferred : all[0].id; ui.network.value=network; page=0; cursors=['0']; chooseJobInterface(); await refreshDevices(); await load();
}
async function openedDatabase() {
  $('connection').textContent='Conectada'; $('connection').className='pill connected'; $('setup').hidden=false;
  capabilities=await invoke('capabilities'); if(!capabilities.icmp) { $('icmp').checked=false; $('tcp-enable').checked=true; } $('platform-note').textContent=capabilities.discovery ? '' : 'En Windows, el monitoreo usa TCP. Agrega los destinos manualmente; ICMP y descubrimiento ARP aún no están disponibles.';
  await refreshInterfaces(); await refreshNetworks(); await refreshJob();
}
$('browse').addEventListener('click', async () => { try { const path=await invoke('choose_database'); if(path) $('path').value=path; } catch(e) { error(String(e)); } });
$('new-db').addEventListener('click', async () => { try { const path=await invoke('choose_new_database'); if(!path) return; await invoke('create_database',{path}); $('recovery-message').hidden=true; $('path').value=path; error(''); await openedDatabase(); } catch(e) { error(String(e)); } });
$('open-form').addEventListener('submit', async event => { event.preventDefault(); if(busy || jobRunning) return; const button=event.submitter; button.disabled=true; error(''); try { const recovered=await invoke('open_database',{path:$('path').value.trim()}); $('recovery-message').hidden=!recovered; $('recovery-message').textContent=recovered ? `Se recuperaron ${recovered} trabajos interrumpidos. Sus resultados se conservaron; es necesaria una nueva autorización para reiniciar.` : ''; await openedDatabase(); } catch(e) { error(String(e)); } finally { button.disabled=jobRunning; } });
$('reload-interfaces').addEventListener('click', async () => { try { await refreshInterfaces(); } catch(e) { error(String(e)); } });
$('target-form').addEventListener('submit', async event => { event.preventDefault(); if(jobRunning || !network) return; try { const selected=interfaceChoice(); await invoke('add_target',{network,interfaceId:selected.id,address:selected.address,target:$('manual-target').value.trim()}); $('manual-target').value=''; error(''); await refreshDevices(); } catch(e) { error(String(e)); } });
$('network-form').addEventListener('submit', async event => { event.preventDefault(); if(jobRunning) return; try { const selected=JSON.parse($('new-interface').value); const id=await invoke('create_network',{interfaceId:selected.id,address:selected.address,cidr:$('cidr').value.trim()}); $('cidr').value=''; error(''); await refreshNetworks(id); } catch(e) { error(String(e)); } });
ui.network.addEventListener('change', async () => { if(busy || jobRunning) return; network=ui.network.value; reportSequence++; selectedDevice=''; inventory=[]; renderInventory(); page=0; cursors=['0']; chooseJobInterface(); try { await refreshDevices(); await load(); } catch(e) { error(String(e)); } });
$('job-interface').addEventListener('change',updateControls);
$('tcp-enable').addEventListener('change',updateControls);
ui.refresh.addEventListener('click', () => load());
ui.previous.addEventListener('click', async () => { if(page>0 && !busy) { page--; await load(); } });
ui.next.addEventListener('click', async () => { if(current.length===50 && !busy) { cursors[page+1]=current[current.length-1].id; page++; await load(); } });
let pendingToken='';
async function requestAuthorization(kind) {
  if(jobRunning || !network) return;
  try {
    const selected=interfaceChoice(); const icmp=kind==='monitoring' && $('icmp').checked; const tcpEnabled=kind==='monitoring' && $('tcp-enable').checked;
    const port=tcpEnabled ? Number($('tcp-port').value) : null;
    if(tcpEnabled && (!Number.isInteger(port) || port<1 || port>65535)) throw new Error('Introduce un puerto TCP entre 1 y 65535.');
    const devices=kind==='monitoring' ? Array.from(document.querySelectorAll('#devices input:checked'),el=>el.value) : [];
    const preview=await invoke('prepare_job',{request:{kind,network,interface_id:selected.id,address:selected.address,icmp,tcp_port:port,devices}});
    pendingToken=preview.token; $('authorization-summary').textContent=preview.summary; $('confirmation').value=''; error(''); $('authorization').hidden=false; $('confirmation').focus();
  } catch(e) { error(String(e)); }
}
$('discover').addEventListener('click',()=>requestAuthorization('discovery'));
$('monitor').addEventListener('click',()=>requestAuthorization('monitoring'));
function closeAuthorization() { pendingToken=''; $('authorization').hidden=true; $('discover').focus(); }
$('cancel-auth').addEventListener('click',closeAuthorization);
$('authorization').addEventListener('keydown',event=>{
  if(event.key==='Escape') { event.preventDefault(); closeAuthorization(); }
  if(event.key==='Tab') { const focusable=[$('confirmation'),$('cancel-auth'),$('confirm-auth')].filter(el=>!el.disabled); const at=focusable.indexOf(document.activeElement); if(event.shiftKey && at<=0) { event.preventDefault(); focusable[focusable.length-1].focus(); } else if(!event.shiftKey && at===focusable.length-1) { event.preventDefault(); focusable[0].focus(); } }
});
$('authorization-form').addEventListener('submit', async event => { event.preventDefault(); const response=$('confirmation').value; if(response.trim()!=='SI') { $('confirmation').setCustomValidity('Escribe SI para autorizar.'); $('confirmation').reportValidity(); return; } $('confirmation').setCustomValidity(''); const button=$('confirm-auth'); button.disabled=true; try { await invoke('confirm_job',{token:pendingToken,response}); pendingToken=''; $('authorization').hidden=true; jobRunning=true; updateControls(); await refreshJob(); } catch(e) { $('authorization').hidden=true; pendingToken=''; error(String(e)); } finally { button.disabled=false; } });
$('confirmation').addEventListener('input',()=> $('confirmation').setCustomValidity(''));
$('stop').addEventListener('click', async () => { try { await invoke('stop_job'); await refreshJob(); } catch(e) { error(String(e)); } });
async function refreshJob() { try { const status=await invoke('job_status'); const wasRunning=jobRunning; jobRunning=status.state==='running' || status.state==='stopping'; $('job-message').textContent=status.message; $('job-badge').textContent=jobRunning ? (status.state==='stopping'?'Deteniendo':'En curso') : status.state==='failed'?'Error':status.state==='completed'?'Finalizado':status.state==='cancelled'?'Detenido':'Sin trabajo activo'; $('job-badge').className=`pill ${jobRunning?'connected':'neutral'}`; updateControls(); if(wasRunning && !jobRunning && status.state!==lastJob && network) { await refreshDevices(); await load(); } lastJob=status.state; } catch(e) { error(String(e)); } }
setInterval(()=>{ if(!$('setup').hidden) refreshJob(); },1000);
setInterval(()=>{ if(network && page===0 && !busy && document.visibilityState==='visible') load(); },10000);
