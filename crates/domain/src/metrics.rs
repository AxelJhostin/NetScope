use std::time::Duration;

use crate::{ProbeMethod, ProbeOutcome, ProbeResult};

#[derive(Debug, PartialEq)]
pub struct Metrics {
    pub responses: usize,
    pub average_latency: Option<Duration>,
    pub icmp_loss: Option<f64>,
}

/// Calcula una ventana previamente seleccionada sin mezclar métodos ni puertos.
pub fn calculate(probes: &[ProbeResult], method: ProbeMethod) -> Metrics {
    let mut responses = 0usize;
    let mut missed = 0usize;
    let mut elapsed = Duration::ZERO;
    for probe in probes.iter().filter(|probe| probe.method == method) {
        match probe.outcome {
            ProbeOutcome::Response { elapsed: duration } => {
                responses += 1;
                elapsed = elapsed.saturating_add(duration);
            }
            ProbeOutcome::NoResponse => missed += 1,
            ProbeOutcome::LocalError | ProbeOutcome::Cancelled => {}
        }
    }
    let average_latency = u32::try_from(responses)
        .ok()
        .filter(|count| *count != 0)
        .map(|count| elapsed / count);
    let icmp_loss = if method == ProbeMethod::Icmp && responses + missed > 0 {
        Some(missed as f64 / (responses + missed) as f64)
    } else {
        None
    };
    Metrics {
        responses,
        average_latency,
        icmp_loss,
    }
}
