use std::time::{Duration, SystemTime};

use crate::ProbeOutcome;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Availability {
    Unknown,
    Observed,
    Reachable,
    NoResponse,
    Error,
}

#[derive(Debug, Clone, Default)]
pub struct MethodState {
    pub failures: u32,
    pub last_response: Option<SystemTime>,
    pub local_error: bool,
}

impl MethodState {
    pub fn record(&mut self, outcome: ProbeOutcome, now: SystemTime) {
        match outcome {
            ProbeOutcome::Response { .. } => {
                self.failures = 0;
                self.last_response = Some(now);
                self.local_error = false;
            }
            ProbeOutcome::NoResponse => {
                self.failures = self.failures.saturating_add(1);
                self.local_error = false;
            }
            ProbeOutcome::LocalError => self.local_error = true,
            ProbeOutcome::Cancelled => {}
        }
    }
}

pub fn aggregate(
    methods: &[MethodState],
    observed: bool,
    now: SystemTime,
    freshness: Duration,
    threshold: u32,
) -> Availability {
    if methods.iter().any(|method| {
        method
            .last_response
            .is_some_and(|last| now.duration_since(last).is_ok_and(|age| age <= freshness))
    }) {
        return Availability::Reachable;
    }
    if !methods.is_empty()
        && threshold > 0
        && methods.iter().all(|method| method.failures >= threshold)
    {
        return Availability::NoResponse;
    }
    if !methods.is_empty() && methods.iter().all(|method| method.local_error) {
        return Availability::Error;
    }
    if observed {
        Availability::Observed
    } else {
        Availability::Unknown
    }
}
