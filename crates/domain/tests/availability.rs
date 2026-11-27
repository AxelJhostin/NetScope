use netscope_domain::{
    availability::{aggregate, Availability, MethodState},
    ProbeOutcome,
};
use std::time::{Duration, UNIX_EPOCH};

#[test]
fn mixed_methods_failures_and_errors_do_not_create_false_disconnects() {
    let now = UNIX_EPOCH + Duration::from_secs(100);
    let mut icmp = MethodState::default();
    for _ in 0..3 {
        icmp.record(ProbeOutcome::NoResponse, now);
    }
    let mut tcp = MethodState::default();
    tcp.record(
        ProbeOutcome::Response {
            elapsed: Duration::from_millis(2),
        },
        now,
    );
    assert_eq!(
        aggregate(
            &[icmp.clone(), tcp.clone()],
            true,
            now,
            Duration::from_secs(60),
            3
        ),
        Availability::Reachable
    );
    tcp.record(ProbeOutcome::LocalError, now);
    tcp.record(ProbeOutcome::Cancelled, now);
    assert_eq!(tcp.failures, 0);
    assert_eq!(
        aggregate(
            &[icmp, tcp],
            true,
            now + Duration::from_secs(61),
            Duration::from_secs(60),
            3
        ),
        Availability::Observed
    );
}
