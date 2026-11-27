use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use netscope_application::discovery::{discover, DiscoveryError};
use netscope_application::NetworkAdapter;
use netscope_domain::{InterfaceIpv4, NetworkScope, Observation, ObservationSource};

struct Fixtures;

impl NetworkAdapter for Fixtures {
    fn observations(&self, _: &NetworkScope) -> Vec<Observation> {
        [1, 2]
            .into_iter()
            .map(|last| Observation {
                ip: [10, 0, 0, last].into(),
                mac: None,
                hostname: None,
                source: ObservationSource::NeighborTable,
                observed_at: std::time::UNIX_EPOCH,
            })
            .collect()
    }
}

fn scope() -> NetworkScope {
    NetworkScope::validate(
        "10.0.0.0/30",
        InterfaceIpv4 {
            id: "fixture".into(),
            address: [10, 0, 0, 1].into(),
            prefix: 24,
        },
    )
    .unwrap()
}

#[test]
fn rate_is_bounded_and_waits_between_targets() {
    let cancelled = AtomicBool::new(false);
    let mut waits = Vec::new();
    let result = discover(&Fixtures, &scope(), 10, &cancelled, |duration, _| {
        waits.push(duration)
    })
    .unwrap();
    assert_eq!(result.observations.len(), 2);
    assert_eq!(waits, [Duration::from_millis(100)]);
    assert!(matches!(
        discover(&Fixtures, &scope(), 21, &cancelled, |_, _| {}),
        Err(DiscoveryError::InvalidRate)
    ));
    assert!(matches!(
        discover(&Fixtures, &scope(), 0, &cancelled, |_, _| {}),
        Err(DiscoveryError::InvalidRate)
    ));
}

#[test]
fn cancellation_preserves_partial_observations() {
    let cancelled = AtomicBool::new(false);
    let result = discover(&Fixtures, &scope(), 10, &cancelled, |_, flag| {
        flag.store(true, Ordering::SeqCst)
    })
    .unwrap();
    assert!(result.cancelled);
    assert_eq!(result.observations.len(), 1);
}
