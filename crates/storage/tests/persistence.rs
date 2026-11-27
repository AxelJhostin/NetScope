use std::time::{Duration, UNIX_EPOCH};

use netscope_domain::{ProbeMethod, ProbeOutcome, ProbeResult};
use netscope_storage::SqliteStore;

#[test]
fn constraints_recovery_and_retention_preserve_inventory() {
    let mut store = SqliteStore::in_memory().unwrap();
    assert!(store.create_device("bad", "missing", 0).is_err());
    store
        .create_network("n1", "fixture", "10.0.0.0/24")
        .unwrap();
    store.create_network("n2", "other", "10.0.1.0/24").unwrap();
    store.create_device("d1", "n1", 0).unwrap();
    store.create_device("d2", "n2", 0).unwrap();
    store.start_run("r1", "n1", "monitoring", 0).unwrap();
    let probe = ProbeResult {
        target: [10, 0, 0, 1].into(),
        method: ProbeMethod::Icmp,
        outcome: ProbeOutcome::Response {
            elapsed: Duration::from_millis(5),
        },
        measured_at: UNIX_EPOCH + Duration::from_secs(1),
    };
    assert!(store.record_probe("r1", "d2", &probe).is_err());
    store.record_probe("r1", "d1", &probe).unwrap();
    assert_eq!(store.recover_interrupted(2_000).unwrap(), 1);
    assert_eq!(
        store.run_status("r1").unwrap().as_deref(),
        Some("interrupted")
    );
    assert!(store.record_probe("r1", "d1", &probe).is_err());
    assert_eq!(store.prune_probes(1_001).unwrap(), 1);
    assert_eq!(store.probe_count().unwrap(), 0);
    store.start_run("r2", "n1", "monitoring", 3_000).unwrap();
    store.record_probe("r2", "d1", &probe).unwrap();
    assert!(store
        .record_state_change("n1", "d1", "no_response", 4_000)
        .unwrap());
    assert!(!store
        .record_state_change("n1", "d1", "no_response", 5_000)
        .unwrap());
    assert!(store
        .record_state_change("n1", "d1", "reachable", 6_000)
        .unwrap());
    assert!(store
        .record_state_change("n1", "d2", "reachable", 6_000)
        .is_err());
    store.finish_run("r2", "completed", 7_000).unwrap();
    assert!(store.record_probe("r2", "d1", &probe).is_err());
}
