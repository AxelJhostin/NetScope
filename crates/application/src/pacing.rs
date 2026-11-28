//! Control de tasa compartido entre trabajos del mismo proceso.
use crate::service::Pacer;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Clone, Default)]
pub struct SharedPacer {
    next: Arc<Mutex<Option<Instant>>>,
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
