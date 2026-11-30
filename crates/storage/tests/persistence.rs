use std::time::{Duration, UNIX_EPOCH};

use netscope_domain::{ProbeMethod, ProbeOutcome, ProbeResult};
use netscope_storage::SqliteStore;

#[test]
fn delete_probe_history_is_scoped_and_preserves_pending_alerts_and_streaks() {
    use netscope_application::service::MonitoringStore;
    let mut store = SqliteStore::in_memory().unwrap();
    for (n, i, d, run, cidr) in [
        ("one", "fixture", "d1", "r1", "10.0.0.0/24"),
        ("two", "other", "d2", "r2", "10.0.1.0/24"),
    ] {
        store.create_network(n, i, cidr).unwrap();
        store
            .add_manual_target(n, d, [10, 0, 0, 2].into(), 0)
            .unwrap();
        store.start_run(run, n, "monitoring", 0).unwrap();
        store
            .record_probe(
                run,
                d,
                &ProbeResult {
                    target: [10, 0, 0, 2].into(),
                    method: ProbeMethod::Icmp,
                    outcome: ProbeOutcome::NoResponse,
                    measured_at: UNIX_EPOCH + Duration::from_secs(1),
                },
            )
            .unwrap();
        if n == "one" {
            assert!(store.delete_probe_history("one", 0, 2000).is_err());
        }
        store.finish_run(run, "completed", 2000).unwrap();
    }
    assert!(store
        .record_state_change("one", "d1", "no_response", 2100)
        .unwrap());
    assert!(store
        .transfer_alert_to_inbox("one", 2200)
        .unwrap()
        .is_some());
    let before = store
        .method_state("d1", [10, 0, 0, 2].into(), ProbeMethod::Icmp)
        .unwrap();
    let settings = store.monitoring_settings().unwrap();
    assert_eq!(store.delete_probe_history("one", 0, 2000).unwrap(), 1);
    assert_eq!(store.probe_count().unwrap(), 1);
    assert_eq!(store.inbox_alerts("one", 0, 10).unwrap().len(), 1);
    assert_eq!(store.observed_devices("one").unwrap().len(), 1);
    assert_eq!(store.monitoring_settings().unwrap(), settings);
    let after = store
        .method_state("d1", [10, 0, 0, 2].into(), ProbeMethod::Icmp)
        .unwrap();
    assert_eq!(after.failures, before.failures);
    assert_eq!(after.last_response, before.last_response);
    assert_eq!(after.local_error, before.local_error);
    assert!(store.delete_probe_history("one", 2, 2).is_err());
    assert!(store.delete_probe_history("missing", 0, 2000).is_err());
}

