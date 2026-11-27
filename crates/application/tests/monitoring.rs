use netscope_application::monitoring::{probe_in_scope, ProbeAdapter, ProbeError, Schedule};
use netscope_domain::{InterfaceIpv4, NetworkScope, ProbeMethod, ProbeOutcome, ProbeResult};
use std::net::Ipv4Addr;
use std::time::{Duration, Instant, UNIX_EPOCH};

struct Fake;
impl ProbeAdapter for Fake {
    type Error = ();
    fn probe(&self, target: Ipv4Addr, method: ProbeMethod) -> Result<ProbeResult, ()> {
        Ok(ProbeResult {
            target,
            method,
            outcome: ProbeOutcome::NoResponse,
            measured_at: UNIX_EPOCH,
        })
    }
}

#[test]
fn ticks_do_not_overlap_or_accumulate() {
    let start = Instant::now();
    assert!(Schedule::new(Duration::from_secs(29), start).is_none());
    let mut schedule = Schedule::new(Duration::from_secs(30), start).unwrap();
    assert!(schedule.begin(start));
    assert!(!schedule.begin(start + Duration::from_secs(60)));
    schedule.finish(start + Duration::from_secs(70));
    assert!(!schedule.begin(start + Duration::from_secs(70)));
    assert!(schedule.begin(start + Duration::from_secs(100)));
}

#[test]
fn probes_are_confined_to_validated_scope() {
    let scope = NetworkScope::validate(
        "10.0.0.0/30",
        InterfaceIpv4 {
            id: "fixture".into(),
            address: [10, 0, 0, 1].into(),
            prefix: 24,
        },
    )
    .unwrap();
    assert!(probe_in_scope(&Fake, &scope, [10, 0, 0, 1].into(), ProbeMethod::Icmp).is_ok());
    assert_eq!(
        probe_in_scope(&Fake, &scope, [10, 0, 0, 3].into(), ProbeMethod::Icmp),
        Err(ProbeError::OutsideScope)
    );
}
