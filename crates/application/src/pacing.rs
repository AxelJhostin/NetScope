//! Control de tasa compartido entre trabajos del mismo proceso.
use crate::service::Pacer;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::thread;
use std::time::{Duration, Instant};

/// Exclusión conservadora entre monitores que comparten una ruta de coordinación.
/// El archivo no debe eliminarse mientras haya procesos activos.
pub struct ProcessLease(std::fs::File);
impl ProcessLease {
    pub fn acquire(path: &std::path::Path) -> std::io::Result<Self> {
        let mut options = std::fs::OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options.open(path)?;
        file.try_lock().map_err(std::io::Error::from)?;
        Ok(Self(file))
    }
}
impl Drop for ProcessLease {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

#[derive(Clone, Default)]
pub struct SharedPacer {
    next: Arc<Mutex<Option<Instant>>>,
}
impl SharedPacer {
    /// Reserva un intervalo inicial, incluso después de cambiar de proceso.
    pub fn with_initial_delay(interval: Duration) -> Option<Self> {
        Some(Self {
            next: Arc::new(Mutex::new(Some(Instant::now().checked_add(interval)?))),
        })
    }
}
impl Pacer for SharedPacer {
    fn wait(&mut self, interval: Duration, cancelled: &AtomicBool) -> bool {
        let mut next = match self.next.lock() {
            Ok(next) => next,
            Err(_) => return false,
        };
        loop {
            if cancelled.load(Ordering::SeqCst) {
                return false;
            }
            let now = Instant::now();
            let remaining = next.map_or(Duration::ZERO, |deadline| {
                deadline.saturating_duration_since(now)
            });
            if remaining.is_zero() {
                *next = now.checked_add(interval);
                return next.is_some();
            }
            thread::sleep(remaining.min(Duration::from_millis(10)));
        }
    }
}
