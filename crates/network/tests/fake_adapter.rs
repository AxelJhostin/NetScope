use std::time::{Duration, SystemTime, UNIX_EPOCH};

use netscope_application::{Clock, NetworkAdapter};
use netscope_domain::{InterfaceIpv4, NetworkScope, Observation, ObservationSource};
use netscope_network::{FakeNetworkAdapter, FixtureNeighbor};

struct FixedClock(SystemTime);

impl Clock for FixedClock {
    fn now(&self) -> SystemTime {
        self.0
    }
}

#[test]
fn fake_returns_only_usable_fixture_neighbors_with_fixed_timestamp() {
    let scope = NetworkScope::validate(
        "192.168.1.0/30",
        InterfaceIpv4 {
            id: "fixture".into(),
            address: [192, 168, 1, 2].into(),
            prefix: 24,
        },
    )
    .unwrap();
    let now = UNIX_EPOCH + Duration::from_secs(42);
    let neighbor = |last| FixtureNeighbor {
        ip: [192, 168, 1, last].into(),
        mac: None,
        hostname: None,
    };
    let named_neighbor = FixtureNeighbor {
        ip: [192, 168, 1, 2].into(),
        mac: Some([2, 0, 0, 0, 0, 2]),
        hostname: Some("fixture-host".into()),
    };
    let adapter = FakeNetworkAdapter::new(
        FixedClock(now),
        vec![
            neighbor(0),
            neighbor(1),
            named_neighbor.clone(),
            neighbor(3),
            neighbor(4),
        ],
    );

    assert_eq!(
        adapter.observations(&scope),
        [
            Observation {
                ip: [192, 168, 1, 1].into(),
                mac: None,
                hostname: None,
                source: ObservationSource::NeighborTable,
                observed_at: now,
            },
            Observation {
                ip: named_neighbor.ip,
                mac: named_neighbor.mac,
                hostname: named_neighbor.hostname,
                source: ObservationSource::NeighborTable,
                observed_at: now,
            },
        ]
    );
}
