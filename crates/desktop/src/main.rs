#![forbid(unsafe_code)]
use netscope_application::alerts::{acknowledge_alert, list_alerts};
use netscope_storage::SqliteStore;
use serde::Serialize;
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};
use tauri::{Manager, State};
use tauri_plugin_dialog::DialogExt;

mod device_detail;
mod jobs;
mod lease;
#[derive(Default)]
struct AppState(
    Mutex<Option<SqliteStore>>,
    Mutex<Option<PathBuf>>,
    Mutex<Option<jobs::Job>>,
    Mutex<Option<jobs::Prepared>>,
    Mutex<Option<lease::DatabaseLease>>,
);
impl Drop for AppState {
    fn drop(&mut self) {
        if let Ok(job) = self.2.get_mut() {
            if let Some(mut job) = job.take() {
                job.cancel.store(true, std::sync::atomic::Ordering::SeqCst);
                if let Some(handle) = job.handle.take() {
                    let _ = handle.join();
                };
            }
        }
    }
}

fn stop_and_join(state: &AppState) {
    if let Ok(mut slot) = state.2.lock() {
        if let Some(mut job) = slot.take() {
            job.cancel.store(true, std::sync::atomic::Ordering::SeqCst);
            if let Some(handle) = job.handle.take() {
                let _ = handle.join();
            }
        }
    }
}
#[derive(Serialize)]
struct Network {
    id: String,
    interface: String,
    cidr: String,
}
#[derive(Serialize)]
struct Alert {
    id: String,
    device: Option<String>,
    kind: String,
    occurred_at_ms: i64,
    read_at_ms: Option<i64>,
}
fn now_ms() -> Result<i64, String> {
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "El reloj del sistema no es válido".to_owned())?
        .as_millis();
    i64::try_from(ms).map_err(|_| "El reloj del sistema no es válido".to_owned())
}
#[tauri::command]
async fn choose_database(app: tauri::AppHandle) -> Result<Option<String>, String> {
    app.dialog()
        .file()
        .add_filter("Base de datos", &["sqlite", "sqlite3", "db"])
        .blocking_pick_file()
        .map(|path| {
            path.into_path()
                .map(|path| path.to_string_lossy().into_owned())
                .map_err(|_| "No se pudo abrir la ruta elegida.".to_owned())
        })
        .transpose()
}
#[tauri::command]
async fn open_database(path: String, state: State<'_, AppState>) -> Result<usize, String> {
    let mut active = state
        .2
        .lock()
        .map_err(|_| "No se puede consultar el trabajo.".to_owned())?;
    jobs::ensure_idle(&mut active)?;
    let path = Path::new(&path);
    if !path.is_absolute() || !path.is_file() {
        return Err("Selecciona una ruta absoluta a una base existente.".into());
    }
    SqliteStore::validate_existing(path)
        .map_err(|_| "No se pudo abrir la base de NetScope.".to_owned())?;
    let canonical = path
        .canonicalize()
        .map_err(|_| "No se pudo resolver la ruta de la base.".to_owned())?;
    if state
        .4
        .lock()
        .map_err(|_| "No se puede consultar el bloqueo.")?
        .as_ref()
        .is_some_and(|lease| lease.path == canonical)
    {
        return Ok(0);
    }
    let (lease, store, recovered) = lease::open_and_recover(&canonical, now_ms()?)?;
    *state
        .0
        .lock()
        .map_err(|_| "No se puede acceder a la base.".to_owned())? = Some(store);
    *state
        .1
        .lock()
        .map_err(|_| "No se puede acceder a la ruta.".to_owned())? = Some(lease.path.clone());
    *state
        .4
        .lock()
        .map_err(|_| "No se puede guardar el bloqueo.")? = Some(lease);
    *state
        .3
        .lock()
        .map_err(|_| "No se puede actualizar la sesión.".to_owned())? = None;
    Ok(recovered)
}
#[tauri::command]
async fn networks(after: String, state: State<'_, AppState>) -> Result<Vec<Network>, String> {
    let guard = state
        .0
        .lock()
        .map_err(|_| "No se puede acceder a la base.".to_owned())?;
    let store = guard.as_ref().ok_or("Abre una base de datos primero.")?;
    Ok(store
        .networks(&after, 100)
        .map_err(|_| "No se pudieron cargar las redes.".to_owned())?
        .into_iter()
        .map(|n| Network {
            id: n.id,
            interface: n.interface_id,
            cidr: n.cidr,
        })
        .collect())
}
#[tauri::command]
async fn alerts(
    network: String,
    after: String,
    state: State<'_, AppState>,
) -> Result<Vec<Alert>, String> {
    let mut guard = state
        .0
        .lock()
        .map_err(|_| "No se puede acceder a la base.".to_owned())?;
    let store = guard.as_mut().ok_or("Abre una base de datos primero.")?;
    let after: i64 = after.parse().map_err(|_| "Cursor inválido".to_owned())?;
    Ok(list_alerts(store, &network, after, 50, now_ms()?)
        .map_err(|_| "No se pudieron cargar las alertas.".to_owned())?
        .into_iter()
        .map(|a| Alert {
            id: a.id.to_string(),
            device: a.device_id,
            kind: a.kind,
            occurred_at_ms: a.occurred_at_ms,
            read_at_ms: a.read_at_ms,
        })
        .collect())
}
#[tauri::command]
async fn acknowledge(
    network: String,
    id: String,
    state: State<'_, AppState>,
) -> Result<bool, String> {
    let mut guard = state
        .0
        .lock()
        .map_err(|_| "No se puede acceder a la base.".to_owned())?;
    let store = guard.as_mut().ok_or("Abre una base de datos primero.")?;
    let id: i64 = id
        .parse()
        .map_err(|_| "Identificador inválido".to_owned())?;
    acknowledge_alert(store, &network, id, now_ms()?)
        .map_err(|_| "No se pudo actualizar la alerta.".to_owned())
}
fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::default())
        .on_window_event(|window, event| {
            if matches!(event, tauri::WindowEvent::CloseRequested { .. }) {
                let state = window.state::<AppState>();
                stop_and_join(&state);
            }
        })
        .invoke_handler(tauri::generate_handler![
            choose_database,
            open_database,
            networks,
            alerts,
            acknowledge,
            jobs::choose_new_database,
            jobs::create_database,
            jobs::interfaces,
            jobs::create_network,
            jobs::devices,
            device_detail::device_report,
            jobs::capabilities,
            jobs::add_target,
            jobs::prepare_job,
            jobs::confirm_job,
            jobs::job_status,
            jobs::stop_job
        ])
        .build(tauri::generate_context!())
        .expect("No se pudo iniciar NetScope")
        .run(|app, event| {
            if matches!(event, tauri::RunEvent::ExitRequested { .. }) {
                stop_and_join(&app.state::<AppState>());
            }
        });
}
