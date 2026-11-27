#![forbid(unsafe_code)]

use std::path::Path;
use std::time::UNIX_EPOCH;

use netscope_domain::{ProbeMethod, ProbeOutcome, ProbeResult};
use rusqlite::{params, Connection, OptionalExtension};

pub struct SqliteStore {
    connection: Connection,
}

impl SqliteStore {
    pub fn open(path: impl AsRef<Path>) -> rusqlite::Result<Self> {
        Self::initialize(Connection::open(path)?)
    }

    pub fn in_memory() -> rusqlite::Result<Self> {
        Self::initialize(Connection::open_in_memory()?)
    }

    fn initialize(mut connection: Connection) -> rusqlite::Result<Self> {
        connection.execute_batch("PRAGMA foreign_keys = ON;")?;
        let transaction = connection.transaction()?;
        let version: u32 =
            transaction.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if version > 1 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        if version == 0 {
            transaction.execute_batch(include_str!("../migrations/0001_initial.sql"))?;
            transaction.pragma_update(None, "user_version", 1)?;
        }
        transaction.commit()?;
        Ok(Self { connection })
    }

    pub fn create_network(&self, id: &str, interface: &str, cidr: &str) -> rusqlite::Result<()> {
        self.connection.execute(
            "INSERT INTO networks (id, interface_id, cidr) VALUES (?1, ?2, ?3)",
            params![id, interface, cidr],
        )?;
        Ok(())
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
        self.connection.execute("INSERT INTO scan_runs (id, network_id, kind, status, started_at) VALUES (?1, ?2, ?3, 'running', ?4)", params![id, network_id, kind, now])?;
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
        self.connection.execute(
            "INSERT INTO probes (run_id, device_id, target_ip, method, port, outcome, elapsed_ns, measured_at) SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8 WHERE EXISTS (SELECT 1 FROM scan_runs r JOIN devices d ON d.network_id = r.network_id WHERE r.id = ?1 AND d.id = ?2 AND r.status = 'running')",
            params![run_id, device_id, probe.target.to_string(), method, port, outcome, elapsed, measured],
        ).and_then(|count| if count == 1 { Ok(()) } else { Err(rusqlite::Error::InvalidQuery) })
    }

    pub fn prune_probes(&self, before_ms: i64) -> rusqlite::Result<usize> {
        self.connection
            .execute("DELETE FROM probes WHERE measured_at < ?1", [before_ms])
    }

    pub fn probe_count(&self) -> rusqlite::Result<i64> {
        self.connection
            .query_row("SELECT count(*) FROM probes", [], |row| row.get(0))
    }
}
