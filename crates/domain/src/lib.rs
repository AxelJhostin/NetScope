#![forbid(unsafe_code)]

pub mod availability;
pub mod metrics;
mod scope;

use std::net::Ipv4Addr;
use std::num::NonZeroU16;
use std::time::{Duration, SystemTime};

pub use scope::{InterfaceIpv4, NetworkScope, ScopeError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeMethod {
    Icmp,
    Tcp(NonZeroU16),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObservationSource {
    NeighborTable,
    Probe(ProbeMethod),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Observation {
    pub ip: Ipv4Addr,
    pub mac: Option<[u8; 6]>,
    pub hostname: Option<String>,
    pub source: ObservationSource,
    pub observed_at: SystemTime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdentityConfidence {
    Provisional,
    Correlated,
    Ambiguous,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub network_id: String,
    pub label: Option<String>,
    pub known: bool,
    pub confidence: IdentityConfidence,
    pub first_seen: SystemTime,
    pub last_seen: SystemTime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeOutcome {
    Response { elapsed: Duration },
    NoResponse,
    LocalError,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeResult {
    pub target: Ipv4Addr,
    pub method: ProbeMethod,
    pub outcome: ProbeOutcome,
    pub measured_at: SystemTime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobState {
    Pending,
    Running,
    Completed,
    Cancelled,
    Failed,
    Interrupted,
}
