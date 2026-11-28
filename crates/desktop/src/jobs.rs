use super::{now_ms, AppState};
use netscope_application::{
    executor,
    pacing::{ProcessLease, SharedPacer},
    service::{Authorization, Config, Monitor, Target},
};
use netscope_domain::{InterfaceIpv4, NetworkScope, ProbeMethod};
use netscope_storage::SqliteStore;
use serde::{Deserialize, Serialize};
#[cfg(any(target_os = "macos", test))]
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
#[cfg(target_os = "macos")]
fn current_interfaces() -> Result<Vec<InterfaceIpv4>, String> {
    netscope_network::macos::read_interfaces()
        .map_err(|_| "No se pudieron consultar las interfaces.".into())
}
#[cfg(windows)]
fn current_interfaces() -> Result<Vec<InterfaceIpv4>, String> {
    netscope_network::windows::read_interfaces()
        .map_err(|_| "No se pudieron consultar las interfaces.".into())
}
#[cfg(not(any(target_os = "macos", windows)))]
fn current_interfaces() -> Result<Vec<InterfaceIpv4>, String> {
    Err("Los controles de red no están disponibles en esta plataforma.".into())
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
}
#[tauri::command]
pub async fn capabilities() -> Capabilities {
    Capabilities {
        icmp: cfg!(target_os = "macos"),
        discovery: cfg!(target_os = "macos"),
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
    let guard = state
        .0
        .lock()
        .map_err(|_| "No se puede acceder a la base.")?;
    let store = guard.as_ref().ok_or("Abre una base primero.")?;
    Ok(store
        .observed_devices(&network)
        .map_err(|_| "No se pudieron consultar los dispositivos.")?
        .into_iter()
        .map(|d| Device {
            id: d.id,
            ip: d.ip,
            mac: d.mac,
            observed: d.observed,
            last_seen_ms: d.last_seen_ms,
            label: d.label,
            hostname: d.hostname,
            last_event: d.last_event,
            last_event_ms: d.last_event_ms,
        })
        .collect())
}
fn prepare(
    store: &SqliteStore,
    request: JobRequest,
    items: &[InterfaceIpv4],
) -> Result<(Prepared, String), String> {
    if cfg!(windows) && request.kind == "discovery" {
        return Err("El descubrimiento ARP de Windows aún no está disponible. Agrega una dirección manualmente.".into());
    }
    if cfg!(windows) && request.icmp {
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
    let methods_text = if request.kind == "discovery" {
        "Lectura pasiva de la caché ARP; no envía sondeos. Las entradas pueden ser antiguas."
            .to_owned()
    } else {
        format!("Métodos: {}{}\nDestinos: {}\nIntervalo: 60 s; plazo por sondeo: 1 s (ICMP puede tardar 150 ms adicionales al cerrar); tasa máxima: 10/s.", if request.icmp { "ICMP " } else { "" }, request.tcp_port.map(|p| format!("TCP puerto {p}")).unwrap_or_default(), targets.iter().map(|t| t.address.to_string()).collect::<Vec<_>>().join(", "))
    };
    let summary = format!(
        "Interfaz: {} · {}/{}\nRango: {}\n{}",
        scope.interface().id,
        scope.interface().address,
        scope.interface().prefix,
        network.cidr,
        methods_text
    );
    Ok((
        Prepared {
            token: id(),
            kind: request.kind,
            network: request.network,
            scope,
            methods,
            targets,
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
#[cfg(any(target_os = "macos", windows))]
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
        let config = Config {
            interval: Duration::from_secs(60),
            timeout: Duration::from_secs(1),
            rate_per_second: 10,
            threshold: 3,
            freshness: Duration::from_secs(120),
        };
        // Dejar un intervalo desde la adquisición cubre el cambio inmediato
        // desde el monitor de otro proceso que acaba de liberar el bloqueo.
        let mut pacer = SharedPacer::with_initial_delay(Duration::from_millis(100))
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
        #[cfg(target_os = "macos")]
        let result = executor::run_durable(
            &mut monitor,
            &mut MacOsProbe::new(prepared.scope.interface().clone()),
            &mut MacOsInterfaces,
            &mut pacer,
            cancelled,
        );
        #[cfg(windows)]
        let result = executor::run_durable(
            &mut monitor,
            &mut WindowsTcpProbe::new(prepared.scope.interface().clone()),
            &mut WindowsInterfaces,
            &mut pacer,
            cancelled,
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
#[cfg(not(any(target_os = "macos", windows)))]
fn run_job(
    _: &Path,
    _: Prepared,
    _: &AtomicBool,
    _: &str,
) -> Result<(&'static str, String), String> {
    Err("Monitoreo no disponible en esta plataforma.".into())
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
            icmp: !cfg!(windows),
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
        assert_eq!(prepared.methods.len(), if cfg!(windows) { 1 } else { 2 });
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
    #[cfg(not(windows))]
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
}
