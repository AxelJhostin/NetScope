use crate::{jobs, AppState};
use tauri::State;

/// El borrado solo cubre sondeos: nunca elimina inventario ni alertas.
#[tauri::command]
pub async fn delete_probe_history(
    network: String,
    from_ms: i64,
    until_ms: i64,
    confirmation: String,
    state: State<'_, AppState>,
) -> Result<usize, String> {
    if confirmation != "BORRAR" {
        return Err("Escribe BORRAR para confirmar.".into());
    }
    let mut active = state
        .2
        .lock()
        .map_err(|_| "No se puede consultar el trabajo.")?;
    jobs::ensure_idle(&mut active)?;
    let mut guard = state
        .0
        .lock()
        .map_err(|_| "No se puede acceder a la base.")?;
    let store = guard.as_mut().ok_or("Abre una base primero.")?;
    store
        .delete_probe_history(&network, from_ms, until_ms)
        .map_err(|_| {
            "No se pudo borrar: revisa la red, el rango y que no haya trabajos activos.".into()
        })
}
