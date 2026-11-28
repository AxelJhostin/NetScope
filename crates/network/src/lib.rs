#![forbid(unsafe_code)]

use std::net::Ipv4Addr;

use netscope_application::{Clock, NetworkAdapter};
use netscope_domain::{NetworkScope, Observation, ObservationSource};

pub mod macos;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixtureNeighbor {
    pub ip: Ipv4Addr,
    pub mac: Option<[u8; 6]>,
    pub hostname: Option<String>,
}

pub struct FakeNetworkAdapter<C> {
    clock: C,
    neighbors: Vec<FixtureNeighbor>,
}

impl<C> FakeNetworkAdapter<C> {
    pub fn new(clock: C, neighbors: Vec<FixtureNeighbor>) -> Self {
        Self { clock, neighbors }
    }
}

impl<C: Clock> NetworkAdapter for FakeNetworkAdapter<C> {
    fn observations(&self, scope: &NetworkScope) -> Vec<Observation> {
        let observed_at = self.clock.now();
        self.neighbors
            .iter()
            .filter(|neighbor| scope.contains_target(neighbor.ip))
            .map(|neighbor| Observation {
                ip: neighbor.ip,
                mac: neighbor.mac,
                hostname: neighbor.hostname.clone(),
                source: ObservationSource::NeighborTable,
                observed_at,
            })
            .collect()
    }
}

#[cfg(target_os = "macos")]
pub mod macos_probe;

#[cfg(windows)]
pub mod windows;
