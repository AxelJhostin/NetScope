#![forbid(unsafe_code)]

use std::num::NonZeroU16;
use std::path::Path;
use std::time::{Duration, UNIX_EPOCH};

use netscope_domain::{ProbeMethod, ProbeOutcome, ProbeResult};
use rusqlite::{params, Connection, OptionalExtension};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonitoringSettings {
    pub interval_secs: u32,
    pub timeout_ms: u32,
    pub rate_per_second: u32,
    pub threshold: u32,
    pub retention_days: u32,
    pub concurrency: u32,
}

impl MonitoringSettings {
    pub fn valid(self) -> bool {
        (30..=3600).contains(&self.interval_secs)
            && (250..=5000).contains(&self.timeout_ms)
            && (1..=10).contains(&self.rate_per_second)
            && (1..=10).contains(&self.threshold)
            && self.retention_days <= 3650
            && (1..=32).contains(&self.concurrency)
    }
}

pub struct SqliteStore {
    connection: Connection,
}

/// Un sondeo persistido; el identificador permite continuar la paginación.
#[derive(Debug, PartialEq, Eq)]
pub struct StoredProbe {
    pub id: i64,
    pub run_id: String,
    pub result: ProbeResult,
}

#[derive(Debug, PartialEq, Eq)]
pub struct HistoryEvent {
    pub id: i64,
    pub device_id: Option<String>,
    pub kind: String,
    pub occurred_at_ms: i64,
    pub acknowledged_at_ms: Option<i64>,
}
#[derive(Debug, PartialEq, Eq)]
pub struct InboxAlert {
    pub event_id: i64,
    pub device_id: Option<String>,
    pub kind: String,
    pub occurred_at_ms: i64,
    pub read_at_ms: Option<i64>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct StoredNetwork {
    pub id: String,
    pub interface_id: String,
    pub cidr: String,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ObservedDevice {
    pub id: String,
    pub ip: String,
    pub mac: Option<String>,
    pub last_seen_ms: i64,
    pub observed: bool,
    pub label: Option<String>,
    pub known: bool,
    pub hostname: Option<String>,
    pub last_event: Option<String>,
    pub last_event_ms: Option<i64>,
}
#[derive(Debug, PartialEq, Eq)]
pub struct StoredObservation {
    pub id: i64,
    pub run_id: String,
    pub ip: String,
    pub mac: Option<String>,
    pub hostname: Option<String>,
    pub source: String,
    pub observed_at_ms: i64,
}

fn csv_cell(value: &str) -> String {
    let dangerous = value
        .trim_start_matches(|c: char| c.is_whitespace() || c.is_control())
        .starts_with(['=', '+', '-', '@']);
    let value = if dangerous || value.starts_with(['\t', '\r', '\n']) {
        format!("'{value}")
    } else {
        value.to_owned()
    };
    format!("\"{}\"", value.replace('\"', "\"\""))
}

impl SqliteStore {
    pub fn open(path: impl AsRef<Path>) -> rusqlite::Result<Self> {
        Self::initialize(Connection::open(path)?)
    }

    /// Abre únicamente una base existente con la estructura mínima de NetScope.
    pub fn open_existing(path: impl AsRef<Path>) -> rusqlite::Result<Self> {
        let path = path.as_ref();
        Self::validate_existing(path)?;
        let connection =
            Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        Self::initialize(connection)
    }

    /// Comprueba la estructura sin migrar ni escribir en la base.
    pub fn validate_existing(path: impl AsRef<Path>) -> rusqlite::Result<()> {
        let path = path.as_ref();
        let check = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let version: u32 = check.pragma_query_value(None, "user_version", |row| row.get(0))?;
        let tables: u32 = check.query_row("SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name IN ('networks', 'devices', 'scan_runs', 'events')", [], |row| row.get(0))?;
        if !(1..=10).contains(&version) || tables != 4 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        Ok(())
    }

    pub fn in_memory() -> rusqlite::Result<Self> {
        Self::initialize(Connection::open_in_memory()?)
    }

    fn initialize(mut connection: Connection) -> rusqlite::Result<Self> {
        connection.busy_timeout(Duration::from_secs(5))?;
        connection.execute_batch("PRAGMA foreign_keys = ON;")?;
        let transaction = connection.transaction()?;
        let version: u32 =
            transaction.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if version > 10 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        if version == 0 {
            transaction.execute_batch(include_str!("../migrations/0001_initial.sql"))?;
            transaction.pragma_update(None, "user_version", 1)?;
        }
        if version < 2 {
            transaction.execute_batch(include_str!("../migrations/0002_active_interface.sql"))?;
            transaction.pragma_update(None, "user_version", 2)?;
        }
        if version < 3 {
            transaction.execute_batch(include_str!("../migrations/0003_observations.sql"))?;
            transaction.pragma_update(None, "user_version", 3)?;
        }
        if version < 4 {
            transaction
                .execute_batch(include_str!("../migrations/0004_notification_outbox.sql"))?;
            transaction.pragma_update(None, "user_version", 4)?;
        }
        if version < 5 {
            transaction.execute_batch(include_str!("../migrations/0005_notification_inbox.sql"))?;
            transaction.pragma_update(None, "user_version", 5)?;
        }
        if version < 6 {
            transaction.execute_batch(include_str!("../migrations/0006_manual_targets.sql"))?;
            transaction.pragma_update(None, "user_version", 6)?;
        }
        if version < 7 {
            transaction.execute_batch(include_str!("../migrations/0007_method_state.sql"))?;
            transaction.pragma_update(None, "user_version", 7)?;
        }
        if version < 8 {
            transaction
                .execute_batch(include_str!("../migrations/0008_monitoring_settings.sql"))?;
            transaction.pragma_update(None, "user_version", 8)?;
        }
        if version < 9 {
            transaction.execute_batch(include_str!("../migrations/0009_retention.sql"))?;
            transaction.pragma_update(None, "user_version", 9)?;
        }
        if version < 10 {
            transaction.execute_batch(include_str!("../migrations/0010_concurrency.sql"))?;
            transaction.pragma_update(None, "user_version", 10)?;
        }
        transaction.commit()?;
        Ok(Self { connection })
    }

    pub fn monitoring_settings(&self) -> rusqlite::Result<MonitoringSettings> {
        self.connection.query_row("SELECT interval_secs, timeout_ms, rate_per_second, threshold, retention_days, concurrency FROM monitoring_settings WHERE id = 1", [], |row| Ok(MonitoringSettings { interval_secs: row.get(0)?, timeout_ms: row.get(1)?, rate_per_second: row.get(2)?, threshold: row.get(3)?, retention_days: row.get(4)?, concurrency: row.get(5)? }))
    }

    pub fn set_monitoring_settings(&self, settings: MonitoringSettings) -> rusqlite::Result<()> {
        if !settings.valid() {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.connection.execute("UPDATE monitoring_settings SET interval_secs = ?1, timeout_ms = ?2, rate_per_second = ?3, threshold = ?4, retention_days = ?5, concurrency = ?6 WHERE id = 1", params![settings.interval_secs, settings.timeout_ms, settings.rate_per_second, settings.threshold, settings.retention_days, settings.concurrency])?;
        Ok(())
    }

    pub fn create_network(&self, id: &str, interface: &str, cidr: &str) -> rusqlite::Result<()> {
        self.connection.execute(
            "INSERT INTO networks (id, interface_id, cidr) VALUES (?1, ?2, ?3)",
            params![id, interface, cidr],
        )?;
        Ok(())
    }

    pub fn networks(&self, after_id: &str, limit: u16) -> rusqlite::Result<Vec<StoredNetwork>> {
        if after_id.len() > 256 || !(1..=100).contains(&limit) {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let mut stmt = self.connection.prepare(
            "SELECT id, interface_id, cidr FROM networks WHERE id > ?1 ORDER BY id LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![after_id, limit], |row| {
            Ok(StoredNetwork {
                id: row.get(0)?,
                interface_id: row.get(1)?,
                cidr: row.get(2)?,
            })
        })?;
        rows.collect()
    }

    pub fn network(&self, id: &str) -> rusqlite::Result<Option<StoredNetwork>> {
        self.connection
            .query_row(
                "SELECT id, interface_id, cidr FROM networks WHERE id = ?1",
                [id],
                |row| {
                    Ok(StoredNetwork {
                        id: row.get(0)?,
                        interface_id: row.get(1)?,
                        cidr: row.get(2)?,
                    })
                },
            )
            .optional()
    }

    /// Inventario basado en la observación más reciente; una IP puede ser ambigua.
    pub fn observed_devices(&self, network: &str) -> rusqlite::Result<Vec<ObservedDevice>> {
        let mut stmt = self.connection.prepare("SELECT d.id, COALESCE(o.ip,m.ip), o.mac, COALESCE(o.observed_at,m.created_at), o.id IS NOT NULL, d.label, o.hostname, e.kind, e.occurred_at, d.known FROM devices d LEFT JOIN observations o ON o.id = (SELECT id FROM observations WHERE device_id = d.id ORDER BY id DESC LIMIT 1) LEFT JOIN manual_targets m ON m.device_id = d.id LEFT JOIN events e ON e.id = (SELECT id FROM events WHERE device_id = d.id AND network_id = d.network_id AND kind IN ('reachable','no_response') ORDER BY id DESC LIMIT 1) WHERE d.network_id = ?1 AND (o.id IS NOT NULL OR m.device_id IS NOT NULL) ORDER BY 2,d.id LIMIT 1000")?;
        let rows = stmt.query_map([network], |r| {
            Ok(ObservedDevice {
                id: r.get(0)?,
                ip: r.get(1)?,
                mac: r.get(2)?,
                last_seen_ms: r.get(3)?,
                observed: r.get(4)?,
                label: r.get(5)?,
                hostname: r.get(6)?,
                last_event: r.get(7)?,
                last_event_ms: r.get(8)?,
                known: r.get(9)?,
            })
        })?;
        rows.collect()
    }

    /// Último resultado por dispositivo de un trabajo activo, solo si es reciente.
    pub fn recent_session_results(
        &self,
        network: &str,
        run: &str,
        from_ms: i64,
        until_ms: i64,
    ) -> rusqlite::Result<Vec<(String, String, String)>> {
        if network.is_empty() || run.is_empty() || from_ms < 0 || until_ms < from_ms {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let mut stmt = self.connection.prepare("SELECT p.device_id,p.target_ip,p.outcome FROM probes p JOIN scan_runs r ON r.id=p.run_id JOIN devices d ON d.id=p.device_id AND d.network_id=r.network_id WHERE r.id=?1 AND r.network_id=?2 AND r.kind='monitoring' AND r.status='running' AND p.measured_at>=?3 AND p.measured_at<=?4 AND p.id=(SELECT MAX(p2.id) FROM probes p2 WHERE p2.run_id=p.run_id AND p2.device_id=p.device_id)")?;
        let rows = stmt.query_map(params![run, network, from_ms, until_ms], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?;
        rows.collect()
    }

    /// Actualiza solo un dispositivo de la red seleccionada.
    pub fn update_device_metadata(
        &self,
        network: &str,
        device: &str,
        label: &str,
        known: bool,
    ) -> rusqlite::Result<bool> {
        let label = label.trim();
        if network.is_empty()
            || network.len() > 128
            || device.is_empty()
            || device.len() > 128
            || label.chars().count() > 128
            || label.chars().any(char::is_control)
        {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let label = (!label.is_empty()).then_some(label);
        Ok(self.connection.execute(
            "UPDATE devices SET label=?1, known=?2 WHERE id=?3 AND network_id=?4",
            params![label, known, device, network],
        )? == 1)
    }

    /// Los detalles siempre se consultan dentro de la red seleccionada.
    pub fn device_in_network(&self, network: &str, device: &str) -> rusqlite::Result<bool> {
        self.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM devices WHERE id=?1 AND network_id=?2)",
            params![device, network],
            |r| r.get(0),
        )
    }

    pub fn probe_methods(&self, device: &str) -> rusqlite::Result<Vec<ProbeMethod>> {
        let mut stmt = self.connection.prepare(
            "SELECT DISTINCT method,port FROM probes WHERE device_id=?1 ORDER BY method,port",
        )?;
        let rows = stmt.query_map([device], |row| {
            let method: String = row.get(0)?;
            let port: Option<u16> = row.get(1)?;
            match (method.as_str(), port) {
                ("icmp", None) => Ok(ProbeMethod::Icmp),
                ("tcp", Some(port)) => NonZeroU16::new(port)
                    .map(ProbeMethod::Tcp)
                    .ok_or(rusqlite::Error::InvalidQuery),
                _ => Err(rusqlite::Error::InvalidQuery),
            }
        })?;
        rows.collect()
    }

    /// Últimas respuestas conservadas para un solo método, en orden de registro.
    pub fn recent_latency(
        &self,
        device: &str,
        method: ProbeMethod,
        limit: u16,
    ) -> rusqlite::Result<Vec<(i64, f64)>> {
        if !(1..=200).contains(&limit) {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let (name, port) = match method {
            ProbeMethod::Icmp => ("icmp", None),
            ProbeMethod::Tcp(port) => ("tcp", Some(port.get())),
        };
        let mut stmt = self.connection.prepare("SELECT measured_at, elapsed_ns FROM probes WHERE device_id=?1 AND method=?2 AND port IS ?3 AND outcome='response' AND elapsed_ns IS NOT NULL ORDER BY id DESC LIMIT ?4")?;
        let rows = stmt.query_map(params![device, name, port, limit], |row| {
            let ms: i64 = row.get(0)?;
            let ns: i64 = row.get(1)?;
            if ms < 0 || ns < 0 {
                return Err(rusqlite::Error::InvalidQuery);
            }
            Ok((ms, ns as f64 / 1_000_000.0))
        })?;
        let mut points = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        points.reverse();
        Ok(points)
    }

    pub fn unread_event_count(&self, network: &str) -> rusqlite::Result<i64> {
        self.connection.query_row("SELECT COUNT(*) FROM events e JOIN notification_outbox o ON o.event_id=e.id WHERE e.network_id=?1 AND e.acknowledged_at IS NULL AND e.kind IN ('new_device','reachable','no_response')", [network], |row| row.get(0))
    }

    /// Registra un destino manual sin presentarlo como observado ni emitir tráfico.
    pub fn add_manual_target(
        &mut self,
        network: &str,
        device_id: &str,
        ip: std::net::Ipv4Addr,
        at_ms: i64,
    ) -> rusqlite::Result<()> {
        if network.is_empty() || device_id.is_empty() || at_ms < 0 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let tx = self
            .connection
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let duplicate: bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM devices d LEFT JOIN observations o ON o.id=(SELECT id FROM observations WHERE device_id=d.id ORDER BY id DESC LIMIT 1) LEFT JOIN manual_targets m ON m.device_id=d.id WHERE d.network_id=?1 AND COALESCE(o.ip,m.ip)=?2)", params![network,ip.to_string()], |r| r.get(0))?;
        if duplicate {
            return Err(rusqlite::Error::InvalidQuery);
        }
        tx.execute(
            "INSERT INTO devices(id,network_id,first_seen,last_seen) VALUES (?1,?2,?3,?3)",
            params![device_id, network, at_ms],
        )?;
        tx.execute(
            "INSERT INTO manual_targets(device_id,network_id,ip,created_at) VALUES (?1,?2,?3,?4)",
            params![device_id, network, ip.to_string(), at_ms],
        )?;
        tx.commit()
    }

    /// Conserva por separado observaciones de una IP con MAC distinta.
    pub fn record_discovery(
        &mut self,
        run: &str,
        network: &str,
        new_device_id: &str,
        observation: &netscope_domain::Observation,
    ) -> rusqlite::Result<String> {
        if new_device_id.is_empty()
            || observation.source != netscope_domain::ObservationSource::NeighborTable
        {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let at = observation
            .observed_at
            .duration_since(UNIX_EPOCH)
            .map_err(|_| rusqlite::Error::InvalidQuery)?
            .as_millis();
        let at = i64::try_from(at).map_err(|_| rusqlite::Error::InvalidQuery)?;
        let mac = observation.mac.map(|m| {
            m.iter()
                .map(|b| format!("{b:02x}"))
                .collect::<Vec<_>>()
                .join(":")
        });
        let tx = self
            .connection
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let valid: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM scan_runs WHERE id=?1 AND network_id=?2 AND kind='discovery' AND status='running')", params![run, network], |r| r.get(0))?;
        if !valid {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let ip = observation.ip.to_string();
        let id: Option<String> = tx.query_row("SELECT d.id FROM devices d JOIN observations o ON o.id=(SELECT id FROM observations WHERE device_id=d.id ORDER BY id DESC LIMIT 1) WHERE d.network_id=?1 AND o.ip=?2 AND o.mac IS ?3 ORDER BY d.id LIMIT 1", params![network, ip, mac], |r| r.get(0)).optional()?;
        let id = match id {
            Some(id) => {
                tx.execute(
                    "UPDATE devices SET last_seen = max(last_seen, ?1) WHERE id = ?2",
                    params![at, id],
                )?;
                id
            }
            None => {
                tx.execute(
                    "INSERT INTO devices(id,network_id,first_seen,last_seen) VALUES(?1,?2,?3,?3)",
                    params![new_device_id, network, at],
                )?;
                tx.execute(
                    "INSERT INTO events(network_id,device_id,kind,occurred_at) VALUES (?1,?2,'new_device',?3)",
                    params![network, new_device_id, at],
                )?;
                tx.execute(
                    "INSERT INTO notification_outbox(event_id) VALUES (?1)",
                    [tx.last_insert_rowid()],
                )?;
                new_device_id.to_string()
            }
        };
        tx.execute("INSERT INTO observations(run_id,device_id,ip,mac,hostname,source,observed_at) VALUES (?1,?2,?3,?4,?5,'neighbor',?6)", params![run,id,ip,mac,observation.hostname,at])?;
        tx.commit()?;
        Ok(id)
    }

    pub fn create_device(&self, id: &str, network_id: &str, seen: i64) -> rusqlite::Result<()> {
        self.connection.execute(
            "INSERT INTO devices (id, network_id, first_seen, last_seen) VALUES (?1, ?2, ?3, ?3)",
            params![id, network_id, seen],
        )?;
        Ok(())
    }

    pub fn start_run(
        &self,
        id: &str,
        network_id: &str,
        kind: &str,
        now: i64,
    ) -> rusqlite::Result<()> {
        let count = self.connection.execute("INSERT INTO scan_runs (id, network_id, kind, status, started_at, interface_id) SELECT ?1, ?2, ?3, 'running', ?4, interface_id FROM networks WHERE id = ?2", params![id, network_id, kind, now])?;
        if count != 1 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        Ok(())
    }

    pub fn recover_interrupted(&self, now: i64) -> rusqlite::Result<usize> {
        self.connection.execute(
            "UPDATE scan_runs SET status = 'interrupted', ended_at = ?1 WHERE status = 'running'",
            [now],
        )
    }

    pub fn run_status(&self, id: &str) -> rusqlite::Result<Option<String>> {
        self.connection
            .query_row("SELECT status FROM scan_runs WHERE id = ?1", [id], |row| {
                row.get(0)
            })
            .optional()
    }

    pub fn finish_run(&self, id: &str, status: &str, now: i64) -> rusqlite::Result<()> {
        if !matches!(status, "completed" | "cancelled" | "failed") {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let changed = self.connection.execute(
            "UPDATE scan_runs SET status = ?1, ended_at = ?2 WHERE id = ?3 AND status = 'running'",
            params![status, now, id],
        )?;
        if changed != 1 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        Ok(())
    }

    /// Inserta un cambio de estado si difiere del último evento del dispositivo.
    pub fn record_state_change(
        &mut self,
        network_id: &str,
        device_id: &str,
        state: &str,
        now: i64,
    ) -> rusqlite::Result<bool> {
        if !matches!(state, "reachable" | "no_response") {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let tx = self.connection.transaction()?;
        let belongs: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM devices WHERE id = ?1 AND network_id = ?2)",
            params![device_id, network_id],
            |row| row.get(0),
        )?;
        if !belongs {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let last: Option<String> = tx.query_row(
            "SELECT kind FROM events WHERE network_id = ?1 AND device_id = ?2 ORDER BY id DESC LIMIT 1",
            params![network_id, device_id],
            |row| row.get(0),
        ).optional()?;
        let changed = last.as_deref() != Some(state);
        if changed {
            tx.execute(
                "INSERT INTO events (network_id, device_id, kind, occurred_at) VALUES (?1, ?2, ?3, ?4)",
                params![network_id, device_id, state, now],
            )?;
            tx.execute(
                "INSERT INTO notification_outbox (event_id) VALUES (?1)",
                [tx.last_insert_rowid()],
            )?;
        }
        tx.commit()?;
        Ok(changed)
    }

    pub fn record_probe(
        &self,
        run_id: &str,
        device_id: &str,
        probe: &ProbeResult,
    ) -> rusqlite::Result<()> {
        Self::insert_probe(&self.connection, run_id, device_id, probe)
    }

    fn insert_probe(
        connection: &Connection,
        run_id: &str,
        device_id: &str,
        probe: &ProbeResult,
    ) -> rusqlite::Result<()> {
        let (method, port) = match probe.method {
            ProbeMethod::Icmp => ("icmp", None),
            ProbeMethod::Tcp(port) => ("tcp", Some(port.get())),
        };
        let (outcome, elapsed) = match probe.outcome {
            ProbeOutcome::Response { elapsed } => (
                "response",
                Some(i64::try_from(elapsed.as_nanos()).map_err(|_| rusqlite::Error::InvalidQuery)?),
            ),
            ProbeOutcome::NoResponse => ("no_response", None),
            ProbeOutcome::LocalError => ("local_error", None),
            ProbeOutcome::Cancelled => ("cancelled", None),
        };
        let measured = probe
            .measured_at
            .duration_since(UNIX_EPOCH)
            .map_err(|_| rusqlite::Error::InvalidQuery)?;
        let measured =
            i64::try_from(measured.as_millis()).map_err(|_| rusqlite::Error::InvalidQuery)?;
        connection.execute(
            "INSERT INTO probes (run_id, device_id, target_ip, method, port, outcome, elapsed_ns, measured_at) SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8 WHERE EXISTS (SELECT 1 FROM scan_runs r JOIN devices d ON d.network_id = r.network_id WHERE r.id = ?1 AND d.id = ?2 AND r.status = 'running')",
            params![run_id, device_id, probe.target.to_string(), method, port, outcome, elapsed, measured],
        ).and_then(|count| if count == 1 { Ok(()) } else { Err(rusqlite::Error::InvalidQuery) })
    }

    /// Exporta exclusivamente sondeos de la red y ventana elegidas, en orden de inserción.
    pub fn export_probes_csv(
        &self,
        network: &str,
        from_ms: i64,
        until_ms: i64,
        mut output: impl std::io::Write,
    ) -> std::io::Result<usize> {
        fn io(error: rusqlite::Error) -> std::io::Error {
            std::io::Error::other(error)
        }
        if network.is_empty() || network.len() > 128 || from_ms < 0 || until_ms <= from_ms {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "Rango o red inválidos",
            ));
        }
        if self.network(network).map_err(io)?.is_none() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "Red inexistente",
            ));
        }
        let mut statement = self.connection.prepare("SELECT p.measured_at,p.target_ip,COALESCE(d.label,''),p.method,COALESCE(CAST(p.port AS TEXT),''),p.outcome,COALESCE(CAST(p.elapsed_ns AS TEXT),'') FROM probes p JOIN devices d ON d.id=p.device_id JOIN scan_runs r ON r.id=p.run_id WHERE r.network_id=?1 AND d.network_id=?1 AND p.measured_at>=?2 AND p.measured_at<?3 ORDER BY p.id").map_err(io)?;
        let mut rows = statement
            .query(params![network, from_ms, until_ms])
            .map_err(io)?;
        writeln!(
            output,
            "fecha_unix_ms,ip,nombre,metodo,puerto,resultado,latencia_ns"
        )?;
        let mut count = 0;
        while let Some(row) = rows.next().map_err(io)? {
            let values = (0..7)
                .map(|i| {
                    row.get::<_, String>(i)
                        .or_else(|_| row.get::<_, i64>(i).map(|n| n.to_string()))
                })
                .collect::<rusqlite::Result<Vec<_>>>()
                .map_err(io)?;
            let line = values
                .iter()
                .map(|v| csv_cell(v))
                .collect::<Vec<_>>()
                .join(",");
            writeln!(output, "{line}")?;
            count += 1;
        }
        Ok(count)
    }

    pub fn prune_probes(&self, before_ms: i64) -> rusqlite::Result<usize> {
        self.connection
            .execute("DELETE FROM probes WHERE measured_at < ?1", [before_ms])
    }

    /// Borra solo sondeos de la red y ventana indicadas; conserva inventario,
    /// observaciones, eventos, buzón, configuración y rachas persistidas.
    pub fn delete_probe_history(
        &mut self,
        network: &str,
        from_ms: i64,
        until_ms: i64,
    ) -> rusqlite::Result<usize> {
        if network.is_empty() || network.len() > 128 || from_ms < 0 || until_ms <= from_ms {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let tx = self
            .connection
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let valid: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM networks WHERE id=?1) AND NOT EXISTS(SELECT 1 FROM scan_runs WHERE status='running')", [network], |row| row.get(0))?;
        if !valid {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let deleted = tx.execute("DELETE FROM probes WHERE measured_at >= ?2 AND measured_at < ?3 AND run_id IN (SELECT id FROM scan_runs WHERE network_id=?1)", params![network, from_ms, until_ms])?;
        tx.commit()?;
        Ok(deleted)
    }

    /// Eventos concluyentes, por orden de inserción, para un dispositivo.
    pub fn state_events(&self, device_id: &str) -> rusqlite::Result<Vec<String>> {
        let mut statement = self.connection.prepare("SELECT kind FROM events WHERE device_id = ?1 AND kind IN ('reachable', 'no_response') ORDER BY id")?;
        let rows = statement.query_map([device_id], |row| row.get(0))?;
        rows.collect()
    }

    /// Eventos por dispositivo y ventana [from_ms, until_ms), con cursor de inserción.
    pub fn event_history(
        &self,
        device_id: &str,
        from_ms: i64,
        until_ms: i64,
        after_id: i64,
        limit: u16,
    ) -> rusqlite::Result<Vec<HistoryEvent>> {
        validate_page(from_ms, until_ms, after_id, limit)?;
        let mut stmt = self.connection.prepare("SELECT id, device_id, kind, occurred_at, acknowledged_at FROM events WHERE device_id = ?1 AND occurred_at >= ?2 AND occurred_at < ?3 AND id > ?4 ORDER BY id LIMIT ?5")?;
        let rows = stmt.query_map(
            params![device_id, from_ms, until_ms, after_id, limit],
            |r| {
                Ok(HistoryEvent {
                    id: r.get(0)?,
                    device_id: r.get(1)?,
                    kind: r.get(2)?,
                    occurred_at_ms: r.get(3)?,
                    acknowledged_at_ms: r.get(4)?,
                })
            },
        )?;
        rows.collect()
    }

    pub fn acknowledge_event(&self, event_id: i64, at_ms: i64) -> rusqlite::Result<bool> {
        if event_id <= 0 || at_ms < 0 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        Ok(self.connection.execute(
            "UPDATE events SET acknowledged_at = ?1 WHERE id = ?2 AND acknowledged_at IS NULL",
            params![at_ms, event_id],
        )? == 1)
    }

    /// Inserta una observación solo para un trabajo activo y un dispositivo de la misma red.
    pub fn record_observation(
        &self,
        run: &str,
        device: &str,
        observation: &netscope_domain::Observation,
    ) -> rusqlite::Result<()> {
        use netscope_domain::ObservationSource;
        let source = match observation.source {
            ObservationSource::NeighborTable => "neighbor",
            _ => return Err(rusqlite::Error::InvalidQuery),
        };
        let at = observation
            .observed_at
            .duration_since(UNIX_EPOCH)
            .map_err(|_| rusqlite::Error::InvalidQuery)?;
        let at = i64::try_from(at.as_millis()).map_err(|_| rusqlite::Error::InvalidQuery)?;
        let mac = observation.mac.map(|m| {
            m.iter()
                .map(|b| format!("{b:02x}"))
                .collect::<Vec<_>>()
                .join(":")
        });
        let count = self.connection.execute("INSERT INTO observations (run_id, device_id, ip, mac, hostname, source, observed_at) SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7 WHERE EXISTS (SELECT 1 FROM scan_runs r JOIN devices d ON d.network_id = r.network_id WHERE r.id = ?1 AND d.id = ?2 AND r.kind = 'discovery' AND r.status = 'running')", params![run, device, observation.ip.to_string(), mac, observation.hostname, source, at])?;
        if count != 1 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        Ok(())
    }

    pub fn observation_history(
        &self,
        device: &str,
        from_ms: i64,
        until_ms: i64,
        after_id: i64,
        limit: u16,
    ) -> rusqlite::Result<Vec<StoredObservation>> {
        validate_page(from_ms, until_ms, after_id, limit)?;
        let mut stmt = self.connection.prepare("SELECT id, run_id, ip, mac, hostname, source, observed_at FROM observations WHERE device_id = ?1 AND observed_at >= ?2 AND observed_at < ?3 AND id > ?4 ORDER BY id LIMIT ?5")?;
        let rows = stmt.query_map(params![device, from_ms, until_ms, after_id, limit], |r| {
            Ok(StoredObservation {
                id: r.get(0)?,
                run_id: r.get(1)?,
                ip: r.get(2)?,
                mac: r.get(3)?,
                hostname: r.get(4)?,
                source: r.get(5)?,
                observed_at_ms: r.get(6)?,
            })
        })?;
        rows.collect()
    }

    /// Métricas de una ventana completa, separadas por método y puerto.
    pub fn metrics(
        &self,
        device: &str,
        from_ms: i64,
        until_ms: i64,
        method: ProbeMethod,
    ) -> rusqlite::Result<netscope_domain::metrics::Metrics> {
        validate_page(from_ms, until_ms, 0, 1)?;
        let (method_name, port) = match method {
            ProbeMethod::Icmp => ("icmp", None),
            ProbeMethod::Tcp(port) => ("tcp", Some(port.get())),
        };
        let mut stmt = self.connection.prepare("SELECT outcome, elapsed_ns FROM probes WHERE device_id = ?1 AND measured_at >= ?2 AND measured_at < ?3 AND method = ?4 AND port IS ?5")?;
        let mut rows = stmt.query(params![device, from_ms, until_ms, method_name, port])?;
        let (mut responses, mut missed, mut elapsed) = (0usize, 0usize, 0u128);
        while let Some(row) = rows.next()? {
            let outcome: String = row.get(0)?;
            let ns: Option<i64> = row.get(1)?;
            match (outcome.as_str(), ns) {
                ("response", Some(n)) if n >= 0 => {
                    responses = responses
                        .checked_add(1)
                        .ok_or(rusqlite::Error::InvalidQuery)?;
                    elapsed = elapsed
                        .checked_add(n as u128)
                        .ok_or(rusqlite::Error::InvalidQuery)?;
                }
                ("no_response", None) => {
                    missed = missed.checked_add(1).ok_or(rusqlite::Error::InvalidQuery)?
                }
                ("local_error" | "cancelled", None) => {}
                _ => return Err(rusqlite::Error::InvalidQuery),
            }
        }
        let average_latency = if responses == 0 {
            None
        } else {
            Some(Duration::from_nanos(
                u64::try_from(elapsed / responses as u128)
                    .map_err(|_| rusqlite::Error::InvalidQuery)?,
            ))
        };
        let valid = responses
            .checked_add(missed)
            .ok_or(rusqlite::Error::InvalidQuery)?;
        let icmp_loss = if method == ProbeMethod::Icmp && valid > 0 {
            Some(missed as f64 / valid as f64)
        } else {
            None
        };
        Ok(netscope_domain::metrics::Metrics {
            responses,
            average_latency,
            icmp_loss,
        })
    }

    /// Alertas no entregadas, disponibles también antes de iniciar un monitor.
    pub fn pending_alerts(
        &self,
        network: &str,
        limit: u16,
    ) -> rusqlite::Result<Vec<netscope_application::service::Notification>> {
        if !(1..=1000).contains(&limit) {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let mut statement = self.connection.prepare("SELECT e.id, e.network_id, e.device_id, e.kind, e.occurred_at FROM notification_outbox o JOIN events e ON e.id = o.event_id WHERE e.network_id = ?1 AND o.delivered_at IS NULL ORDER BY e.id LIMIT ?2")?;
        let mut rows = statement.query(params![network, limit])?;
        let mut alerts = Vec::new();
        while let Some(row) = rows.next()? {
            let kind: String = row.get(3)?;
            let kind = notification_kind(&kind)?;
            alerts.push(netscope_application::service::Notification {
                event_id: row.get(0)?,
                network_id: row.get(1)?,
                device_id: row.get(2)?,
                kind,
                occurred_at_ms: row.get(4)?,
            });
        }
        Ok(alerts)
    }
    /// Serializa la entrega entre conexiones a la misma base. El callback debe ser breve.
    /// Un cierre tras el callback y antes del commit puede producir un reintento.
    pub fn deliver_alert<F: FnOnce(&netscope_application::service::Notification) -> bool>(
        &mut self,
        network: &str,
        at_ms: i64,
        send: F,
    ) -> rusqlite::Result<Option<bool>> {
        if at_ms < 0 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let tx = self
            .connection
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let item: Option<(i64, String, String, String, i64)> = tx.query_row("SELECT e.id, e.network_id, e.device_id, e.kind, e.occurred_at FROM notification_outbox o JOIN events e ON e.id = o.event_id WHERE e.network_id = ?1 AND o.delivered_at IS NULL ORDER BY e.id LIMIT 1", [network], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))).optional()?;
        let Some((event_id, network_id, device_id, kind, occurred_at_ms)) = item else {
            tx.commit()?;
            return Ok(None);
        };
        let kind = notification_kind(&kind)?;
        let notification = netscope_application::service::Notification {
            event_id,
            network_id,
            device_id,
            kind,
            occurred_at_ms,
        };
        if !send(&notification) {
            return Ok(Some(false));
        }
        let changed = tx.execute("UPDATE notification_outbox SET delivered_at = ?1 WHERE event_id = ?2 AND delivered_at IS NULL", params![at_ms, event_id])?;
        if changed != 1 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        tx.commit()?;
        Ok(Some(true))
    }

    /// Mueve la alerta más antigua al buzón local dentro de una transacción.
    /// `event_id` es único: reintentar después de una caída no crea otra entrada.
    pub fn transfer_alert_to_inbox(
        &mut self,
        network: &str,
        at_ms: i64,
    ) -> rusqlite::Result<Option<i64>> {
        if at_ms < 0 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let tx = self
            .connection
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let id: Option<i64> = tx.query_row("SELECT o.event_id FROM notification_outbox o JOIN events e ON e.id = o.event_id WHERE e.network_id = ?1 AND o.delivered_at IS NULL ORDER BY o.event_id LIMIT 1", [network], |row| row.get(0)).optional()?;
        let Some(id) = id else {
            tx.commit()?;
            return Ok(None);
        };
        tx.execute(
            "INSERT OR IGNORE INTO notification_inbox (event_id, inserted_at) VALUES (?1, ?2)",
            params![id, at_ms],
        )?;
        let changed = tx.execute("UPDATE notification_outbox SET delivered_at = ?1 WHERE event_id = ?2 AND delivered_at IS NULL", params![at_ms, id])?;
        if changed != 1 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        tx.commit()?;
        Ok(Some(id))
    }

    /// Consulta el buzón persistente, ordenado por ID, con paginación acotada.
    pub fn inbox_alerts(
        &self,
        network: &str,
        after_id: i64,
        limit: u16,
    ) -> rusqlite::Result<Vec<InboxAlert>> {
        if after_id < 0 || !(1..=1000).contains(&limit) {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let mut stmt = self.connection.prepare("SELECT e.id, e.device_id, e.kind, e.occurred_at, i.read_at FROM notification_inbox i JOIN events e ON e.id = i.event_id WHERE e.network_id = ?1 AND e.id > ?2 ORDER BY e.id LIMIT ?3")?;
        let rows = stmt.query_map(params![network, after_id, limit], |r| {
            Ok(InboxAlert {
                event_id: r.get(0)?,
                device_id: r.get(1)?,
                kind: r.get(2)?,
                occurred_at_ms: r.get(3)?,
                read_at_ms: r.get(4)?,
            })
        })?;
        rows.collect()
    }
    pub fn mark_inbox_read(&self, event_id: i64, at_ms: i64) -> rusqlite::Result<bool> {
        if event_id <= 0 || at_ms < 0 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        Ok(self.connection.execute(
            "UPDATE notification_inbox SET read_at = ?1 WHERE event_id = ?2 AND read_at IS NULL",
            params![at_ms, event_id],
        )? == 1)
    }

    /// Recupera un lote acotado de alertas pendientes al abrir la interfaz.
    pub fn sync_inbox(&mut self, network: &str, at_ms: i64, limit: u16) -> rusqlite::Result<usize> {
        if network.trim().is_empty() || at_ms < 0 || !(1..=1000).contains(&limit) {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let tx = self
            .connection
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM networks WHERE id = ?1)",
            [network],
            |row| row.get(0),
        )?;
        if !exists {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let ids = {
            let mut stmt = tx.prepare("SELECT o.event_id FROM notification_outbox o JOIN events e ON e.id = o.event_id WHERE e.network_id = ?1 AND o.delivered_at IS NULL ORDER BY o.event_id LIMIT ?2")?;
            let rows = stmt.query_map(params![network, limit], |row| row.get::<_, i64>(0))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        for id in &ids {
            tx.execute(
                "INSERT OR IGNORE INTO notification_inbox (event_id, inserted_at) VALUES (?1, ?2)",
                params![id, at_ms],
            )?;
            tx.execute("UPDATE notification_outbox SET delivered_at = ?1 WHERE event_id = ?2 AND delivered_at IS NULL", params![at_ms, id])?;
        }
        tx.commit()?;
        Ok(ids.len())
    }

    /// Reconoce una alerta de la red elegida; repetir la acción conserva la fecha original.
    pub fn acknowledge_inbox_alert(
        &mut self,
        network: &str,
        event_id: i64,
        at_ms: i64,
    ) -> rusqlite::Result<bool> {
        if network.trim().is_empty() || event_id <= 0 || at_ms < 0 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let tx = self
            .connection
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let exists: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM notification_inbox i JOIN events e ON e.id = i.event_id WHERE i.event_id = ?1 AND e.network_id = ?2)", params![event_id, network], |row| row.get(0))?;
        if !exists {
            return Ok(false);
        }
        tx.execute(
            "UPDATE notification_inbox SET read_at = COALESCE(read_at, ?1) WHERE event_id = ?2",
            params![at_ms, event_id],
        )?;
        tx.execute("UPDATE events SET acknowledged_at = COALESCE(acknowledged_at, ?1) WHERE id = ?2 AND network_id = ?3", params![at_ms, event_id, network])?;
        tx.commit()?;
        Ok(true)
    }

    pub fn probe_count(&self) -> rusqlite::Result<i64> {
        self.connection
            .query_row("SELECT count(*) FROM probes", [], |row| row.get(0))
    }

    /// Consulta una ventana [desde, hasta) en milisegundos UTC, por orden de inserción.
    /// `after_id` es el último ID recibido y el límite está acotado a 1..=1000.
    pub fn probe_history(
        &self,
        device_id: &str,
        from_ms: i64,
        until_ms: i64,
        after_id: i64,
        limit: u16,
    ) -> rusqlite::Result<Vec<StoredProbe>> {
        if from_ms < 0 || until_ms <= from_ms || after_id < 0 || !(1..=1000).contains(&limit) {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let mut statement = self.connection.prepare(
            "SELECT id, run_id, target_ip, method, port, outcome, elapsed_ns, measured_at FROM probes WHERE device_id = ?1 AND measured_at >= ?2 AND measured_at < ?3 AND id > ?4 ORDER BY id LIMIT ?5",
        )?;
        let mut rows = statement.query(params![device_id, from_ms, until_ms, after_id, limit])?;
        let mut results = Vec::new();
        while let Some(row) = rows.next()? {
            let target: String = row.get(2)?;
            let method: String = row.get(3)?;
            let port: Option<u16> = row.get(4)?;
            let outcome: String = row.get(5)?;
            let elapsed: Option<i64> = row.get(6)?;
            let measured: i64 = row.get(7)?;
            let method = match (method.as_str(), port) {
                ("icmp", None) => ProbeMethod::Icmp,
                ("tcp", Some(port)) => {
                    ProbeMethod::Tcp(NonZeroU16::new(port).ok_or(rusqlite::Error::InvalidQuery)?)
                }
                _ => return Err(rusqlite::Error::InvalidQuery),
            };
            let outcome = match (outcome.as_str(), elapsed) {
                ("response", Some(ns)) if ns >= 0 => ProbeOutcome::Response {
                    elapsed: Duration::from_nanos(ns as u64),
                },
                ("no_response", None) => ProbeOutcome::NoResponse,
                ("local_error", None) => ProbeOutcome::LocalError,
                ("cancelled", None) => ProbeOutcome::Cancelled,
                _ => return Err(rusqlite::Error::InvalidQuery),
            };
            let measured = u64::try_from(measured).map_err(|_| rusqlite::Error::InvalidQuery)?;
            results.push(StoredProbe {
                id: row.get(0)?,
                run_id: row.get(1)?,
                result: ProbeResult {
                    target: target.parse().map_err(|_| rusqlite::Error::InvalidQuery)?,
                    method,
                    outcome,
                    measured_at: UNIX_EPOCH
                        .checked_add(Duration::from_millis(measured))
                        .ok_or(rusqlite::Error::InvalidQuery)?,
                },
            });
        }
        Ok(results)
    }
}

impl netscope_application::service::MonitoringStore for SqliteStore {
    type Error = rusqlite::Error;

    fn prune_before(&mut self, before_ms: i64) -> rusqlite::Result<usize> {
        self.prune_probes(before_ms)
    }

    fn method_state(
        &mut self,
        device: &str,
        address: std::net::Ipv4Addr,
        method: ProbeMethod,
    ) -> rusqlite::Result<netscope_domain::availability::MethodState> {
        let (name, port) = match method {
            ProbeMethod::Icmp => ("icmp", None),
            ProbeMethod::Tcp(port) => ("tcp", Some(port.get())),
        };
        let state: Option<(u32, Option<i64>, bool)> = self.connection.query_row(
            "SELECT failures,last_response,local_error FROM method_state WHERE device_id=?1 AND target_ip=?2 AND method=?3 AND port=?4",
            params![device, address.to_string(), name, port.unwrap_or(0)],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        ).optional()?;
        let Some((failures, last_response, local_error)) = state else {
            return Ok(Default::default());
        };
        let last_response = last_response
            .map(|ms| {
                let ms = u64::try_from(ms).map_err(|_| rusqlite::Error::InvalidQuery)?;
                UNIX_EPOCH
                    .checked_add(Duration::from_millis(ms))
                    .ok_or(rusqlite::Error::InvalidQuery)
            })
            .transpose()?;
        Ok(netscope_domain::availability::MethodState {
            failures,
            last_response,
            local_error,
        })
    }

    fn start(
        &mut self,
        run: &str,
        network: &str,
        scope: &netscope_domain::NetworkScope,
        targets: &[netscope_application::service::Target],
        at_ms: i64,
    ) -> rusqlite::Result<()> {
        let tx = self
            .connection
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let cidr = format!("{}/{}", scope.network(), scope.prefix());
        let matches: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM networks WHERE id = ?1 AND interface_id = ?2 AND cidr = ?3)", params![network, scope.interface().id, cidr], |r| r.get(0))?;
        if !matches {
            return Err(rusqlite::Error::InvalidQuery);
        }
        for target in targets {
            let belongs: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM devices WHERE id = ?1 AND network_id = ?2)",
                params![target.device_id, network],
                |r| r.get(0),
            )?;
            if !belongs {
                return Err(rusqlite::Error::InvalidQuery);
            }
        }
        tx.execute("INSERT INTO scan_runs (id, network_id, kind, status, started_at, interface_id) VALUES (?1, ?2, 'monitoring', 'running', ?3, ?4)", params![run, network, at_ms, scope.interface().id])?;
        tx.commit()
    }

