//! Ejecutor cooperativo; los ciclos no se acumulan ni se solapan.
use crate::service::{
    BoundedProbe, InterfaceSource, Monitor, MonitoringStore, Notification, Pacer, RunStatus,
    ServiceError,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub trait NotificationSink {
    type Error;
    fn notify(&mut self, notification: &Notification) -> Result<(), Self::Error>;
}

/// Canal acotado para que una interfaz local consuma los eventos sin bloquear el monitor.
impl NotificationSink for std::sync::mpsc::SyncSender<Notification> {
    type Error = std::sync::mpsc::TrySendError<Notification>;

    fn notify(&mut self, notification: &Notification) -> Result<(), Self::Error> {
        self.try_send(notification.clone())
    }
}

/// La espera se revisa al menos cada 25 ms. Los fallos de notificación se reintentan;
/// los eventos también quedan disponibles en el historial persistido.
pub fn run<
    S: MonitoringStore,
    A: BoundedProbe,
    I: InterfaceSource,
    P: Pacer,
    N: NotificationSink,
>(
    monitor: &mut Monitor<'_, S>,
    adapter: &mut A,
    interfaces: &mut I,
    pacer: &mut P,
    cancelled: &AtomicBool,
    sink: &mut N,
) -> Result<(), ServiceError<S::Error>> {
    let now = || {
        let time = SystemTime::now();
        let millis = time
            .duration_since(UNIX_EPOCH)
            .ok()
            .and_then(|v| i64::try_from(v.as_millis()).ok())
            .unwrap_or(0);
        (time, millis)
    };
    loop {
        let cycle = monitor.cycle(adapter, interfaces, pacer, cancelled, now, Instant::now());
        for _ in 0..256 {
            match monitor.deliver_next(now().1, |notification| sink.notify(notification).is_ok())? {
                Some(true) => {}
                Some(false) | None => break,
            }
        }
        cycle?;
        if cancelled.load(Ordering::SeqCst) {
            if !monitor.is_finished() {
                monitor.finish(RunStatus::Cancelled, now().1)?;
            }
            return Ok(());
        }
        thread::sleep(Duration::from_millis(25));
    }
}

/// Ejecutor para consumidores locales que leen el buzón persistente por ID.
/// La transferencia al buzón es atómica y no invoca servicios externos.
pub fn run_durable<S: MonitoringStore, A: BoundedProbe, I: InterfaceSource, P: Pacer>(
    monitor: &mut Monitor<'_, S>,
    adapter: &mut A,
    interfaces: &mut I,
    pacer: &mut P,
    cancelled: &AtomicBool,
) -> Result<(), ServiceError<S::Error>> {
    let now = || {
        let time = SystemTime::now();
        let millis = time
            .duration_since(UNIX_EPOCH)
            .ok()
            .and_then(|v| i64::try_from(v.as_millis()).ok())
            .unwrap_or(0);
        (time, millis)
    };
    loop {
        let cycle = monitor.cycle(adapter, interfaces, pacer, cancelled, now, Instant::now());
        for _ in 0..256 {
            if monitor.stage_next_alert(now().1)?.is_none() {
                break;
            }
        }
        cycle?;
        if cancelled.load(Ordering::SeqCst) {
            if !monitor.is_finished() {
                monitor.finish(RunStatus::Cancelled, now().1)?;
            }
            return Ok(());
        }
        thread::sleep(Duration::from_millis(25));
    }
}

/// Variante con un número acotado de sondeos simultáneos.
pub fn run_durable_parallel<
    S: MonitoringStore,
    A: BoundedProbe + Clone + Send,
    I: InterfaceSource,
    P: Pacer,
>(
    monitor: &mut Monitor<'_, S>,
    adapter: &A,
    interfaces: &mut I,
    pacer: &mut P,
    cancelled: &AtomicBool,
    concurrency: usize,
) -> Result<(), ServiceError<S::Error>> {
    let now = || {
        let time = SystemTime::now();
        let ms = time
            .duration_since(UNIX_EPOCH)
            .ok()
            .and_then(|v| i64::try_from(v.as_millis()).ok())
            .unwrap_or(0);
        (time, ms)
    };
    loop {
        let cycle = monitor.cycle_parallel(
            adapter,
            interfaces,
            pacer,
            cancelled,
            now,
            Instant::now(),
            concurrency,
        );
        for _ in 0..256 {
            if monitor.stage_next_alert(now().1)?.is_none() {
                break;
            }
        }
        cycle?;
        if cancelled.load(Ordering::SeqCst) {
            if !monitor.is_finished() {
                monitor.finish(RunStatus::Cancelled, now().1)?;
            }
            return Ok(());
        }
        thread::sleep(Duration::from_millis(25));
    }
}
