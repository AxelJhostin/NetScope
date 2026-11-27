use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

use netscope_domain::{NetworkScope, ProbeMethod, ProbeResult};

/// El scheduler omite ticks mientras un ciclo sigue activo.
pub struct Schedule {
    interval: Duration,
    next: Instant,
    running: bool,
}

impl Schedule {
    pub fn new(interval: Duration, start: Instant) -> Option<Self> {
        (interval >= Duration::from_secs(30)).then_some(Self {
            interval,
            next: start,
            running: false,
        })
    }

    pub fn begin(&mut self, now: Instant) -> bool {
        if self.running || now < self.next {
            return false;
        }
        let Some(next) = now.checked_add(self.interval) else {
            return false;
        };
        self.running = true;
        self.next = next;
        true
    }

    pub fn finish(&mut self, now: Instant) {
        self.running = false;
        if self.next <= now {
            self.next = now.checked_add(self.interval).unwrap_or(now);
        }
    }
}

pub trait ProbeAdapter {
    type Error;
    fn probe(&self, target: Ipv4Addr, method: ProbeMethod) -> Result<ProbeResult, Self::Error>;
}

#[derive(Debug, PartialEq, Eq)]
pub enum ProbeError<E> {
    OutsideScope,
    MismatchedResult,
    Adapter(E),
}

/// Verifica el alcance. El llamador debe comprobar además la autorización de sesión.
pub fn probe_in_scope<A: ProbeAdapter>(
    adapter: &A,
    scope: &NetworkScope,
    target: Ipv4Addr,
    method: ProbeMethod,
) -> Result<ProbeResult, ProbeError<A::Error>> {
    if !scope.contains_target(target) {
        return Err(ProbeError::OutsideScope);
    }
    let result = adapter.probe(target, method).map_err(ProbeError::Adapter)?;
    if result.target != target || result.method != method {
        return Err(ProbeError::MismatchedResult);
    }
    Ok(result)
}
