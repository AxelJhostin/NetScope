use super::{now_ms, AppState};
#[cfg(not(feature = "simulated-ui"))]
use netscope_application::pacing::ProcessLease;
use netscope_application::{
    executor,
    pacing::SharedPacer,
    service::{Authorization, Config, Monitor, Target},
};
use netscope_domain::{InterfaceIpv4, NetworkScope, ProbeMethod};
#[cfg(feature = "simulated-ui")]
use netscope_network as _;
use netscope_storage::SqliteStore;
use serde::{Deserialize, Serialize};
#[cfg(any(target_os = "macos", feature = "simulated-ui", test))]
use std::time::SystemTime;
use std::{
    collections::HashSet,
    net::Ipv4Addr,
    num::NonZeroU16,
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::Duration,
};
use tauri::State;
use tauri_plugin_dialog::DialogExt;

pub struct Job {
    pub cancel: Arc<AtomicBool>,
    pub status: Arc<Mutex<JobStatus>>,
    pub handle: Option<JoinHandle<()>>,
    run: String,
    network: String,
    monitoring: bool,
    freshness_ms: i64,
}
#[derive(Clone, Serialize)]
pub struct JobStatus {
    pub state: String,
    pub message: String,
}
#[derive(Clone)]
pub struct Prepared {
    token: String,
    kind: String,
    network: String,
    scope: NetworkScope,
    methods: Vec<ProbeMethod>,
    targets: Vec<Target>,
    config: Config,
    retention_days: u32,
    concurrency: usize,
}
#[derive(Serialize)]
pub struct Interface {
    id: String,
    address: String,
    prefix: u8,
}
#[derive(Serialize)]
pub struct Device {
    id: String,
    ip: String,
    mac: Option<String>,
    observed: bool,
    last_seen_ms: i64,
    label: Option<String>,
    known: bool,
    current_state: String,
    hostname: Option<String>,
    last_event: Option<String>,
    last_event_ms: Option<i64>,
}
#[derive(Deserialize)]
pub struct JobRequest {
    kind: String,
    network: String,
    interface_id: String,
    address: String,
    icmp: bool,
    tcp_port: Option<u16>,
    devices: Vec<String>,
}
#[derive(Serialize)]
pub struct Preview {
    token: String,
    summary: String,
}

pub fn ensure_idle(job: &mut Option<Job>) -> Result<(), String> {
    if let Some(current) = job {
        if !current.handle.as_ref().is_some_and(JoinHandle::is_finished) {
            return Err("Detén el trabajo y espera a que finalice.".into());
        }
        if let Some(handle) = current.handle.take() {
            let _ = handle.join();
        }
    }
    *job = None;
    Ok(())
}
fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}
fn consume_confirmation(
    slot: &mut Option<Prepared>,
    token: &str,
    response: &str,
) -> Result<Prepared, String> {
    let prepared = slot.take().ok_or("Prepara nuevamente la autorización.")?;
    if token != prepared.token || response.trim() != "SI" {
        return Err("No se autorizó el trabajo.".into());
    }
    Ok(prepared)
}
#[cfg(all(target_os = "macos", not(feature = "simulated-ui")))]
fn current_interfaces() -> Result<Vec<InterfaceIpv4>, String> {
    netscope_network::macos::read_interfaces()
        .map_err(|_| "No se pudieron consultar las interfaces.".into())
}
#[cfg(all(windows, not(feature = "simulated-ui")))]
fn current_interfaces() -> Result<Vec<InterfaceIpv4>, String> {
    netscope_network::windows::read_interfaces()
        .map_err(|_| "No se pudieron consultar las interfaces.".into())
}
#[cfg(all(not(any(target_os = "macos", windows)), not(feature = "simulated-ui")))]
fn current_interfaces() -> Result<Vec<InterfaceIpv4>, String> {
    Err("Los controles de red no están disponibles en esta plataforma.".into())
}
#[cfg(feature = "simulated-ui")]
fn current_interfaces() -> Result<Vec<InterfaceIpv4>, String> {
    Ok(vec![InterfaceIpv4 {
        id: "fixture".into(),
        address: [10, 0, 0, 1].into(),
        prefix: 24,
    }])
}
fn select_interface(
    items: &[InterfaceIpv4],
    id: &str,
    address: &str,
) -> Result<InterfaceIpv4, String> {
    let addr: Ipv4Addr = address.parse().map_err(|_| "Dirección IPv4 inválida.")?;
    let matches: Vec<_> = items
        .iter()
        .filter(|i| i.id == id && i.address == addr)
        .cloned()
        .collect();
    if matches.len() != 1 {
        return Err("La interfaz o dirección ya no está disponible.".into());
    }
    Ok(matches[0].clone())
}
#[tauri::command]
pub async fn choose_new_database(app: tauri::AppHandle) -> Result<Option<String>, String> {
    app.dialog()
        .file()
        .set_file_name("netscope.sqlite")
        .add_filter("Base de datos", &["sqlite", "db"])
        .blocking_save_file()
        .map(|p| {
            p.into_path()
                .map(|p| p.to_string_lossy().into_owned())
                .map_err(|_| "No se pudo seleccionar la ruta.".to_owned())
        })
        .transpose()
}
#[tauri::command]
pub async fn create_database(path: String, state: State<'_, AppState>) -> Result<(), String> {
    let mut job = state
        .2
        .lock()
        .map_err(|_| "No se puede consultar el trabajo.")?;
    ensure_idle(&mut job)?;
    let path = Path::new(&path);
    let store = create_new_store(path)?;
    let lease = super::lease::DatabaseLease::acquire(path)?;
    *state
        .0
        .lock()
        .map_err(|_| "No se puede acceder a la base.")? = Some(store);
    *state.1.lock().map_err(|_| "No se puede guardar la ruta.")? = Some(lease.path.clone());
    *state
        .4
        .lock()
        .map_err(|_| "No se puede guardar el bloqueo.")? = Some(lease);
    *state
        .3
        .lock()
        .map_err(|_| "No se puede actualizar la sesión.")? = None;
    Ok(())
}

