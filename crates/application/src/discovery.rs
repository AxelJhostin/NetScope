use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::NetworkAdapter;
use netscope_domain::{NetworkScope, Observation};

#[derive(Debug, PartialEq, Eq)]
pub enum DiscoveryError {
    InvalidRate,
}

pub struct DiscoveryResult {
    pub observations: Vec<Observation>,
    pub cancelled: bool,
}

/// Procesa como máximo un destino por intervalo. El adaptador aporta fixtures
/// antes del ciclo y no realiza operaciones de red.
pub fn discover<A, F>(
    adapter: &A,
    scope: &NetworkScope,
    rate_per_second: u32,
    cancelled: &AtomicBool,
    mut wait: F,
) -> Result<DiscoveryResult, DiscoveryError>
where
    A: NetworkAdapter,
    F: FnMut(Duration, &AtomicBool),
{
    if !(1..=20).contains(&rate_per_second) {
        return Err(DiscoveryError::InvalidRate);
    }
    let fixtures = adapter.observations(scope);
    let interval = Duration::from_secs_f64(1.0 / f64::from(rate_per_second));
    let mut observations = Vec::new();
    for (index, target) in scope.targets().enumerate() {
        if index > 0 {
            wait(interval, cancelled);
        }
        if cancelled.load(Ordering::SeqCst) {
            break;
        }
        observations.extend(fixtures.iter().filter(|item| item.ip == target).cloned());
    }
    Ok(DiscoveryResult {
        observations,
        cancelled: cancelled.load(Ordering::SeqCst),
    })
}
