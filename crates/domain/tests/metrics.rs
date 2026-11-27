use std::net::Ipv4Addr;
use std::num::NonZeroU16;
use std::time::{Duration, UNIX_EPOCH};

use netscope_domain::{metrics::calculate, ProbeMethod, ProbeOutcome, ProbeResult};

#[test]
fn metrics_separate_methods_and_exclude_local_errors_and_cancellations() {
    let make = |method, outcome| ProbeResult {
        target: Ipv4Addr::new(10, 0, 0, 1),
        method,
        outcome,
        measured_at: UNIX_EPOCH,
    };
    let tcp = ProbeMethod::Tcp(NonZeroU16::new(443).unwrap());
    let probes = vec![
        make(
            ProbeMethod::Icmp,
            ProbeOutcome::Response {
                elapsed: Duration::from_millis(20),
            },
        ),
        make(ProbeMethod::Icmp, ProbeOutcome::NoResponse),
        make(ProbeMethod::Icmp, ProbeOutcome::Cancelled),
        make(ProbeMethod::Icmp, ProbeOutcome::LocalError),
        make(
            tcp,
            ProbeOutcome::Response {
                elapsed: Duration::from_millis(4),
            },
        ),
    ];
    let icmp = calculate(&probes, ProbeMethod::Icmp);
    assert_eq!(icmp.icmp_loss, Some(0.5));
    assert_eq!(icmp.average_latency, Some(Duration::from_millis(20)));
    let tcp_metrics = calculate(&probes, tcp);
    assert_eq!(tcp_metrics.icmp_loss, None);
    assert_eq!(tcp_metrics.average_latency, Some(Duration::from_millis(4)));
    assert_eq!(calculate(&[], ProbeMethod::Icmp).icmp_loss, None);
}
