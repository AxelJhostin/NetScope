//! Exclusión entre instancias de NetScope que abren la misma ruta canónica.
use std::{
    fs::{File, OpenOptions},
    path::{Path, PathBuf},
};

pub struct DatabaseLease {
    _file: File,
    pub path: PathBuf,
}
impl DatabaseLease {
    pub fn acquire(path: &Path) -> Result<Self, String> {
        let path = path
            .canonicalize()
            .map_err(|_| "No se puede resolver la ruta de la base.")?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if std::fs::metadata(&path)
                .map_err(|_| "No se puede consultar la base.")?
                .nlink()
                != 1
            {
                return Err("La base tiene enlaces físicos; usa una copia con una sola ruta para evitar conflictos.".into());
            }
        }
        #[cfg(windows)]
        {
            let db_file = File::open(&path).map_err(|_| "No se puede consultar la base.")?;
            if netscope_windows_bridge::link_count(&db_file)
                .map_err(|_| "No se puede verificar la identidad de la base.")?
                != 1
            {
                return Err("La base tiene enlaces físicos; usa una copia con una sola ruta para evitar conflictos.".into());
            }
        }
        let name = path.file_name().ok_or("Ruta de base inválida.")?;
        let mut lock_name = name.to_os_string();
        lock_name.push(".netscope.lock");
        let lock_path = path.with_file_name(lock_name);
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options
            .open(lock_path)
            .map_err(|_| "No se pudo abrir el bloqueo de la base.")?;
        file.try_lock()
            .map_err(|_| "Esta base ya está abierta en otra instancia de NetScope.".to_owned())?;
        Ok(Self { _file: file, path })
    }
}

/// La recuperación ocurre solo después de adquirir el bloqueo exclusivo.
pub fn open_and_recover(
    path: &Path,
    at_ms: i64,
) -> Result<(DatabaseLease, netscope_storage::SqliteStore, usize), String> {
    netscope_storage::SqliteStore::validate_existing(path)
        .map_err(|_| "No se pudo abrir la base de NetScope.".to_owned())?;
    let lease = DatabaseLease::acquire(path)?;
    let store = netscope_storage::SqliteStore::open_existing(&lease.path)
        .map_err(|_| "No se pudo abrir la base de NetScope.".to_owned())?;
    let count = store
        .recover_interrupted(at_ms)
        .map_err(|_| "No se pudieron recuperar los trabajos interrumpidos.".to_owned())?;
    Ok((lease, store, count))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_one_instance_can_hold_a_database_and_lock_releases() {
        let path = std::env::temp_dir().join(format!("netscope-lease-{}", uuid::Uuid::new_v4()));
        std::fs::write(&path, b"test").unwrap();
        let first = DatabaseLease::acquire(&path).unwrap();
        assert!(DatabaseLease::acquire(&path).is_err());
        drop(first);
        assert!(DatabaseLease::acquire(&path).is_ok());
        let mut name = path.file_name().unwrap().to_os_string();
        name.push(".netscope.lock");
        std::fs::remove_file(path.with_file_name(name)).unwrap();
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn recovery_never_interrupts_an_owner_and_preserves_partial_results() {
        use netscope_domain::{ProbeMethod, ProbeOutcome, ProbeResult};
        use std::time::{Duration, UNIX_EPOCH};
        let path =
            std::env::temp_dir().join(format!("netscope-recovery-{}.sqlite", uuid::Uuid::new_v4()));
        {
            let store = netscope_storage::SqliteStore::open(&path).unwrap();
            store.create_network("n", "fixture", "10.0.0.0/24").unwrap();
            store.create_device("d", "n", 0).unwrap();
            store.start_run("r", "n", "monitoring", 0).unwrap();
            let probe = ProbeResult {
                target: [10, 0, 0, 2].into(),
                method: ProbeMethod::Icmp,
                outcome: ProbeOutcome::NoResponse,
                measured_at: UNIX_EPOCH + Duration::from_secs(1),
            };
            store.record_probe("r", "d", &probe).unwrap();
        }
        let lease = DatabaseLease::acquire(&path).unwrap();
        assert!(open_and_recover(&path, 2000).is_err());
        assert_eq!(
            netscope_storage::SqliteStore::open_existing(&path)
                .unwrap()
                .run_status("r")
                .unwrap()
                .as_deref(),
            Some("running")
        );
        drop(lease);
        let (lease, store, count) = open_and_recover(&path, 3000).unwrap();
        assert_eq!(count, 1);
        assert_eq!(
            store.run_status("r").unwrap().as_deref(),
            Some("interrupted")
        );
        assert_eq!(store.probe_count().unwrap(), 1);
        assert_eq!(store.recover_interrupted(4000).unwrap(), 0);
        drop(store);
        drop(lease);
        let mut name = path.file_name().unwrap().to_os_string();
        name.push(".netscope.lock");
        std::fs::remove_file(path.with_file_name(name)).unwrap();
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn child_process_holds_lease() {
        let Ok(path) = std::env::var("NETSCOPE_TEST_LEASE_PATH") else {
            return;
        };
        let ready = std::env::var("NETSCOPE_TEST_LEASE_READY").unwrap();
        let _lease = DatabaseLease::acquire(Path::new(&path)).unwrap();
        std::fs::write(ready, b"ready").unwrap();
        loop {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }

    #[test]
    fn process_crash_releases_lock_before_recovery() {
        use std::time::{Duration, Instant};
        struct ChildGuard(std::process::Child);
        impl Drop for ChildGuard {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        let path =
            std::env::temp_dir().join(format!("netscope-process-{}.sqlite", uuid::Uuid::new_v4()));
        let ready = path.with_extension("ready");
        {
            let store = netscope_storage::SqliteStore::open(&path).unwrap();
            store.create_network("n", "fixture", "10.0.0.0/24").unwrap();
            store.start_run("r", "n", "monitoring", 0).unwrap();
        }
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "lease::tests::child_process_holds_lease",
                "--nocapture",
            ])
            .env("NETSCOPE_TEST_LEASE_PATH", &path)
            .env("NETSCOPE_TEST_LEASE_READY", &ready)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let mut child = ChildGuard(child);
        let deadline = Instant::now() + Duration::from_secs(5);
        while !ready.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(ready.exists(), "el proceso no adquirió el bloqueo");
        assert!(open_and_recover(&path, 1000).is_err());
        child.0.kill().unwrap();
        child.0.wait().unwrap();
        let (lease, store, count) = open_and_recover(&path, 2000).unwrap();
        assert_eq!(count, 1);
        assert_eq!(
            store.run_status("r").unwrap().as_deref(),
            Some("interrupted")
        );
        drop(store);
        drop(lease);
        drop(child);
        let mut name = path.file_name().unwrap().to_os_string();
        name.push(".netscope.lock");
        std::fs::remove_file(path.with_file_name(name)).unwrap();
        std::fs::remove_file(path).unwrap();
        std::fs::remove_file(ready).unwrap();
    }
}