    fn record(
        &mut self,
        run: &str,
        network: &str,
        device: &str,
        result: &ProbeResult,
        state: Option<netscope_domain::availability::Availability>,
        at_ms: i64,
    ) -> rusqlite::Result<Option<i64>> {
        use netscope_domain::availability::Availability;
        let tx = self
            .connection
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let matches: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM scan_runs r JOIN devices d ON d.network_id = r.network_id WHERE r.id = ?1 AND r.network_id = ?2 AND d.id = ?3 AND r.kind = 'monitoring' AND r.status = 'running')", params![run, network, device], |r| r.get(0))?;
        if !matches {
            return Err(rusqlite::Error::InvalidQuery);
        }
        Self::insert_probe(&tx, run, device, result)?;
        let kind = match state {
            Some(Availability::Reachable) => Some("reachable"),
            Some(Availability::NoResponse) => Some("no_response"),
            None => None,
            _ => return Err(rusqlite::Error::InvalidQuery),
        };
        let mut changed = None;
        if let Some(kind) = kind {
            let previous: Option<String> = tx.query_row("SELECT kind FROM events WHERE network_id = ?1 AND device_id = ?2 AND kind IN ('reachable', 'no_response') ORDER BY id DESC LIMIT 1", params![network, device], |r| r.get(0)).optional()?;
            if previous.as_deref() != Some(kind) {
                tx.execute("INSERT INTO events (network_id, device_id, kind, occurred_at) VALUES (?1, ?2, ?3, ?4)", params![network, device, kind, at_ms])?;
                let id = tx.last_insert_rowid();
                tx.execute(
                    "INSERT INTO notification_outbox (event_id) VALUES (?1)",
                    [id],
                )?;
                changed = Some(id);
            }
        }
        tx.commit()?;
        Ok(changed)
    }

    fn deliver_next<F: FnOnce(&netscope_application::service::Notification) -> bool>(
        &mut self,
        network: &str,
        at_ms: i64,
        send: F,
    ) -> rusqlite::Result<Option<bool>> {
        self.deliver_alert(network, at_ms, send)
    }

    fn stage_next(&mut self, network: &str, at_ms: i64) -> rusqlite::Result<Option<i64>> {
        self.transfer_alert_to_inbox(network, at_ms)
    }

    fn finish(
        &mut self,
        run: &str,
        status: netscope_application::service::RunStatus,
        at_ms: i64,
    ) -> rusqlite::Result<()> {
        use netscope_application::service::RunStatus;
        self.finish_run(
            run,
            match status {
                RunStatus::Completed => "completed",
                RunStatus::Cancelled => "cancelled",
                RunStatus::Failed => "failed",
            },
            at_ms,
        )
    }
}

