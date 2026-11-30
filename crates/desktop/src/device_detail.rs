use crate::AppState;
use netscope_domain::{ProbeMethod, ProbeOutcome};
use netscope_storage::SqliteStore;
use serde::Serialize;
use std::time::UNIX_EPOCH;
use tauri::State;

#[derive(Serialize)]
pub struct MethodMetrics {
    method: String,
    responses: usize,
    average_ms: Option<f64>,
    icmp_loss: Option<f64>,
}
#[derive(Serialize)]
pub struct HistoryItem {
    id: String,
    at_ms: i64,
    description: String,
    extra: Option<String>,
}
#[derive(Serialize)]
pub struct DetailReport {
    metrics: Vec<MethodMetrics>,
    history: Vec<HistoryItem>,
    has_more: bool,
}
#[derive(Serialize)]
pub struct LatencyPoint {
    at_ms: i64,
    latency_ms: f64,
}
#[derive(Serialize)]
pub struct NetworkSummary {
    observed: usize,
    manual: usize,
    unread: i64,
}

fn latency(
    store: &SqliteStore,
    network: &str,
    device: &str,
    method: &str,
    port: Option<u16>,
) -> Result<Vec<LatencyPoint>, String> {
    if network.is_empty() || device.is_empty() || network.len() > 128 || device.len() > 128 {
        return Err("Solicitud inválida.".into());
    }
    if !store
        .device_in_network(network, device)
        .map_err(|_| "No se pudo consultar el dispositivo.")?
    {
        return Err("El dispositivo no pertenece a esta red.".into());
    }
    let method = match (method, port) {
        ("icmp", None) => ProbeMethod::Icmp,
        ("tcp", Some(port)) => {
            ProbeMethod::Tcp(std::num::NonZeroU16::new(port).ok_or("Puerto inválido.")?)
        }
        _ => return Err("Método inválido.".into()),
    };
    Ok(store
        .recent_latency(device, method, 120)
        .map_err(|_| "No se pudo consultar la latencia.")?
        .into_iter()
        .map(|(at_ms, latency_ms)| LatencyPoint { at_ms, latency_ms })
        .collect())
}

#[tauri::command]
pub async fn latency_series(
    network: String,
    device: String,
    method: String,
    port: Option<u16>,
    state: State<'_, AppState>,
) -> Result<Vec<LatencyPoint>, String> {
    let guard = state
        .0
        .lock()
        .map_err(|_| "No se puede acceder a la base.")?;
    latency(
        guard.as_ref().ok_or("Abre una base primero.")?,
        &network,
        &device,
        &method,
        port,
    )
}

#[tauri::command]
pub async fn network_summary(
    network: String,
    state: State<'_, AppState>,
) -> Result<NetworkSummary, String> {
    if network.is_empty() || network.len() > 128 {
        return Err("Red inválida.".into());
    }
    let guard = state
        .0
        .lock()
        .map_err(|_| "No se puede acceder a la base.")?;
    let store = guard.as_ref().ok_or("Abre una base primero.")?;
    if store
        .network(&network)
        .map_err(|_| "No se pudo consultar la red.")?
        .is_none()
    {
        return Err("La red no existe.".into());
    }
    let devices = store
        .observed_devices(&network)
        .map_err(|_| "No se pudo consultar el inventario.")?;
    let observed = devices.iter().filter(|d| d.observed).count();
    let manual = devices.len() - observed;
    let unread = store
        .unread_event_count(&network)
        .map_err(|_| "No se pudieron contar las alertas.")?;
    Ok(NetworkSummary {
        observed,
        manual,
        unread,
    })
}
fn method_name(method: ProbeMethod) -> String {
    match method {
        ProbeMethod::Icmp => "ICMP".into(),
        ProbeMethod::Tcp(port) => format!("TCP {}", port),
    }
}