fn create_new_store(path: &Path) -> Result<SqliteStore, String> {
    if !path.is_absolute() {
        return Err("Selecciona una ruta absoluta.".into());
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
        .open(path)
        .map_err(|_| "No se pudo crear la base. Elige un archivo que no exista.".to_owned())?;
    SqliteStore::open(path)
        .map_err(|_| "No se pudo inicializar la base; revisa el archivo creado.".to_owned())
}
#[tauri::command]
pub async fn interfaces() -> Result<Vec<Interface>, String> {
    Ok(current_interfaces()?
        .into_iter()
        .filter(|item| item.address.is_private())
        .map(|item| Interface {
            id: item.id,
            address: item.address.to_string(),
            prefix: item.prefix,
        })
        .collect())
}
#[tauri::command]
pub async fn create_network(
    interface_id: String,
    address: String,
    cidr: String,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let mut job = state
        .2
        .lock()
        .map_err(|_| "No se puede consultar el trabajo.")?;
    ensure_idle(&mut job)?;
    let interface = select_interface(&current_interfaces()?, &interface_id, &address)?;
    NetworkScope::validate(&cidr, interface).map_err(|e| format!("Rango no válido: {e:?}"))?;
    let guard = state
        .0
        .lock()
        .map_err(|_| "No se puede acceder a la base.")?;
    let store = guard.as_ref().ok_or("Abre una base primero.")?;
    let network_id = id();
    store
        .create_network(&network_id, &interface_id, &cidr)
        .map_err(|_| "No se pudo crear la red.")?;
    Ok(network_id)
}
#[derive(Serialize)]
pub struct Capabilities {
    icmp: bool,
    discovery: bool,
    simulated: bool,
}
#[tauri::command]
pub async fn capabilities() -> Capabilities {
    supported_capabilities()
}

fn supported_capabilities() -> Capabilities {
    Capabilities {
        icmp: cfg!(target_os = "macos") || cfg!(feature = "simulated-ui"),
        discovery: cfg!(target_os = "macos") || cfg!(feature = "simulated-ui"),
        simulated: cfg!(feature = "simulated-ui"),
    }
}
#[tauri::command]
pub async fn add_target(
    network: String,
    interface_id: String,
    address: String,
    target: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let mut job = state
        .2
        .lock()
        .map_err(|_| "No se puede consultar el trabajo.")?;
    ensure_idle(&mut job)?;
    let interface = select_interface(&current_interfaces()?, &interface_id, &address)?;
    let mut guard = state
        .0
        .lock()
        .map_err(|_| "No se puede acceder a la base.")?;
    let store = guard.as_mut().ok_or("Abre una base primero.")?;
    let saved = store
        .network(&network)
        .map_err(|_| "No se pudo consultar la red.")?
        .ok_or("La red ya no existe.")?;
    if saved.interface_id != interface.id {
        return Err("La interfaz no corresponde a esta red.".into());
    }
    let scope = NetworkScope::validate(&saved.cidr, interface)
        .map_err(|e| format!("Rango no válido: {e:?}"))?;
    let ip: Ipv4Addr = target.parse().map_err(|_| "Dirección IPv4 inválida.")?;
    if !scope.contains_target(ip) {
        return Err("La dirección no pertenece al alcance utilizable.".into());
    }
    store
        .add_manual_target(&network, &id(), ip, now_ms()?)
        .map_err(|_| "No se pudo agregar el destino; puede estar repetido.".into())
}
#[tauri::command]
pub async fn devices(network: String, state: State<'_, AppState>) -> Result<Vec<Device>, String> {
    let jobs = state
        .2
        .lock()
        .map_err(|_| "No se puede consultar el trabajo.")?;
    let guard = state
        .0
        .lock()
        .map_err(|_| "No se puede acceder a la base.")?;
    let store = guard.as_ref().ok_or("Abre una base primero.")?;
    let now = now_ms()?;
    let results = if let Some(job) = jobs.as_ref().filter(|job| {
        job.monitoring
            && job.network == network
            && !job.cancel.load(Ordering::SeqCst)
            && job.handle.as_ref().is_some_and(|h| !h.is_finished())
    }) {
        store
            .recent_session_results(
                &network,
                &job.run,
                now.saturating_sub(job.freshness_ms),
                now,
            )
            .map_err(|_| "No se pudo consultar el estado reciente.")?
    } else {
        Vec::new()
    };
    Ok(store
        .observed_devices(&network)
        .map_err(|_| "No se pudieron consultar los dispositivos.")?
        .into_iter()
        .map(|d| Device {
            current_state: results
                .iter()
                .find(|(id, ip, _)| id == &d.id && ip == &d.ip)
                .map(|(_, _, outcome)| match outcome.as_str() {
                    "response" => "response",
                    "no_response" => "no_response",
                    "local_error" => "local_error",
                    _ => "unknown",
                })
                .unwrap_or("unknown")
                .into(),
            id: d.id,
            ip: d.ip,
            mac: d.mac,
            observed: d.observed,
            last_seen_ms: d.last_seen_ms,
            label: d.label,
            known: d.known,
            hostname: d.hostname,
            last_event: d.last_event,
            last_event_ms: d.last_event_ms,
        })
        .collect())
}
#[tauri::command]
pub async fn update_device_metadata(
    network: String,
    device: String,
    label: String,
    known: bool,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let mut job = state
        .2
        .lock()
        .map_err(|_| "No se puede consultar el trabajo.")?;
    ensure_idle(&mut job)?;
    let guard = state
        .0
        .lock()
        .map_err(|_| "No se puede acceder a la base.")?;
    let store = guard.as_ref().ok_or("Abre una base primero.")?;
    if !store
        .update_device_metadata(&network, &device, &label, known)
        .map_err(|_| "Etiqueta inválida: usa hasta 128 caracteres sin saltos de línea.")?
    {
        return Err("El dispositivo no pertenece a esta red.".into());
    }
    Ok(())
}
fn prepare(
    store: &SqliteStore,
    request: JobRequest,
    items: &[InterfaceIpv4],
) -> Result<(Prepared, String), String> {
    if cfg!(windows) && !supported_capabilities().discovery && request.kind == "discovery" {
        return Err("El descubrimiento ARP de Windows aún no está disponible. Agrega una dirección manualmente.".into());
    }
    if cfg!(windows) && !supported_capabilities().icmp && request.icmp {
        return Err("El adaptador de Windows solo admite TCP por ahora.".into());
    }
    if request.kind != "discovery" && request.kind != "monitoring" {
        return Err("Tipo de trabajo inválido.".into());
    }
    let network = store
        .network(&request.network)
        .map_err(|_| "No se pudo consultar la red.")?
        .ok_or("La red ya no existe.")?;
    if request.interface_id != network.interface_id {
        return Err("La interfaz no corresponde a la red guardada.".into());
    }
    let interface = select_interface(items, &request.interface_id, &request.address)?;
    let scope = NetworkScope::validate(&network.cidr, interface)
        .map_err(|e| format!("Rango no válido: {e:?}"))?;
    let mut methods = Vec::new();
    let mut targets = Vec::new();
    if request.kind == "monitoring" {
        if request.icmp {
            methods.push(ProbeMethod::Icmp);
        }
        if let Some(port) = request.tcp_port {
            methods.push(ProbeMethod::Tcp(
                NonZeroU16::new(port).ok_or("Puerto TCP inválido.")?,
            ));
        }
        if methods.is_empty() || request.devices.is_empty() || request.devices.len() > 256 {
            return Err("Selecciona dispositivos y al menos un método.".into());
        }
        let inventory = store
            .observed_devices(&request.network)
            .map_err(|_| "No se pudo consultar el inventario.")?;
        let mut ids = HashSet::new();
        let mut addresses = HashSet::new();
        for key in &request.devices {
            if !ids.insert(key) {
                return Err("Hay dispositivos duplicados.".into());
            }
            let item = inventory
                .iter()
                .find(|d| &d.id == key)
                .ok_or("Un dispositivo ya no está disponible.")?;
            let ip: Ipv4Addr = item
                .ip
                .parse()
                .map_err(|_| "Hay una dirección inválida en el inventario.")?;
            if !scope.contains_target(ip) || !addresses.insert(ip) {
                return Err(
                    "Hay direcciones fuera del rango o repetidas; revisa el inventario.".into(),
                );
            }
            targets.push(Target {
                device_id: key.clone(),
                address: ip,
                observed: item.observed,
            });
        }
    } else if request.icmp || request.tcp_port.is_some() || !request.devices.is_empty() {
        return Err("El descubrimiento pasivo no usa sondeos.".into());
    }
    let settings = store
        .monitoring_settings()
        .map_err(|_| "No se pudieron leer los ajustes.")?;
    if !settings.valid() {
        return Err("Los ajustes guardados no son válidos.".into());
    }
    let config = Config {
        interval: Duration::from_secs(settings.interval_secs.into()),
        timeout: Duration::from_millis(settings.timeout_ms.into()),
        rate_per_second: settings.rate_per_second,
        threshold: settings.threshold,
        freshness: Duration::from_secs(u64::from(settings.interval_secs) * 2),
    };
    let methods_text = if request.kind == "discovery" {
        if cfg!(feature = "simulated-ui") {
            "SIMULACIÓN: datos ficticios; no envía sondeos ni consulta la red."
        } else {
            "Lectura pasiva de la caché ARP; no envía sondeos. Las entradas pueden ser antiguas."
        }
        .to_owned()
    } else {
        format!("Métodos: {}{}\nDestinos: {}\nIntervalo: {} s; plazo por sondeo: {} ms (ICMP puede tardar 150 ms adicionales al cerrar); tasa máxima: {}/s; umbral: {} intentos; concurrencia: {}.", if request.icmp { "ICMP " } else { "" }, request.tcp_port.map(|p| format!("TCP puerto {p}")).unwrap_or_default(), targets.iter().map(|t| t.address.to_string()).collect::<Vec<_>>().join(", "), settings.interval_secs, settings.timeout_ms, settings.rate_per_second, settings.threshold, settings.concurrency)
    };
    let summary = format!(
        "Interfaz: {} · {}/{}\nRango: {}\n{}\nRetención de sondeos: {}",
        scope.interface().id,
        scope.interface().address,
        scope.interface().prefix,
        network.cidr,
        methods_text,
        if settings.retention_days == 0 {
            "conservar todos".into()
        } else {
            format!(
                "{} días en toda la base; se eliminarán sondeos anteriores al iniciar monitoreo",
                settings.retention_days
            )
        }
    );
    Ok((
        Prepared {
            token: id(),
            kind: request.kind,
            network: request.network,
            scope,
            methods,
            targets,
            config,
            retention_days: settings.retention_days,
            concurrency: settings.concurrency as usize,
        },
        summary,
    ))
}
#[tauri::command]
pub async fn prepare_job(
    request: JobRequest,
    state: State<'_, AppState>,
) -> Result<Preview, String> {
    let mut job = state
        .2
        .lock()
        .map_err(|_| "No se puede consultar el trabajo.")?;
    ensure_idle(&mut job)?;
    *state
        .3
        .lock()
        .map_err(|_| "No se puede preparar la autorización.")? = None;
    let guard = state
        .0
        .lock()
        .map_err(|_| "No se puede acceder a la base.")?;
    let store = guard.as_ref().ok_or("Abre una base primero.")?;
    let (prepared, summary) = prepare(store, request, &current_interfaces()?)?;
    let token = prepared.token.clone();
    *state
        .3
        .lock()
        .map_err(|_| "No se puede preparar la autorización.")? = Some(prepared);
    Ok(Preview { token, summary })
}

#[tauri::command]
pub async fn confirm_job(
    token: String,
    response: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let mut slot = state
        .2
        .lock()
        .map_err(|_| "No se puede consultar el trabajo.")?;
    ensure_idle(&mut slot)?;
    // Every confirmation is single-use, including rejected or stale attempts.
    let prepared = {
        let mut confirmation = state
            .3
            .lock()
            .map_err(|_| "No se puede consultar la autorización.")?;
        consume_confirmation(&mut confirmation, &token, &response)?
    };
    let path = state
        .1
        .lock()
        .map_err(|_| "No se puede acceder a la base.")?
        .clone()
        .ok_or("Abre una base primero.")?;
    let items = current_interfaces()?;
    if !items.contains(prepared.scope.interface()) {
        return Err("La interfaz cambió. Revisa y confirma de nuevo.".into());
    }
    {
        let guard = state
            .0
            .lock()
            .map_err(|_| "No se puede acceder a la base.")?;
        let store = guard.as_ref().ok_or("Abre una base primero.")?;
        let stored = store
            .network(&prepared.network)
            .map_err(|_| "No se pudo consultar la red.")?
            .ok_or("La red ya no existe.")?;
        if stored.interface_id != prepared.scope.interface().id
            || stored.cidr != format!("{}/{}", prepared.scope.network(), prepared.scope.prefix())
        {
            return Err("La red cambió. Confirma de nuevo.".into());
        }
        let inventory = store
            .observed_devices(&prepared.network)
            .map_err(|_| "No se pudo consultar el inventario.")?;
        if prepared.targets.iter().any(|t| {
            !inventory
                .iter()
                .any(|d| d.id == t.device_id && d.ip == t.address.to_string())
        }) {
            return Err("Los dispositivos cambiaron. Confirma de nuevo.".into());
        }
    }
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    let status = Arc::new(Mutex::new(JobStatus {
        state: "running".into(),
        message: "Iniciando trabajo autorizado…".into(),
    }));
    let state_copy = status.clone();
    let run_id = id();
    let job_run = run_id.clone();
    let job_network = prepared.network.clone();
    let monitoring = prepared.kind == "monitoring";
    let freshness_ms = i64::try_from(prepared.config.freshness.as_millis()).unwrap_or(i64::MAX);
    let handle = thread::Builder::new()
        .name("netscope-job".into())
        .spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                run_job(path.as_path(), prepared, &flag, &run_id)
            }))
            .unwrap_or_else(|_| Err("El trabajo terminó inesperadamente.".into()));
            if result.is_err() {
                if let (Ok(store), Ok(now)) = (SqliteStore::open_existing(&path), now_ms()) {
                    let _ = store.finish_run(&run_id, "failed", now);
                }
            }
            let final_status = match result {
                Ok((state, message)) => JobStatus {
                    state: state.into(),
                    message,
                },
                Err(message) => JobStatus {
                    state: "failed".into(),
                    message,
                },
            };
            if let Ok(mut status) = state_copy.lock() {
                *status = final_status;
            }
        })
        .map_err(|_| "No se pudo iniciar el trabajo.")?;
    *slot = Some(Job {
        cancel,
        status,
        handle: Some(handle),
        run: job_run,
        network: job_network,
        monitoring,
        freshness_ms,
    });
    Ok(())
}
#[tauri::command]
pub async fn job_status(state: State<'_, AppState>) -> Result<JobStatus, String> {
    let guard = state
        .2
        .lock()
        .map_err(|_| "No se puede consultar el trabajo.")?;
    match guard.as_ref() {
        None => Ok(JobStatus {
            state: "idle".into(),
            message: "Sin trabajo activo.".into(),
        }),
        Some(job) => {
            let mut status = job
                .status
                .lock()
                .map_err(|_| "No se puede consultar el trabajo.")?;
            if job.handle.as_ref().is_some_and(JoinHandle::is_finished)
                && (status.state == "running" || status.state == "stopping")
            {
                status.state = "failed".into();
                status.message = "El trabajo terminó inesperadamente.".into();
            }
            Ok(status.clone())
        }
    }
}
#[tauri::command]
pub async fn stop_job(state: State<'_, AppState>) -> Result<(), String> {
    let guard = state
        .2
        .lock()
        .map_err(|_| "No se puede consultar el trabajo.")?;
    if let Some(job) = guard.as_ref() {
        if !job.handle.as_ref().is_some_and(JoinHandle::is_finished) {
            job.cancel.store(true, Ordering::SeqCst);
            let mut status = job
                .status
                .lock()
                .map_err(|_| "No se puede consultar el trabajo.")?;
            if status.state == "running" {
                status.state = "stopping".into();
                status.message = "Deteniendo el trabajo…".into();
            }
        }
    }
    Ok(())
}
fn apply_retention(
    monitor: &mut Monitor<'_, SqliteStore>,
    days: u32,
    cancelled: &AtomicBool,
) -> Result<bool, String> {
    if cancelled.load(Ordering::SeqCst) {
        monitor
            .finish(
                netscope_application::service::RunStatus::Cancelled,
                now_ms()?,
            )
            .map_err(|_| "No se pudo cerrar el trabajo cancelado.")?;
        return Ok(false);
    }
    if days > 0 {
        let cutoff = now_ms()?.saturating_sub(i64::from(days) * 86_400_000);
        if monitor.prune_before(cutoff).is_err() {
            let _ = monitor.finish(netscope_application::service::RunStatus::Failed, now_ms()?);
            return Err("No se pudo aplicar la retención.".into());
        }
    }
    Ok(true)
}
#[cfg(all(any(target_os = "macos", windows), not(feature = "simulated-ui")))]
fn run_job(
    path: &Path,
    prepared: Prepared,
    cancelled: &AtomicBool,
    run: &str,
) -> Result<(&'static str, String), String> {
    #[cfg(target_os = "macos")]
    use netscope_application::NetworkAdapter;
    #[cfg(windows)]
    use netscope_network::windows::{WindowsInterfaces, WindowsTcpProbe};
    #[cfg(target_os = "macos")]
    use netscope_network::{
        macos::{MacOsInterfaces, MacOsNeighbors},
        macos_probe::MacOsProbe,
    };
    let mut store = SqliteStore::open_existing(path)
        .map_err(|_| "No se pudo abrir la base para el trabajo.")?;
    if cancelled.load(Ordering::SeqCst) {
        return Ok(("cancelled", "Trabajo cancelado antes de comenzar.".into()));
    }
    let items = current_interfaces()?;
    if !items.contains(prepared.scope.interface()) {
        return Err("La interfaz cambió; autoriza una sesión nueva.".into());
    }
    if prepared.kind == "discovery" {
        #[cfg(windows)]
        {
            Err("El descubrimiento ARP de Windows aún no está disponible.".into())
        }
        #[cfg(target_os = "macos")]
        {
            store
                .start_run(run, &prepared.network, "discovery", now_ms()?)
                .map_err(|_| {
                    "No se pudo iniciar el descubrimiento; puede haber otro trabajo activo."
                        .to_owned()
                })?;
            let result = (|| -> Result<usize, String> {
                if cancelled.load(Ordering::SeqCst) {
                    return Ok(0);
                }
                let neighbors = MacOsNeighbors::read(&prepared.scope, SystemTime::now())
                    .map_err(|_| "No se pudo leer la caché ARP.".to_owned())?;
                if !current_interfaces()?.contains(prepared.scope.interface()) {
                    return Err("La interfaz cambió; se descartó la lectura.".into());
                }
                let observations = neighbors.observations(&prepared.scope);
                let mut saved = 0;
                for observation in observations {
                    if cancelled.load(Ordering::SeqCst) {
                        break;
                    }
                    if !current_interfaces()?.contains(prepared.scope.interface()) {
                        return Err("La interfaz cambió; se detuvo el descubrimiento.".into());
                    }
                    store
                        .record_discovery(run, &prepared.network, &id(), &observation)
                        .map_err(|_| "No se pudo guardar una observación.".to_owned())?;
                    saved += 1;
                }
                Ok(saved)
            })();
            let state = if result.is_err() {
                "failed"
            } else if cancelled.load(Ordering::SeqCst) {
                "cancelled"
            } else {
                "completed"
            };
            store.finish_run(run, state, now_ms()?).map_err(|_| {
                "No se pudo cerrar el descubrimiento; se conservan los datos guardados.".to_owned()
            })?;
            let saved = result?;
            Ok((
                state,
                format!(
                    "{} Se guardaron {saved} observaciones ARP; pueden ser antiguas.",
                    if state == "cancelled" {
                        "Descubrimiento cancelado."
                    } else {
                        "Descubrimiento finalizado."
                    }
                ),
            ))
        }
    } else {
        // Solo un monitor entre instancias compatibles del mismo entorno temporal.
        // La exclusión conservadora mantiene la tasa incluso entre bases distintas.
        let _process_lease =
            ProcessLease::acquire(&std::env::temp_dir().join("netscope-monitor-rate-v1.lock"))
                .map_err(|_| {
                    "Otro monitoreo tiene ocupado el coordinador de tasa; inténtalo cuando termine."
                        .to_owned()
                })?;
        let inventory = store
            .observed_devices(&prepared.network)
            .map_err(|_| "No se pudo consultar el inventario.")?;
        if prepared.targets.iter().any(|target| {
            !inventory.iter().any(|device| {
                device.id == target.device_id && device.ip == target.address.to_string()
            })
        }) {
            return Err("Los dispositivos cambiaron. Confirma una sesión nueva.".into());
        }
        let auth = Authorization::confirm(prepared.scope.clone(), prepared.methods, "SI")
            .ok_or("No se pudo confirmar la sesión.")?;
        let config = prepared.config;
        // Dejar un intervalo desde la adquisición cubre el cambio inmediato
        // desde el monitor de otro proceso que acaba de liberar el bloqueo.
        let mut pacer = SharedPacer::with_initial_delay(Duration::from_secs_f64(
            1.0 / f64::from(config.rate_per_second),
        ))
        .ok_or("No se pudo inicializar el control de tasa.")?;
        let mut monitor = Monitor::start(
            &auth,
            &mut store,
            run,
            &prepared.network,
            prepared.targets,
            config,
            &items,
            now_ms()?,
        )
        .map_err(|_| {
            "No se pudo iniciar el monitoreo; revisa el alcance y otros trabajos.".to_owned()
        })?;
        if !apply_retention(&mut monitor, prepared.retention_days, cancelled)? {
            return Ok((
                "cancelled",
                "Trabajo cancelado antes de aplicar la retención.".into(),
            ));
        }
        #[cfg(target_os = "macos")]
        let result = executor::run_durable_parallel(
            &mut monitor,
            &MacOsProbe::new(prepared.scope.interface().clone()),
            &mut MacOsInterfaces,
            &mut pacer,
            cancelled,
            prepared.concurrency,
        );
        #[cfg(windows)]
        let result = executor::run_durable_parallel(
            &mut monitor,
            &WindowsTcpProbe::new(prepared.scope.interface().clone()),
            &mut WindowsInterfaces,
            &mut pacer,
            cancelled,
            prepared.concurrency,
        );
        if result.is_err() {
            if !monitor.is_finished() {
                let _ = monitor.finish(netscope_application::service::RunStatus::Failed, now_ms()?);
            }
            return Err("El monitoreo se detuvo por un error o un cambio de interfaz.".into());
        }
        Ok((
            "cancelled",
            "Monitoreo detenido. Los resultados guardados se conservan.".into(),
        ))
    }
}
#[cfg(all(not(any(target_os = "macos", windows)), not(feature = "simulated-ui")))]
fn run_job(
    _: &Path,
    _: Prepared,
    _: &AtomicBool,
    _: &str,
) -> Result<(&'static str, String), String> {
    Err("Monitoreo no disponible en esta plataforma.".into())
}