fn validate_page(from_ms: i64, until_ms: i64, after_id: i64, limit: u16) -> rusqlite::Result<()> {
    if from_ms < 0 || until_ms <= from_ms || after_id < 0 || !(1..=1000).contains(&limit) {
        return Err(rusqlite::Error::InvalidQuery);
    }
    Ok(())
}

fn notification_kind(
    kind: &str,
) -> rusqlite::Result<netscope_application::service::NotificationKind> {
    use netscope_application::service::NotificationKind;
    match kind {
        "new_device" => Ok(NotificationKind::NewDevice),
        "reachable" => Ok(NotificationKind::Reachable),
        "no_response" => Ok(NotificationKind::NoResponse),
        _ => Err(rusqlite::Error::InvalidQuery),
    }
}

impl netscope_application::alerts::AlertRepository for SqliteStore {
    type Error = rusqlite::Error;
    fn synchronize(&mut self, network: &str, at_ms: i64, limit: u16) -> rusqlite::Result<usize> {
        self.sync_inbox(network, at_ms, limit)
    }
    fn list(
        &self,
        network: &str,
        after_id: i64,
        limit: u16,
    ) -> rusqlite::Result<Vec<netscope_application::alerts::Alert>> {
        Ok(self
            .inbox_alerts(network, after_id, limit)?
            .into_iter()
            .map(|item| netscope_application::alerts::Alert {
                id: item.event_id,
                device_id: item.device_id,
                kind: item.kind,
                occurred_at_ms: item.occurred_at_ms,
                read_at_ms: item.read_at_ms,
            })
            .collect())
    }
    fn acknowledge(&mut self, network: &str, id: i64, at_ms: i64) -> rusqlite::Result<bool> {
        self.acknowledge_inbox_alert(network, id, at_ms)
    }
}

#[cfg(test)]
mod csv_tests {
    #[test]
    fn dangerous_cells_are_quoted_and_neutralized() {
        assert_eq!(super::csv_cell("  =SUM(1,2)"), "\"'  =SUM(1,2)\"");
        assert_eq!(super::csv_cell("\tcmd"), "\"'\tcmd\"");
        assert_eq!(super::csv_cell("A\"B"), "\"A\"\"B\"");
    }
}