fn report(
    store: &SqliteStore,
    network: &str,
    device: &str,
    kind: &str,
    after: i64,
    from_ms: i64,
    until_ms: i64,
) -> Result<DetailReport, String> {
    if network.is_empty()
        || device.is_empty()
        || network.len() > 128
        || device.len() > 128
        || after < 0
        || from_ms < 0
        || until_ms <= from_ms
        || !matches!(kind, "probes" | "events" | "observations")
    {
        return Err("Solicitud de historial inválida.".into());
    }
    if !store
        .device_in_network(network, device)
        .map_err(|_| "No se pudo consultar el dispositivo.")?
    {
        return Err("El dispositivo no pertenece a esta red.".into());
    }
    let mut metrics = Vec::new();
    for method in store
        .probe_methods(device)
        .map_err(|_| "No se pudieron consultar los métodos.")?
    {
        let m = store
            .metrics(device, 0, i64::MAX, method)
            .map_err(|_| "No se pudieron calcular las métricas.")?;
        metrics.push(MethodMetrics {
            method: method_name(method),
            responses: m.responses,
            average_ms: m.average_latency.map(|d| d.as_secs_f64() * 1000.0),
            icmp_loss: m.icmp_loss,
        });
    }
    let mut history: Vec<HistoryItem> = match kind {
        "probes" => store
            .probe_history(device, from_ms, until_ms, after, 51)
            .map_err(|_| "No se pudieron cargar los sondeos.")?
            .into_iter()
            .map(|p| {
                let (outcome, extra) = match p.result.outcome {
                    ProbeOutcome::Response { elapsed } => (
                        "Respuesta",
                        Some(format!("{:.2} ms", elapsed.as_secs_f64() * 1000.0)),
                    ),
                    ProbeOutcome::NoResponse => ("Sin respuesta", None),
                    ProbeOutcome::LocalError => ("Error local", None),
                    ProbeOutcome::Cancelled => ("Cancelado", None),
                };
                HistoryItem {
                    id: p.id.to_string(),
                    at_ms: p
                        .result
                        .measured_at
                        .duration_since(UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_millis() as i64,
                    description: format!("{} · {}", method_name(p.result.method), outcome),
                    extra,
                }
            })
            .collect(),
        "events" => store
            .event_history(device, from_ms, until_ms, after, 51)
            .map_err(|_| "No se pudieron cargar los eventos.")?
            .into_iter()
            .map(|e| HistoryItem {
                id: e.id.to_string(),
                at_ms: e.occurred_at_ms,
                description: match e.kind.as_str() {
                    "new_device" => "Dispositivo observado",
                    "reachable" => "Alcanzable",
                    "no_response" => "Sin respuesta",
                    _ => "Evento registrado",
                }
                .into(),
                extra: None,
            })
            .collect(),
        _ => store
            .observation_history(device, from_ms, until_ms, after, 51)
            .map_err(|_| "No se pudieron cargar las observaciones.")?
            .into_iter()
            .map(|o| HistoryItem {
                id: o.id.to_string(),
                at_ms: o.observed_at_ms,
                description: format!("{} · caché ARP", o.ip),
                extra: o.mac,
            })
            .collect(),
    };
    let has_more = history.len() > 50;
    history.truncate(50);
    Ok(DetailReport {
        metrics,
        history,
        has_more,
    })
}

#[tauri::command]
pub async fn device_report(
    network: String,
    device: String,
    kind: String,
    after: String,
    from_ms: i64,
    until_ms: i64,
    state: State<'_, AppState>,
) -> Result<DetailReport, String> {
    let after = after.parse().map_err(|_| "Cursor inválido.")?;
    let guard = state
        .0
        .lock()
        .map_err(|_| "No se puede acceder a la base.")?;
    report(
        guard.as_ref().ok_or("Abre una base primero.")?,
        &network,
        &device,
        &kind,
        after,
        from_ms,
        until_ms,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use netscope_domain::ProbeResult;
    use std::time::Duration;
    #[test]
    fn report_separates_methods_limits_history_and_checks_network() {
        let mut store = SqliteStore::in_memory().unwrap();
        store.create_network("n", "fixture", "10.0.0.0/24").unwrap();
        store
            .create_network("other", "other", "10.0.1.0/24")
            .unwrap();
        store.create_device("d", "n", 0).unwrap();
        store.start_run("r", "n", "monitoring", 0).unwrap();
        let tcp = ProbeMethod::Tcp(std::num::NonZeroU16::new(443).unwrap());
        for i in 0..52 {
            store
                .record_probe(
                    "r",
                    "d",
                    &ProbeResult {
                        target: [10, 0, 0, 2].into(),
                        method: if i == 0 { tcp } else { ProbeMethod::Icmp },
                        outcome: match i {
                            1 => ProbeOutcome::NoResponse,
                            2 => ProbeOutcome::LocalError,
                            3 => ProbeOutcome::Cancelled,
                            _ => ProbeOutcome::Response {
                                elapsed: Duration::from_millis(10),
                            },
                        },
                        measured_at: UNIX_EPOCH + Duration::from_millis(i + 1),
                    },
                )
                .unwrap();
        }
        let first = report(&store, "n", "d", "probes", 0, 0, i64::MAX).unwrap();
        assert_eq!(first.metrics.len(), 2);
        assert_eq!(first.metrics[0].method, "ICMP");
        assert_eq!(first.metrics[0].responses, 48);
        assert_eq!(first.metrics[0].icmp_loss, Some(1.0 / 49.0));
        assert_eq!(first.metrics[1].method, "TCP 443");
        assert_eq!(first.metrics[1].icmp_loss, None);
        let series = latency(&store, "n", "d", "icmp", None).unwrap();
        assert_eq!(series.len(), 48);
        assert!(series.iter().all(|point| point.latency_ms == 10.0));
        assert_eq!(
            latency(&store, "n", "d", "tcp", Some(443)).unwrap().len(),
            1
        );
        assert!(latency(&store, "other", "d", "icmp", None).is_err());
        assert!(latency(&store, "n", "d", "tcp", None).is_err());
        assert_eq!(first.history.len(), 50);
        assert!(first.has_more);
        let filtered = report(&store, "n", "d", "probes", 0, 2, 5).unwrap();
        assert_eq!(filtered.history.len(), 3);
        assert_eq!(filtered.metrics[0].responses, 48);
        assert!(report(&store, "n", "d", "probes", 0, 5, 5).is_err());
        assert!(report(&store, "n", "d", "probes", 0, -1, 5).is_err());
        let next = report(
            &store,
            "n",
            "d",
            "probes",
            first.history[49].id.parse().unwrap(),
            0,
            i64::MAX,
        )
        .unwrap();
        assert_eq!(next.history.len(), 2);
        assert!(!next.has_more);
        store.finish_run("r", "completed", 100).unwrap();
        store
            .record_state_change("n", "d", "no_response", 101)
            .unwrap();
        assert_eq!(store.unread_event_count("n").unwrap(), 1);
        assert_eq!(store.unread_event_count("other").unwrap(), 0);
        store.start_run("s", "n", "discovery", 102).unwrap();
        store
            .record_observation(
                "s",
                "d",
                &netscope_domain::Observation {
                    ip: [10, 0, 0, 2].into(),
                    mac: None,
                    hostname: None,
                    source: netscope_domain::ObservationSource::NeighborTable,
                    observed_at: UNIX_EPOCH + Duration::from_secs(1),
                },
            )
            .unwrap();
        assert_eq!(
            report(&store, "n", "d", "events", 0, 0, i64::MAX)
                .unwrap()
                .history[0]
                .description,
            "Sin respuesta"
        );
        assert_eq!(
            report(&store, "n", "d", "observations", 0, 0, i64::MAX)
                .unwrap()
                .history[0]
                .description,
            "10.0.0.2 · caché ARP"
        );
        assert_eq!(
            report(&store, "n", "d", "events", 0, 101, 102)
                .unwrap()
                .history
                .len(),
            1
        );
        assert!(report(&store, "n", "d", "events", 0, 102, 103)
            .unwrap()
            .history
            .is_empty());
        assert_eq!(
            report(&store, "n", "d", "observations", 0, 1000, 1001)
                .unwrap()
                .history
                .len(),
            1
        );
        assert!(report(&store, "n", "d", "observations", 0, 0, 1000)
            .unwrap()
            .history
            .is_empty());
        assert!(report(&store, "other", "d", "probes", 0, 0, i64::MAX).is_err());
        assert!(report(&store, "n", "d", "bad", 0, 0, i64::MAX).is_err());
        assert!(store.recent_latency("d", ProbeMethod::Icmp, 0).is_err());
    }
}