#[cfg(feature = "simulated-ui")]
fn run_job(
    path: &Path,
    prepared: Prepared,
    cancelled: &AtomicBool,
    run: &str,
) -> Result<(&'static str, String), String> {
    use netscope_application::service::{BoundedProbe, InterfaceSource};
    use netscope_domain::{Observation, ObservationSource, ProbeOutcome, ProbeResult};
    #[derive(Clone)]
    struct Fake(InterfaceIpv4);
    impl InterfaceSource for Fake {
        fn interfaces(&mut self) -> Vec<InterfaceIpv4> {
            vec![self.0.clone()]
        }
    }
    impl BoundedProbe for Fake {
        type Error = ();
        fn is_bound_to(&self, interface: &InterfaceIpv4) -> bool {
            self.0 == *interface
        }
        fn supports(&self, _: ProbeMethod) -> bool {
            true
        }
        fn probe(
            &mut self,
            target: Ipv4Addr,
            method: ProbeMethod,
            _: Duration,
            _: &AtomicBool,
        ) -> Result<ProbeResult, ()> {
            Ok(ProbeResult {
                target,
                method,
                outcome: ProbeOutcome::Response {
                    elapsed: Duration::from_millis(4),
                },
                measured_at: SystemTime::now(),
            })
        }
    }
    let mut store = SqliteStore::open_existing(path).map_err(|_| "No se pudo abrir la base.")?;
    if cancelled.load(Ordering::SeqCst) {
        return Ok((
            "cancelled",
            "Trabajo simulado cancelado antes de comenzar.".into(),
        ));
    }
    let interfaces = current_interfaces()?;
    if !interfaces.contains(prepared.scope.interface()) {
        return Err("Interfaz simulada inválida.".into());
    }
    if prepared.kind == "discovery" {
        store
            .start_run(run, &prepared.network, "discovery", now_ms()?)
            .map_err(|_| "No se pudo iniciar el descubrimiento.")?;
        let address = Ipv4Addr::new(10, 0, 0, 2);
        let result = if !cancelled.load(Ordering::SeqCst) && prepared.scope.contains_target(address)
        {
            store
                .record_discovery(
                    run,
                    &prepared.network,
                    &id(),
                    &Observation {
                        ip: address,
                        mac: Some([2, 0, 0, 0, 0, 2]),
                        hostname: Some("Equipo simulado".into()),
                        source: ObservationSource::NeighborTable,
                        observed_at: SystemTime::now(),
                    },
                )
                .map(|_| ())
                .map_err(|_| "No se pudo guardar la observación simulada.")
        } else {
            Ok(())
        };
        let status = if result.is_err() {
            "failed"
        } else if cancelled.load(Ordering::SeqCst) {
            "cancelled"
        } else {
            "completed"
        };
        store
            .finish_run(run, status, now_ms()?)
            .map_err(|_| "No se pudo cerrar el descubrimiento.")?;
        result?;
        return Ok((
            status,
            "Descubrimiento simulado finalizado; no se consultó la red.".into(),
        ));
    }
    let auth = Authorization::confirm(prepared.scope.clone(), prepared.methods, "SI")
        .ok_or("Autorización inválida.")?;
    let mut monitor = Monitor::start(
        &auth,
        &mut store,
        run,
        &prepared.network,
        prepared.targets,
        prepared.config,
        &interfaces,
        now_ms()?,
    )
    .map_err(|_| "No se pudo iniciar la simulación.")?;
    if !apply_retention(&mut monitor, prepared.retention_days, cancelled)? {
        return Ok((
            "cancelled",
            "Trabajo simulado cancelado antes de aplicar la retención.".into(),
        ));
    }
    let mut pacer = SharedPacer::with_initial_delay(Duration::from_millis(100))
        .ok_or("No se pudo iniciar el control de tasa.")?;
    let result = executor::run_durable_parallel(
        &mut monitor,
        &Fake(prepared.scope.interface().clone()),
        &mut Fake(prepared.scope.interface().clone()),
        &mut pacer,
        cancelled,
        prepared.concurrency,
    );
    if result.is_err() {
        if !monitor.is_finished() {
            let _ = monitor.finish(netscope_application::service::RunStatus::Failed, now_ms()?);
        }
        return Err("El monitoreo simulado falló.".into());
    }
    Ok((
        "cancelled",
        "Monitoreo simulado detenido; no se envió tráfico.".into(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use netscope_domain::{Observation, ObservationSource};
    fn fixture() -> (SqliteStore, InterfaceIpv4) {
        let mut store = SqliteStore::in_memory().unwrap();
        store.create_network("n", "fixture", "10.0.0.0/24").unwrap();
        store.start_run("scan", "n", "discovery", 0).unwrap();
        let observation = Observation {
            ip: [10, 0, 0, 2].into(),
            mac: Some([1, 2, 3, 4, 5, 6]),
            hostname: None,
            source: ObservationSource::NeighborTable,
            observed_at: SystemTime::UNIX_EPOCH + Duration::from_secs(1),
        };
        store
            .record_discovery("scan", "n", "d", &observation)
            .unwrap();
        store.finish_run("scan", "completed", 2000).unwrap();
        (
            store,
            InterfaceIpv4 {
                id: "fixture".into(),
                address: [10, 0, 0, 1].into(),
                prefix: 24,
            },
        )
    }
    fn request() -> JobRequest {
        JobRequest {
            kind: "monitoring".into(),
            network: "n".into(),
            interface_id: "fixture".into(),
            address: "10.0.0.1".into(),
            icmp: supported_capabilities().icmp,
            tcp_port: Some(443),
            devices: vec!["d".into()],
        }
    }
    #[test]
    fn preview_binds_scope_methods_and_selected_targets() {
        let (store, interface) = fixture();
        let (prepared, summary) =
            prepare(&store, request(), std::slice::from_ref(&interface)).unwrap();
        assert!(summary.contains("10.0.0.0/24"));
        assert!(summary.contains("10.0.0.2"));
        assert!(summary.contains("TCP puerto 443"));
        assert_eq!(prepared.targets[0].address, Ipv4Addr::new(10, 0, 0, 2));
        assert_eq!(
            prepared.methods.len(),
            if supported_capabilities().icmp { 2 } else { 1 }
        );
        assert!(prepare(&store, request(), &[]).is_err());
        let mut invalid = request();
        invalid.devices = vec!["missing".into()];
        assert!(prepare(&store, invalid, std::slice::from_ref(&interface)).is_err());
        let mut invalid = request();
        invalid.icmp = false;
        invalid.tcp_port = None;
        assert!(prepare(&store, invalid, std::slice::from_ref(&interface)).is_err());
        let mut invalid = request();
        invalid.interface_id = "other".into();
        assert!(prepare(&store, invalid, std::slice::from_ref(&interface)).is_err());
        let mut invalid = request();
        invalid.devices.push("d".into());
        assert!(prepare(&store, invalid, std::slice::from_ref(&interface)).is_err());
    }
    #[cfg(any(not(windows), feature = "simulated-ui"))]
    #[test]
    fn passive_discovery_preview_never_adds_probe_methods() {
        let (store, interface) = fixture();
        let mut req = request();
        req.kind = "discovery".into();
        req.icmp = false;
        req.tcp_port = None;
        req.devices.clear();
        let (prepared, summary) = prepare(&store, req, std::slice::from_ref(&interface)).unwrap();
        assert!(prepared.methods.is_empty());
        assert!(prepared.targets.is_empty());
        assert!(summary.contains("no envía sondeos"));
        let mut req = request();
        req.kind = "discovery".into();
        assert!(prepare(&store, req, &[interface]).is_err());
    }

    #[test]
    fn confirmation_is_explicit_and_single_use() {
        let (store, interface) = fixture();
        let (prepared, _) = prepare(&store, request(), &[interface]).unwrap();
        let token = prepared.token.clone();
        let mut slot = Some(prepared.clone());
        assert!(consume_confirmation(&mut slot, &token, "no").is_err());
        assert!(consume_confirmation(&mut slot, &token, "SI").is_err());
        slot = Some(prepared.clone());
        assert!(consume_confirmation(&mut slot, "wrong", "SI").is_err());
        slot = Some(prepared);
        assert!(consume_confirmation(&mut slot, &token, "SI").is_ok());
        assert!(consume_confirmation(&mut slot, &token, "SI").is_err());
    }

    #[cfg(all(windows, not(feature = "simulated-ui")))]
    #[test]
    fn windows_real_adapter_rejects_discovery_and_icmp() {
        let (store, interface) = fixture();
        let capabilities = supported_capabilities();
        assert!(!capabilities.simulated);
        assert!(!capabilities.discovery);
        assert!(!capabilities.icmp);
        let mut req = request();
        req.kind = "discovery".into();
        req.devices.clear();
        req.tcp_port = None;
        assert!(prepare(&store, req, std::slice::from_ref(&interface)).is_err());
        let mut req = request();
        req.icmp = true;
        assert!(prepare(&store, req, &[interface]).is_err());
    }

    #[cfg(feature = "simulated-ui")]
    #[test]
    fn simulated_adapter_discovers_monitors_exports_and_reopens() {
        let capabilities = supported_capabilities();
        assert!(capabilities.simulated && capabilities.discovery && capabilities.icmp);
        let path = std::env::temp_dir().join(format!("netscope-simulated-flow-{}.sqlite", id()));
        let interfaces = current_interfaces().unwrap();
        assert_eq!(interfaces.len(), 1);
        assert_eq!(interfaces[0].id, "fixture");
        let mut store = create_new_store(&path).unwrap();
        store.create_network("n", "fixture", "10.0.0.0/24").unwrap();
        let mut req = request();
        req.kind = "discovery".into();
        req.icmp = false;
        req.tcp_port = None;
        req.devices.clear();
        let (prepared, summary) = prepare(&store, req, &interfaces).unwrap();
        assert!(summary.contains("SIMULACIÓN"));
        let token = prepared.token.clone();
        let prepared = consume_confirmation(&mut Some(prepared), &token, "SI").unwrap();
        assert_eq!(
            run_job(&path, prepared, &AtomicBool::new(false), "discovery")
                .unwrap()
                .0,
            "completed"
        );
        let inventory = store.observed_devices("n").unwrap();
        assert_eq!(inventory.len(), 1);
        assert_eq!(inventory[0].ip, "10.0.0.2");
        assert!(inventory[0].observed);
        let device = inventory[0].id.clone();
        assert!(store
            .update_device_metadata("n", &device, "Equipo de prueba", true)
            .unwrap());
        let mut req = request();
        req.devices = vec![device];
        let (prepared, _) = prepare(&store, req, &interfaces).unwrap();
        assert_eq!(prepared.methods.len(), 2);
        let token = prepared.token.clone();
        let prepared = consume_confirmation(&mut Some(prepared), &token, "SI").unwrap();
        let cancelled = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancelled.clone();
        let worker_path = path.clone();
        let worker =
            thread::spawn(move || run_job(&worker_path, prepared, &worker_cancel, "monitor"));
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while store.probe_count().unwrap() < 2 && std::time::Instant::now() < deadline {
            thread::sleep(Duration::from_millis(25));
        }
        cancelled.store(true, Ordering::SeqCst);
        assert_eq!(worker.join().unwrap().unwrap().0, "cancelled");
        assert_eq!(store.probe_count().unwrap(), 2);
        assert_eq!(
            store.run_status("monitor").unwrap().as_deref(),
            Some("cancelled")
        );
        let mut csv = Vec::new();
        assert_eq!(
            store.export_probes_csv("n", 0, i64::MAX, &mut csv).unwrap(),
            2
        );
        let csv = String::from_utf8(csv).unwrap();
        assert!(csv.contains("icmp") && csv.contains("tcp"));
        let alerts = store.inbox_alerts("n", 0, 10).unwrap();
        assert!(alerts.iter().any(|alert| alert.kind == "new_device"));
        assert!(alerts.iter().any(|alert| alert.kind == "reachable"));
        assert!(store
            .acknowledge_inbox_alert("n", alerts[0].event_id, now_ms().unwrap())
            .unwrap());
        drop(store);
        let (_lease, mut store, recovered) =
            crate::lease::open_and_recover(&path, now_ms().unwrap()).unwrap();
        assert_eq!(recovered, 0);
        assert_eq!(store.probe_count().unwrap(), 2);
        let inventory = store.observed_devices("n").unwrap();
        assert_eq!(inventory[0].label.as_deref(), Some("Equipo de prueba"));
        assert!(inventory[0].known);
        assert!(store.inbox_alerts("n", 0, 10).unwrap()[0]
            .read_at_ms
            .is_some());
        assert_eq!(store.delete_probe_history("n", 0, i64::MAX).unwrap(), 2);
        assert_eq!(store.probe_count().unwrap(), 0);
        assert_eq!(store.observed_devices("n").unwrap().len(), 1);
        assert_eq!(store.inbox_alerts("n", 0, 10).unwrap().len(), alerts.len());
        drop(store);
        drop(_lease);
        std::fs::remove_file(&path).unwrap();
        let mut lock = path.file_name().unwrap().to_os_string();
        lock.push(".netscope.lock");
        std::fs::remove_file(path.with_file_name(lock)).unwrap();
    }

    #[test]
    fn new_database_is_initialized_without_overwriting_existing_file() {
        let path = std::env::temp_dir().join(format!("netscope-new-{}.sqlite", id()));
        {
            let store = create_new_store(&path).unwrap();
            store.create_network("n", "fixture", "10.0.0.0/24").unwrap();
        }
        assert!(create_new_store(&path).is_err());
        let reopened = SqliteStore::open_existing(&path).unwrap();
        assert_eq!(reopened.network("n").unwrap().unwrap().cidr, "10.0.0.0/24");
        drop(reopened);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn preview_captures_the_saved_settings() {
        let (store, interface) = fixture();
        store
            .set_monitoring_settings(netscope_storage::MonitoringSettings {
                interval_secs: 90,
                timeout_ms: 1500,
                rate_per_second: 4,
                threshold: 2,
                retention_days: 0,
                concurrency: 1,
            })
            .unwrap();
        let (prepared, summary) = prepare(&store, request(), &[interface]).unwrap();
        assert!(summary.contains("Intervalo: 90 s"));
        assert!(summary.contains("1500 ms"));
        assert!(summary.contains("4/s"));
        assert!(summary.contains("umbral: 2"));
        assert_eq!(prepared.config.interval, Duration::from_secs(90));
        store
            .set_monitoring_settings(netscope_storage::MonitoringSettings {
                interval_secs: 30,
                timeout_ms: 250,
                rate_per_second: 1,
                threshold: 1,
                retention_days: 0,
                concurrency: 1,
            })
            .unwrap();
        assert_eq!(prepared.config.interval, Duration::from_secs(90));
    }

    #[test]
    fn retention_does_not_run_after_cancellation_and_preserves_history() {
        use netscope_domain::{ProbeOutcome, ProbeResult};
        let (mut store, interface) = fixture();
        store.start_run("old", "n", "monitoring", 0).unwrap();
        store
            .record_probe(
                "old",
                "d",
                &ProbeResult {
                    target: [10, 0, 0, 2].into(),
                    method: ProbeMethod::Icmp,
                    outcome: ProbeOutcome::NoResponse,
                    measured_at: SystemTime::UNIX_EPOCH + Duration::from_secs(10),
                },
            )
            .unwrap();
        store.finish_run("old", "completed", 11_000).unwrap();
        let (prepared, _) = prepare(&store, request(), std::slice::from_ref(&interface)).unwrap();
        let auth = Authorization::confirm(prepared.scope, prepared.methods, "SI").unwrap();
        let mut monitor = Monitor::start(
            &auth,
            &mut store,
            "new",
            "n",
            prepared.targets,
            prepared.config,
            &[interface],
            12_000,
        )
        .unwrap();
        assert!(!apply_retention(&mut monitor, 1, &AtomicBool::new(true)).unwrap());
        assert!(monitor.is_finished());
        assert_eq!(store.probe_count().unwrap(), 1);
        assert_eq!(
            store.run_status("new").unwrap().as_deref(),
            Some("cancelled")
        );
    }

    #[test]
    fn retention_runs_after_successful_monitor_start() {
        use netscope_domain::{ProbeOutcome, ProbeResult};
        let (mut store, interface) = fixture();
        store.start_run("old", "n", "monitoring", 0).unwrap();
        store
            .record_probe(
                "old",
                "d",
                &ProbeResult {
                    target: [10, 0, 0, 2].into(),
                    method: ProbeMethod::Icmp,
                    outcome: ProbeOutcome::NoResponse,
                    measured_at: SystemTime::UNIX_EPOCH + Duration::from_secs(10),
                },
            )
            .unwrap();
        store.finish_run("old", "completed", 11_000).unwrap();
        let (prepared, _) = prepare(&store, request(), std::slice::from_ref(&interface)).unwrap();
        let auth = Authorization::confirm(prepared.scope, prepared.methods, "SI").unwrap();
        let mut monitor = Monitor::start(
            &auth,
            &mut store,
            "new",
            "n",
            prepared.targets,
            prepared.config,
            &[interface],
            12_000,
        )
        .unwrap();
        assert!(apply_retention(&mut monitor, 1, &AtomicBool::new(false)).unwrap());
        monitor
            .finish(netscope_application::service::RunStatus::Completed, 13_000)
            .unwrap();
        assert_eq!(store.probe_count().unwrap(), 0);
        assert_eq!(
            store.run_status("new").unwrap().as_deref(),
            Some("completed")
        );
    }

    #[cfg(feature = "simulated-ui")]
    #[test]
    fn rejected_monitor_start_never_prunes_previous_probes() {
        use netscope_domain::{ProbeOutcome, ProbeResult};
        let path =
            std::env::temp_dir().join(format!("netscope-retention-rejected-{}.sqlite", id()));
        let interface = InterfaceIpv4 {
            id: "fixture".into(),
            address: [10, 0, 0, 1].into(),
            prefix: 24,
        };
        let prepared = {
            let mut store = create_new_store(&path).unwrap();
            store.create_network("n", "fixture", "10.0.0.0/24").unwrap();
            store.start_run("scan", "n", "discovery", 0).unwrap();
            store
                .record_discovery(
                    "scan",
                    "n",
                    "d",
                    &Observation {
                        ip: [10, 0, 0, 2].into(),
                        mac: None,
                        hostname: None,
                        source: ObservationSource::NeighborTable,
                        observed_at: SystemTime::UNIX_EPOCH + Duration::from_secs(1),
                    },
                )
                .unwrap();
            store.finish_run("scan", "completed", 2000).unwrap();
            store.start_run("old", "n", "monitoring", 2000).unwrap();
            store
                .record_probe(
                    "old",
                    "d",
                    &ProbeResult {
                        target: [10, 0, 0, 2].into(),
                        method: ProbeMethod::Icmp,
                        outcome: ProbeOutcome::NoResponse,
                        measured_at: SystemTime::UNIX_EPOCH + Duration::from_secs(10),
                    },
                )
                .unwrap();
            store.finish_run("old", "completed", 11_000).unwrap();
            let mut prepared = prepare(&store, request(), &[interface]).unwrap().0;
            prepared.retention_days = 1;
            store
                .start_run("conflict", "n", "monitoring", 12_000)
                .unwrap();
            prepared
        };
        assert!(run_job(&path, prepared, &AtomicBool::new(false), "new").is_err());
        let store = SqliteStore::open_existing(&path).unwrap();
        assert_eq!(store.probe_count().unwrap(), 1);
        drop(store);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn simulated_desktop_session_persists_stops_and_recovers() {
        use netscope_application::service::{BoundedProbe, InterfaceSource, Pacer, RunStatus};
        use netscope_domain::{ProbeOutcome, ProbeResult};
        use std::time::{Instant, UNIX_EPOCH};
        struct Interfaces(InterfaceIpv4);
        impl InterfaceSource for Interfaces {
            fn interfaces(&mut self) -> Vec<InterfaceIpv4> {
                vec![self.0.clone()]
            }
        }
        struct Fast;
        impl Pacer for Fast {
            fn wait(&mut self, _: Duration, cancelled: &AtomicBool) -> bool {
                !cancelled.load(Ordering::SeqCst)
            }
        }
        struct Fake(InterfaceIpv4);
        impl BoundedProbe for Fake {
            type Error = ();
            fn is_bound_to(&self, interface: &InterfaceIpv4) -> bool {
                self.0 == *interface
            }
            fn supports(&self, _: ProbeMethod) -> bool {
                true
            }
            fn probe(
                &mut self,
                target: Ipv4Addr,
                method: ProbeMethod,
                _: Duration,
                _: &AtomicBool,
            ) -> Result<ProbeResult, ()> {
                Ok(ProbeResult {
                    target,
                    method,
                    outcome: ProbeOutcome::Response {
                        elapsed: Duration::from_millis(4),
                    },
                    measured_at: UNIX_EPOCH + Duration::from_secs(10),
                })
            }
        }
        let path = std::env::temp_dir().join(format!("netscope-desktop-flow-{}.sqlite", id()));
        let interface = InterfaceIpv4 {
            id: "fixture".into(),
            address: [10, 0, 0, 1].into(),
            prefix: 24,
        };
        {
            let mut store = create_new_store(&path).unwrap();
            let _lease = crate::lease::DatabaseLease::acquire(&path).unwrap();
            store.create_network("n", "fixture", "10.0.0.0/24").unwrap();
            store.start_run("scan", "n", "discovery", 0).unwrap();
            store
                .record_discovery(
                    "scan",
                    "n",
                    "d",
                    &Observation {
                        ip: [10, 0, 0, 2].into(),
                        mac: Some([1, 2, 3, 4, 5, 6]),
                        hostname: None,
                        source: ObservationSource::NeighborTable,
                        observed_at: UNIX_EPOCH + Duration::from_secs(1),
                    },
                )
                .unwrap();
            store.finish_run("scan", "completed", 2000).unwrap();
            for (run, close) in [("first", true), ("interrupted", false)] {
                let mut req = request();
                req.icmp = false;
                let (prepared, summary) =
                    prepare(&store, req, std::slice::from_ref(&interface)).unwrap();
                assert!(summary.contains("10.0.0.2"));
                let mut slot = Some(prepared.clone());
                assert!(consume_confirmation(&mut slot, &prepared.token, "no").is_err());
                slot = Some(prepared.clone());
                let prepared = consume_confirmation(&mut slot, &prepared.token, "SI").unwrap();
                let auth =
                    Authorization::confirm(prepared.scope.clone(), prepared.methods, "SI").unwrap();
                let config = Config {
                    interval: Duration::from_secs(30),
                    timeout: Duration::from_secs(1),
                    rate_per_second: 10,
                    threshold: 1,
                    freshness: Duration::from_secs(60),
                };
                let mut monitor = Monitor::start(
                    &auth,
                    &mut store,
                    run,
                    "n",
                    prepared.targets,
                    config,
                    std::slice::from_ref(&interface),
                    3000,
                )
                .unwrap();
                assert_eq!(
                    monitor
                        .cycle(
                            &mut Fake(interface.clone()),
                            &mut Interfaces(interface.clone()),
                            &mut Fast,
                            &AtomicBool::new(false),
                            || (UNIX_EPOCH + Duration::from_secs(10), 10_000),
                            Instant::now() + Duration::from_secs(1)
                        )
                        .unwrap(),
                    1
                );
                while monitor.stage_next_alert(10_001).unwrap().is_some() {}
                if close {
                    monitor.finish(RunStatus::Cancelled, 11_000).unwrap();
                }
            }
        }
        {
            let (_lease, mut store, recovered) =
                crate::lease::open_and_recover(&path, 12_000).unwrap();
            assert_eq!(recovered, 1);
            assert_eq!(
                store.run_status("first").unwrap().as_deref(),
                Some("cancelled")
            );
            assert_eq!(
                store.run_status("interrupted").unwrap().as_deref(),
                Some("interrupted")
            );
            assert_eq!(store.probe_count().unwrap(), 2);
            assert_eq!(store.inbox_alerts("n", 0, 10).unwrap().len(), 2);
            let event = store.inbox_alerts("n", 0, 10).unwrap()[0].event_id;
            assert!(store.acknowledge_inbox_alert("n", event, 13_000).unwrap());
        }
        {
            let (_lease, store, recovered) = crate::lease::open_and_recover(&path, 14_000).unwrap();
            assert_eq!(recovered, 0);
            assert_eq!(
                store.inbox_alerts("n", 0, 10).unwrap()[0].read_at_ms,
                Some(13_000)
            );
            assert_eq!(store.probe_count().unwrap(), 2);
        }
        let mut lock = path.file_name().unwrap().to_os_string();
        lock.push(".netscope.lock");
        std::fs::remove_file(path.with_file_name(lock)).unwrap();
        std::fs::remove_file(path).unwrap();
    }
}