#[test]
fn device_metadata_is_scoped_validated_and_persistent() {
    let path = std::env::temp_dir().join(format!(
        "netscope-metadata-{}-{}.sqlite",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    {
        let mut store = SqliteStore::open(&path).unwrap();
        store
            .create_network("one", "fixture", "10.0.0.0/24")
            .unwrap();
        store.create_network("two", "other", "10.0.1.0/24").unwrap();
        store
            .add_manual_target("one", "device", [10, 0, 0, 2].into(), 1)
            .unwrap();
        assert!(!store
            .update_device_metadata("two", "device", "intruso", true)
            .unwrap());
        assert!(store
            .update_device_metadata("one", "device", "  Oficina  ", true)
            .unwrap());
        assert!(store
            .update_device_metadata("one", "device", "bad\nlabel", false)
            .is_err());
        assert!(store
            .update_device_metadata("one", "device", &"x".repeat(129), false)
            .is_err());
    }
    let store = SqliteStore::open_existing(&path).unwrap();
    let device = store.observed_devices("one").unwrap().pop().unwrap();
    assert_eq!(device.label.as_deref(), Some("Oficina"));
    assert!(device.known);
    assert!(store
        .update_device_metadata("one", "device", "   ", false)
        .unwrap());
    let device = store.observed_devices("one").unwrap().pop().unwrap();
    assert_eq!(device.label, None);
    assert!(!device.known);
    drop(store);
    std::fs::remove_file(path).unwrap();
}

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

#[test]
fn disk_reopen_recovers_run_and_pages_probe_history() {
    let path = std::env::temp_dir().join(format!(
        "netscope-{}-{}.sqlite",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let probe = ProbeResult {
        target: [10, 0, 0, 1].into(),
        method: ProbeMethod::Icmp,
        outcome: ProbeOutcome::Response {
            elapsed: Duration::from_millis(5),
        },
        measured_at: UNIX_EPOCH + Duration::from_secs(1),
    };
    {
        let store = SqliteStore::open(&path).unwrap();
        store.create_network("n", "fixture", "10.0.0.0/24").unwrap();
        store.create_device("d", "n", 0).unwrap();
        store.start_run("r", "n", "monitoring", 0).unwrap();
        store.record_probe("r", "d", &probe).unwrap();
        let mut second = probe.clone();
        second.outcome = ProbeOutcome::NoResponse;
        second.measured_at += Duration::from_secs(1);
        store.record_probe("r", "d", &second).unwrap();
    }
    {
        let store = SqliteStore::open(&path).unwrap();
        assert_eq!(store.recover_interrupted(3_000).unwrap(), 1);
        assert_eq!(
            store.run_status("r").unwrap().as_deref(),
            Some("interrupted")
        );
        let first = store.probe_history("d", 1_000, 3_000, 0, 1).unwrap();
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].result, probe);
        assert_eq!(first[0].run_id, "r");
        let second = store
            .probe_history("d", 1_000, 3_000, first[0].id, 1)
            .unwrap();
        assert_eq!(second.len(), 1);
        assert_eq!(second[0].result.outcome, ProbeOutcome::NoResponse);
        assert!(store
            .probe_history("d", 1_000, 2_000, first[0].id, 1)
            .unwrap()
            .is_empty());
        assert!(store
            .probe_history("other", 1_000, 3_000, 0, 10)
            .unwrap()
            .is_empty());
        assert!(store.probe_history("d", 1_000, 3_000, 0, 0).is_err());
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn migrates_existing_version_one_without_losing_runs() {
    let path = std::env::temp_dir().join(format!(
        "netscope-v1-{}-{}.sqlite",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    {
        let connection = rusqlite::Connection::open(&path).unwrap();
        connection
            .execute_batch(include_str!("../migrations/0001_initial.sql"))
            .unwrap();
        connection.execute_batch("PRAGMA user_version = 1; INSERT INTO networks VALUES ('n', 'fixture', '10.0.0.0/24'); INSERT INTO scan_runs (id, network_id, kind, status, started_at) VALUES ('r', 'n', 'monitoring', 'running', 0);").unwrap();
    }
    {
        let store = SqliteStore::open(&path).unwrap();
        assert_eq!(store.run_status("r").unwrap().as_deref(), Some("running"));
        assert!(store.start_run("r2", "n", "monitoring", 1).is_err());
        assert_eq!(store.recover_interrupted(2).unwrap(), 1);
        store.start_run("r2", "n", "monitoring", 3).unwrap();
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn history_metrics_and_acknowledgement_use_windows_and_methods() {
    use netscope_domain::{Observation, ObservationSource};
    use std::num::NonZeroU16;
    let mut store = SqliteStore::in_memory().unwrap();
    store.create_network("n", "fixture", "10.0.0.0/24").unwrap();
    store.create_device("d", "n", 0).unwrap();
    store.start_run("discovery", "n", "discovery", 0).unwrap();
    let observation = Observation {
        ip: [10, 0, 0, 2].into(),
        mac: Some([1, 2, 3, 4, 5, 6]),
        hostname: Some("fixture".into()),
        source: ObservationSource::NeighborTable,
        observed_at: UNIX_EPOCH + Duration::from_secs(1),
    };
    store
        .record_observation("discovery", "d", &observation)
        .unwrap();
    store
        .record_observation("discovery", "d", &observation)
        .unwrap();
    store.finish_run("discovery", "completed", 2_000).unwrap();
    let first = store.observation_history("d", 1000, 2000, 0, 1).unwrap();
    assert_eq!(first[0].mac.as_deref(), Some("01:02:03:04:05:06"));
    assert_eq!(
        store
            .observation_history("d", 1000, 2000, first[0].id, 5)
            .unwrap()
            .len(),
        1
    );
    assert!(store
        .observation_history("d", 0, 1000, 0, 5)
        .unwrap()
        .is_empty());
    store.start_run("r", "n", "monitoring", 2_000).unwrap();
    let mut probe = ProbeResult {
        target: [10, 0, 0, 2].into(),
        method: ProbeMethod::Icmp,
        outcome: ProbeOutcome::Response {
            elapsed: Duration::from_millis(8),
        },
        measured_at: UNIX_EPOCH + Duration::from_secs(3),
    };
    store.record_probe("r", "d", &probe).unwrap();
    probe.outcome = ProbeOutcome::NoResponse;
    store.record_probe("r", "d", &probe).unwrap();
    probe.outcome = ProbeOutcome::LocalError;
    store.record_probe("r", "d", &probe).unwrap();
    probe.method = ProbeMethod::Tcp(NonZeroU16::new(443).unwrap());
    probe.outcome = ProbeOutcome::Response {
        elapsed: Duration::from_millis(2),
    };
    store.record_probe("r", "d", &probe).unwrap();
    let icmp = store.metrics("d", 2000, 4000, ProbeMethod::Icmp).unwrap();
    assert_eq!(icmp.responses, 1);
    assert_eq!(icmp.average_latency, Some(Duration::from_millis(8)));
    assert_eq!(icmp.icmp_loss, Some(0.5));
    let tcp = store.metrics("d", 2000, 4000, probe.method).unwrap();
    assert_eq!(tcp.average_latency, Some(Duration::from_millis(2)));
    assert_eq!(tcp.icmp_loss, None);
    assert_eq!(
        store
            .metrics("d", 0, 1000, ProbeMethod::Icmp)
            .unwrap()
            .icmp_loss,
        None
    );
    store
        .record_state_change("n", "d", "reachable", 3000)
        .unwrap();
    store
        .record_state_change("n", "d", "no_response", 4000)
        .unwrap();
    let events = store.event_history("d", 0, 5000, 0, 1).unwrap();
    assert_eq!(events.len(), 1);
    assert!(store.acknowledge_event(events[0].id, 5000).unwrap());
    assert!(!store.acknowledge_event(events[0].id, 6000).unwrap());
    assert_eq!(
        store.event_history("d", 0, 5000, 0, 1).unwrap()[0].acknowledged_at_ms,
        Some(5000)
    );
    assert_eq!(
        store.event_history("d", 0, 5000, events[0].id, 1).unwrap()[0].kind,
        "no_response"
    );
}

#[test]
fn undelivered_alerts_survive_restart_and_are_separate_from_acknowledgement() {
    let path = std::env::temp_dir().join(format!(
        "netscope-outbox-{}-{}.sqlite",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let event_id;
    {
        let mut store = SqliteStore::open(&path).unwrap();
        store.create_network("n", "fixture", "10.0.0.0/24").unwrap();
        store.create_device("d", "n", 0).unwrap();
        store
            .record_state_change("n", "d", "reachable", 1000)
            .unwrap();
        event_id = store.pending_alerts("n", 10).unwrap()[0].event_id;
    }
    {
        let mut store = SqliteStore::open(&path).unwrap();
        assert_eq!(store.pending_alerts("n", 10).unwrap()[0].event_id, event_id);
        assert_eq!(
            store
                .deliver_alert("n", 2000, |event| event.event_id == event_id)
                .unwrap(),
            Some(true)
        );
        assert!(store.pending_alerts("n", 10).unwrap().is_empty());
        assert_eq!(
            store.event_history("d", 0, 3000, 0, 10).unwrap()[0].acknowledged_at_ms,
            None
        );
    }
    {
        let store = SqliteStore::open(&path).unwrap();
        assert!(store.pending_alerts("n", 10).unwrap().is_empty());
        assert!(store.acknowledge_event(event_id, 3000).unwrap());
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn competing_consumers_serialize_delivery_and_failed_delivery_retries() {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Barrier,
    };
    let path = std::env::temp_dir().join(format!(
        "netscope-consumers-{}-{}.sqlite",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    {
        let mut store = SqliteStore::open(&path).unwrap();
        store.create_network("n", "fixture", "10.0.0.0/24").unwrap();
        store.create_device("d", "n", 0).unwrap();
        store.record_state_change("n", "d", "reachable", 1).unwrap();
        assert_eq!(store.deliver_alert("n", 2, |_| false).unwrap(), Some(false));
    }
    let barrier = Arc::new(Barrier::new(2));
    let deliveries = Arc::new(AtomicUsize::new(0));
    let handles: Vec<_> = (0..2)
        .map(|_| {
            let path = path.clone();
            let barrier = barrier.clone();
            let deliveries = deliveries.clone();
            std::thread::spawn(move || {
                let mut store = SqliteStore::open(path).unwrap();
                barrier.wait();
                store
                    .deliver_alert("n", 3, |_| {
                        deliveries.fetch_add(1, Ordering::SeqCst);
                        std::thread::sleep(Duration::from_millis(80));
                        true
                    })
                    .unwrap()
            })
        })
        .collect();
    let results: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    assert_eq!(deliveries.load(Ordering::SeqCst), 1);
    assert!(results.contains(&Some(true)));
    assert!(results.contains(&None));
    {
        let store = SqliteStore::open(&path).unwrap();
        assert!(store.pending_alerts("n", 10).unwrap().is_empty());
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn durable_inbox_recovers_before_and_after_commit_without_duplicates() {
    let path = std::env::temp_dir().join(format!(
        "netscope-inbox-{}-{}.sqlite",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let id;
    {
        let mut store = SqliteStore::open(&path).unwrap();
        store.create_network("n", "fixture", "10.0.0.0/24").unwrap();
        store.create_device("d", "n", 0).unwrap();
        store.record_state_change("n", "d", "reachable", 1).unwrap();
        id = store.pending_alerts("n", 1).unwrap()[0].event_id;
    }
    // Simula una caída antes del commit: SQLite descarta el INSERT sin confirmar.
    {
        let connection = rusqlite::Connection::open(&path).unwrap();
        connection.execute_batch("BEGIN IMMEDIATE").unwrap();
        connection
            .execute(
                "INSERT INTO notification_inbox (event_id, inserted_at) VALUES (?1, 2)",
                [id],
            )
            .unwrap();
    }
    {
        let mut store = SqliteStore::open(&path).unwrap();
        assert!(store.inbox_alerts("n", 0, 10).unwrap().is_empty());
        assert_eq!(store.transfer_alert_to_inbox("n", 3).unwrap(), Some(id));
    }
    // Simula reiniciar justo después del commit y vuelve a intentar la transferencia.
    {
        let mut store = SqliteStore::open(&path).unwrap();
        assert_eq!(store.transfer_alert_to_inbox("n", 4).unwrap(), None);
        assert_eq!(store.inbox_alerts("n", 0, 10).unwrap().len(), 1);
    }
    // Una reposición accidental de la cola tampoco crea una segunda entrada.
    {
        let connection = rusqlite::Connection::open(&path).unwrap();
        connection
            .execute(
                "UPDATE notification_outbox SET delivered_at = NULL WHERE event_id = ?1",
                [id],
            )
            .unwrap();
    }
    {
        let mut store = SqliteStore::open(&path).unwrap();
        assert_eq!(store.transfer_alert_to_inbox("n", 5).unwrap(), Some(id));
        assert_eq!(store.inbox_alerts("n", 0, 10).unwrap().len(), 1);
        assert!(store.mark_inbox_read(id, 6).unwrap());
        assert!(!store.mark_inbox_read(id, 7).unwrap());
    }
    {
        let store = SqliteStore::open(&path).unwrap();
        assert_eq!(
            store.inbox_alerts("n", 0, 10).unwrap()[0].read_at_ms,
            Some(6)
        );
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn inbox_ui_sync_and_acknowledgement_survive_reopen_and_respect_network() {
    let path = std::env::temp_dir().join(format!(
        "netscope-ui-{}-{}.sqlite",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let event;
    {
        let mut store = SqliteStore::open(&path).unwrap();
        store.create_network("n", "fixture", "10.0.0.0/24").unwrap();
        store
            .create_network("other", "other", "10.0.1.0/24")
            .unwrap();
        store.create_device("d", "n", 0).unwrap();
        store
            .record_state_change("n", "d", "reachable", 1000)
            .unwrap();
        store
            .record_state_change("n", "d", "no_response", 2000)
            .unwrap();
        assert_eq!(store.sync_inbox("n", 3000, 1).unwrap(), 1);
        assert_eq!(store.sync_inbox("n", 3001, 10).unwrap(), 1);
        assert_eq!(store.sync_inbox("n", 3002, 10).unwrap(), 0);
        let first = store.inbox_alerts("n", 0, 1).unwrap();
        event = first[0].event_id;
        assert_eq!(store.inbox_alerts("n", event, 1).unwrap().len(), 1);
        assert!(!store.acknowledge_inbox_alert("other", event, 4000).unwrap());
        assert!(store.acknowledge_inbox_alert("n", event, 4000).unwrap());
        assert!(store.acknowledge_inbox_alert("n", event, 5000).unwrap());
        assert!(store.sync_inbox("missing", 1, 1).is_err());
    }
    {
        let store = SqliteStore::open(&path).unwrap();
        let alerts = store.inbox_alerts("n", 0, 10).unwrap();
        assert_eq!(alerts.len(), 2);
        assert_eq!(alerts[0].read_at_ms, Some(4000));
        assert_eq!(alerts[1].read_at_ms, None);
        assert_eq!(
            store.event_history("d", 0, 3000, 0, 10).unwrap()[0].acknowledged_at_ms,
            Some(4000)
        );
        assert!(store.inbox_alerts("other", 0, 10).unwrap().is_empty());
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn alert_use_case_recovers_and_validates_screen_inputs() {
    use netscope_application::alerts::{acknowledge_alert, list_alerts, AlertError};
    let mut store = SqliteStore::in_memory().unwrap();
    store.create_network("n", "fixture", "10.0.0.0/24").unwrap();
    store.create_device("d", "n", 0).unwrap();
    store
        .record_state_change("n", "d", "no_response", 1000)
        .unwrap();
    assert!(matches!(
        list_alerts(&mut store, "n", -1, 20, 2000),
        Err(AlertError::InvalidInput)
    ));
    assert!(matches!(
        list_alerts(&mut store, "n", 0, 101, 2000),
        Err(AlertError::InvalidInput)
    ));
    let alerts = list_alerts(&mut store, "n", 0, 20, 2000).unwrap();
    assert_eq!(alerts.len(), 1);
    assert_eq!(alerts[0].kind, "no_response");
    assert!(acknowledge_alert(&mut store, "n", alerts[0].id, 3000).unwrap());
    assert_eq!(
        list_alerts(&mut store, "n", 0, 20, 4000).unwrap()[0].read_at_ms,
        Some(3000)
    );
    assert!(!acknowledge_alert(&mut store, "n", i64::MAX, 3000).unwrap());
}

#[test]
fn network_list_is_ordered_and_paginated() {
    let store = SqliteStore::in_memory().unwrap();
    store.create_network("b", "en1", "10.0.1.0/24").unwrap();
    store.create_network("a", "en0", "10.0.0.0/24").unwrap();
    let first = store.networks("", 1).unwrap();
    assert_eq!(first[0].id, "a");
    assert_eq!(store.networks(&first[0].id, 1).unwrap()[0].id, "b");
    assert!(store.networks("", 0).is_err());
}

#[test]
fn opening_existing_rejects_unrelated_sqlite_without_modifying_it() {
    let path = std::env::temp_dir().join(format!(
        "netscope-unrelated-{}-{}.sqlite",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE unrelated (value TEXT); INSERT INTO unrelated VALUES ('keep');",
        )
        .unwrap();
    }
    assert!(SqliteStore::open_existing(&path).is_err());
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        let value: String = conn
            .query_row("SELECT value FROM unrelated", [], |r| r.get(0))
            .unwrap();
        assert_eq!(value, "keep");
        let tables: i64 = conn
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type = 'table'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(tables, 1);
    }
    std::fs::remove_file(&path).unwrap();
    assert!(SqliteStore::open_existing(&path).is_err());
    assert!(!path.exists());
}

#[test]
fn discovery_persists_partial_inventory_and_separates_mac_conflicts() {
    use netscope_domain::{Observation, ObservationSource};
    let mut store = SqliteStore::in_memory().unwrap();
    store.create_network("n", "fixture", "10.0.0.0/24").unwrap();
    store.start_run("r", "n", "discovery", 0).unwrap();
    let mut obs = Observation {
        ip: [10, 0, 0, 2].into(),
        mac: Some([1, 2, 3, 4, 5, 6]),
        hostname: None,
        source: ObservationSource::NeighborTable,
        observed_at: UNIX_EPOCH + Duration::from_secs(1),
    };
    assert_eq!(store.record_discovery("r", "n", "a", &obs).unwrap(), "a");
    assert_eq!(
        store.record_discovery("r", "n", "unused", &obs).unwrap(),
        "a"
    );
    obs.mac = Some([1, 2, 3, 4, 5, 7]);
    assert_eq!(store.record_discovery("r", "n", "b", &obs).unwrap(), "b");
    let devices = store.observed_devices("n").unwrap();
    assert_eq!(devices.len(), 2);
    assert_eq!(devices[0].ip, devices[1].ip);
    store.finish_run("r", "cancelled", 2000).unwrap();
    assert!(store.record_discovery("r", "n", "c", &obs).is_err());
    assert_eq!(
        store
            .observation_history("a", 0, 2000, 0, 10)
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn manual_target_is_not_reported_as_observed_and_duplicate_is_rejected() {
    let mut store = SqliteStore::in_memory().unwrap();
    store.create_network("n", "fixture", "10.0.0.0/24").unwrap();
    let ip = [10, 0, 0, 2].into();
    store.add_manual_target("n", "manual", ip, 1000).unwrap();
    assert!(store.add_manual_target("n", "duplicate", ip, 1000).is_err());
    let inventory = store.observed_devices("n").unwrap();
    assert_eq!(inventory.len(), 1);
    assert!(!inventory[0].observed);
    assert_eq!(inventory[0].ip, "10.0.0.2");
    assert!(store
        .observation_history("manual", 0, 2000, 0, 10)
        .unwrap()
        .is_empty());
}

#[test]
fn new_device_alert_is_deduplicated_across_scans_and_survives_restart() {
    use netscope_application::service::NotificationKind;
    use netscope_domain::{Observation, ObservationSource};
    let path = std::env::temp_dir().join(format!(
        "netscope-new-alert-{}-{}.sqlite",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let observation = Observation {
        ip: [10, 0, 0, 2].into(),
        mac: Some([1, 2, 3, 4, 5, 6]),
        hostname: None,
        source: ObservationSource::NeighborTable,
        observed_at: UNIX_EPOCH + Duration::from_secs(1),
    };
    let event_id;
    {
        let mut store = SqliteStore::open(&path).unwrap();
        store.create_network("n", "fixture", "10.0.0.0/24").unwrap();
        store.start_run("r1", "n", "discovery", 0).unwrap();
        assert_eq!(
            store
                .record_discovery("r1", "n", "d1", &observation)
                .unwrap(),
            "d1"
        );
        assert_eq!(
            store
                .record_discovery("r1", "n", "unused", &observation)
                .unwrap(),
            "d1"
        );
        let pending = store.pending_alerts("n", 10).unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].kind, NotificationKind::NewDevice);
        event_id = pending[0].event_id;
        assert_eq!(store.sync_inbox("n", 2000, 10).unwrap(), 1);
        assert!(store.acknowledge_inbox_alert("n", event_id, 2100).unwrap());
        store.finish_run("r1", "completed", 2200).unwrap();
    }
    {
        let mut store = SqliteStore::open_existing(&path).unwrap();
        assert_eq!(
            store.inbox_alerts("n", 0, 10).unwrap()[0].kind,
            "new_device"
        );
        store.start_run("r2", "n", "discovery", 3000).unwrap();
        assert_eq!(
            store
                .record_discovery("r2", "n", "unused2", &observation)
                .unwrap(),
            "d1"
        );
        assert!(store.pending_alerts("n", 10).unwrap().is_empty());
        let mut changed = observation.clone();
        changed.mac = Some([1, 2, 3, 4, 5, 7]);
        assert_eq!(
            store.record_discovery("r2", "n", "d2", &changed).unwrap(),
            "d2"
        );
        assert_eq!(
            store.pending_alerts("n", 10).unwrap()[0].kind,
            NotificationKind::NewDevice
        );
        assert_eq!(
            store.inbox_alerts("n", 0, 10).unwrap()[0].read_at_ms,
            Some(2100)
        );
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn discovery_rolls_back_device_and_alert_together_on_storage_failure() {
    use netscope_domain::{Observation, ObservationSource};
    let path = std::env::temp_dir().join(format!(
        "netscope-alert-failure-{}-{}.sqlite",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    {
        let mut store = SqliteStore::open(&path).unwrap();
        store.create_network("n", "fixture", "10.0.0.0/24").unwrap();
        store.start_run("r", "n", "discovery", 0).unwrap();
        let connection = rusqlite::Connection::open(&path).unwrap();
        connection.execute_batch("CREATE TRIGGER reject_alert BEFORE INSERT ON events BEGIN SELECT RAISE(ABORT,'simulated failure'); END;").unwrap();
        drop(connection);
        let observation = Observation {
            ip: [10, 0, 0, 2].into(),
            mac: Some([1, 2, 3, 4, 5, 6]),
            hostname: None,
            source: ObservationSource::NeighborTable,
            observed_at: UNIX_EPOCH + Duration::from_secs(1),
        };
        assert!(store.record_discovery("r", "n", "d", &observation).is_err());
        assert!(store.observed_devices("n").unwrap().is_empty());
        assert!(store.pending_alerts("n", 10).unwrap().is_empty());
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn migration_backfills_method_state_before_retention() {
    use netscope_application::service::MonitoringStore;
    use netscope_domain::{ProbeMethod, ProbeOutcome, ProbeResult};
    use std::time::{Duration, UNIX_EPOCH};
    let path = std::env::temp_dir().join(format!(
        "netscope-migration-streak-{}-{}.sqlite",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    {
        let store = SqliteStore::open(&path).unwrap();
        store.create_network("n", "fixture", "10.0.0.0/24").unwrap();
        store.create_device("d", "n", 0).unwrap();
        store.start_run("r", "n", "monitoring", 0).unwrap();
        let address = [10, 0, 0, 2].into();
        for outcome in [
            ProbeOutcome::Response {
                elapsed: Duration::from_millis(2),
            },
            ProbeOutcome::NoResponse,
            ProbeOutcome::LocalError,
        ] {
            store
                .record_probe(
                    "r",
                    "d",
                    &ProbeResult {
                        target: address,
                        method: ProbeMethod::Icmp,
                        outcome,
                        measured_at: UNIX_EPOCH + Duration::from_secs(1),
                    },
                )
                .unwrap();
        }
    }
    {
        let db = rusqlite::Connection::open(&path).unwrap();
        db.execute_batch(
            "DROP TRIGGER update_method_state; DROP TABLE method_state; DROP TABLE monitoring_settings; PRAGMA user_version = 6;",
        )
        .unwrap();
    }
    {
        let mut store = SqliteStore::open(&path).unwrap();
        assert_eq!(store.prune_probes(2000).unwrap(), 3);
        let state = store
            .method_state("d", [10, 0, 0, 2].into(), ProbeMethod::Icmp)
            .unwrap();
        assert_eq!(state.failures, 1);
        assert_eq!(
            state.last_response,
            Some(UNIX_EPOCH + Duration::from_secs(1))
        );
        assert!(state.local_error);
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn inventory_details_keep_sources_and_last_event_scoped_to_network() {
    use netscope_domain::{Observation, ObservationSource};
    let mut store = SqliteStore::in_memory().unwrap();
    store.create_network("n", "en0", "10.0.0.0/24").unwrap();
    store.create_network("other", "en1", "10.0.1.0/24").unwrap();
    store.start_run("scan", "n", "discovery", 0).unwrap();
    let observation = Observation {
        ip: [10, 0, 0, 2].into(),
        mac: Some([0, 1, 2, 3, 4, 5]),
        hostname: Some("equipo-prueba".into()),
        source: ObservationSource::NeighborTable,
        observed_at: UNIX_EPOCH + Duration::from_secs(2),
    };
    store
        .record_discovery("scan", "n", "observed", &observation)
        .unwrap();
    store
        .add_manual_target("n", "manual", [10, 0, 0, 3].into(), 3000)
        .unwrap();
    store
        .add_manual_target("other", "other-device", [10, 0, 1, 2].into(), 3000)
        .unwrap();
    store
        .record_state_change("n", "observed", "reachable", 4000)
        .unwrap();
    store
        .record_state_change("n", "observed", "no_response", 5000)
        .unwrap();
    let list = store.observed_devices("n").unwrap();
    assert_eq!(list.len(), 2);
    let seen = list.iter().find(|d| d.id == "observed").unwrap();
    assert!(seen.observed);
    assert_eq!(seen.mac.as_deref(), Some("00:01:02:03:04:05"));
    assert_eq!(seen.hostname.as_deref(), Some("equipo-prueba"));
    assert_eq!(seen.last_seen_ms, 2000);
    assert_eq!(seen.last_event.as_deref(), Some("no_response"));
    assert_eq!(seen.last_event_ms, Some(5000));
    let manual = list.iter().find(|d| d.id == "manual").unwrap();
    assert!(!manual.observed);
    assert!(manual.hostname.is_none() && manual.mac.is_none() && manual.last_event.is_none());
    assert_eq!(store.observed_devices("other").unwrap().len(), 1);
}

#[test]
fn latency_series_is_bounded_ordered_and_separate_by_method() {
    use std::num::NonZeroU16;
    let store = SqliteStore::in_memory().unwrap();
    store.create_network("n", "fixture", "10.0.0.0/24").unwrap();
    store.create_device("d", "n", 0).unwrap();
    store.start_run("r", "n", "monitoring", 0).unwrap();
    for i in 0..125 {
        store
            .record_probe(
                "r",
                "d",
                &ProbeResult {
                    target: [10, 0, 0, 2].into(),
                    method: ProbeMethod::Icmp,
                    outcome: ProbeOutcome::Response {
                        elapsed: Duration::from_millis(i),
                    },
                    measured_at: UNIX_EPOCH + Duration::from_millis(i),
                },
            )
            .unwrap();
    }
    let tcp = ProbeMethod::Tcp(NonZeroU16::new(443).unwrap());
    store
        .record_probe(
            "r",
            "d",
            &ProbeResult {
                target: [10, 0, 0, 2].into(),
                method: tcp,
                outcome: ProbeOutcome::Response {
                    elapsed: Duration::from_millis(999),
                },
                measured_at: UNIX_EPOCH + Duration::from_millis(999),
            },
        )
        .unwrap();
    let points = store.recent_latency("d", ProbeMethod::Icmp, 120).unwrap();
    assert_eq!(points.len(), 120);
    assert_eq!(points.first(), Some(&(5, 5.0)));
    assert_eq!(points.last(), Some(&(124, 124.0)));
    assert_eq!(
        store.recent_latency("d", tcp, 120).unwrap(),
        vec![(999, 999.0)]
    );
}

#[test]
fn monitoring_settings_persist_and_reject_invalid_updates() {
    use netscope_storage::MonitoringSettings;
    let path = std::env::temp_dir().join(format!(
        "netscope-settings-{}-{}.sqlite",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let settings = MonitoringSettings {
        interval_secs: 90,
        timeout_ms: 1500,
        rate_per_second: 4,
        threshold: 2,
        retention_days: 30,
        concurrency: 4,
    };
    {
        let store = SqliteStore::open(&path).unwrap();
        assert_eq!(store.monitoring_settings().unwrap().interval_secs, 60);
        store.set_monitoring_settings(settings).unwrap();
        assert!(store
            .set_monitoring_settings(MonitoringSettings {
                rate_per_second: 11,
                ..settings
            })
            .is_err());
        assert_eq!(store.monitoring_settings().unwrap(), settings);
    }
    let store = SqliteStore::open_existing(&path).unwrap();
    assert_eq!(store.monitoring_settings().unwrap(), settings);
    drop(store);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn csv_export_filters_network_and_half_open_time_range() {
    let store = SqliteStore::in_memory().unwrap();
    for (network, interface, device, run, subnet) in [
        ("n1", "one", "d1", "r1", "10.0.0.0/24"),
        ("n2", "two", "d2", "r2", "10.0.1.0/24"),
    ] {
        store.create_network(network, interface, subnet).unwrap();
        store.create_device(device, network, 0).unwrap();
        store.start_run(run, network, "monitoring", 0).unwrap();
        for second in [1, 2, 3] {
            store
                .record_probe(
                    run,
                    device,
                    &ProbeResult {
                        target: [10, 0, 0, 2].into(),
                        method: ProbeMethod::Icmp,
                        outcome: ProbeOutcome::NoResponse,
                        measured_at: UNIX_EPOCH + Duration::from_secs(second),
                    },
                )
                .unwrap();
        }
    }
    let mut output = Vec::new();
    assert_eq!(
        store
            .export_probes_csv("n1", 2000, 3000, &mut output)
            .unwrap(),
        1
    );
    let text = String::from_utf8(output).unwrap();
    assert_eq!(text.lines().count(), 2);
    assert!(text.contains("\"2000\""));
    assert!(!text.contains("\"3000\""));
    assert!(store
        .export_probes_csv("missing", 0, 3000, Vec::new())
        .is_err());
    assert!(store
        .export_probes_csv("n1", 3000, 3000, Vec::new())
        .is_err());
}

#[test]
fn migration_from_v8_preserves_settings_and_defaults_to_no_deletion() {
    let path = std::env::temp_dir().join(format!(
        "netscope-v8-{}-{}.sqlite",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    {
        let store = SqliteStore::open(&path).unwrap();
        store.create_network("n", "fixture", "10.0.0.0/24").unwrap();
    }
    {
        let db = rusqlite::Connection::open(&path).unwrap();
        db.execute_batch("ALTER TABLE monitoring_settings DROP COLUMN concurrency; ALTER TABLE monitoring_settings DROP COLUMN retention_days; UPDATE monitoring_settings SET interval_secs=90; PRAGMA user_version=8;").unwrap();
    }
    let store = SqliteStore::open_existing(&path).unwrap();
    let settings = store.monitoring_settings().unwrap();
    assert_eq!(settings.interval_secs, 90);
    assert_eq!(settings.retention_days, 0);
    assert_eq!(settings.concurrency, 1);
    assert!(store.network("n").unwrap().is_some());
    drop(store);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn recent_session_results_require_active_run_and_fresh_latest_sample() {
    let store = SqliteStore::in_memory().unwrap();
    store.create_network("n", "fixture", "10.0.0.0/24").unwrap();
    store
        .create_network("other", "other", "10.0.1.0/24")
        .unwrap();
    store.create_device("d", "n", 0).unwrap();
    store.start_run("r", "n", "monitoring", 0).unwrap();
    let probe = |second, outcome| ProbeResult {
        target: [10, 0, 0, 2].into(),
        method: ProbeMethod::Icmp,
        outcome,
        measured_at: UNIX_EPOCH + Duration::from_secs(second),
    };
    store
        .record_probe(
            "r",
            "d",
            &probe(
                10,
                ProbeOutcome::Response {
                    elapsed: Duration::from_millis(2),
                },
            ),
        )
        .unwrap();
    assert_eq!(
        store
            .recent_session_results("n", "r", 9_000, 11_000)
            .unwrap(),
        vec![("d".into(), "10.0.0.2".into(), "response".into())]
    );
    assert!(store
        .recent_session_results("other", "r", 9_000, 11_000)
        .unwrap()
        .is_empty());
    assert!(store
        .recent_session_results("n", "r", 10_001, 20_000)
        .unwrap()
        .is_empty());
    store
        .record_probe("r", "d", &probe(9, ProbeOutcome::LocalError))
        .unwrap();
    assert!(store
        .recent_session_results("n", "r", 9_500, 11_000)
        .unwrap()
        .is_empty());
    store.finish_run("r", "completed", 20_000).unwrap();
    assert!(store
        .recent_session_results("n", "r", 0, 20_000)
        .unwrap()
        .is_empty());
}
