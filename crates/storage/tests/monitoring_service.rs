use netscope_application::service::{
    Authorization, BoundedProbe, Config, InterfaceSource, Monitor, Pacer, RunStatus, ServiceError,
    Target,
};
use netscope_domain::{InterfaceIpv4, NetworkScope, ProbeMethod, ProbeOutcome, ProbeResult};
use netscope_storage::SqliteStore;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, UNIX_EPOCH};

fn scope() -> NetworkScope {
    NetworkScope::validate(
        "10.0.0.0/24",
        InterfaceIpv4 {
            id: "fixture".into(),
            address: [10, 0, 0, 1].into(),
            prefix: 24,
        },
    )
    .unwrap()
}
fn config() -> Config {
    Config {
        interval: Duration::from_secs(30),
        timeout: Duration::from_secs(1),
        rate_per_second: 10,
        threshold: 2,
        freshness: Duration::from_secs(1),
    }
}
fn target() -> Target {
    Target {
        device_id: "d".into(),
        address: [10, 0, 0, 2].into(),
        observed: true,
    }
}
struct Interfaces(Vec<InterfaceIpv4>);
impl InterfaceSource for Interfaces {
    fn interfaces(&mut self) -> Vec<InterfaceIpv4> {
        self.0.clone()
    }
}
struct Paced(usize);
impl Pacer for Paced {
    fn wait(&mut self, d: Duration, _: &AtomicBool) -> bool {
        assert_eq!(d, Duration::from_millis(100));
        self.0 += 1;
        true
    }
}
struct Fake {
    outcome: ProbeOutcome,
    calls: usize,
}
impl BoundedProbe for Fake {
    type Error = ();
    fn is_bound_to(&self, _: &InterfaceIpv4) -> bool {
        true
    }
    fn supports(&self, _: ProbeMethod) -> bool {
        true
    }
    fn probe(
        &mut self,
        target: std::net::Ipv4Addr,
        method: ProbeMethod,
        timeout: Duration,
        _: &AtomicBool,
    ) -> Result<ProbeResult, ()> {
        assert_eq!(timeout, Duration::from_secs(1));
        self.calls += 1;
        Ok(ProbeResult {
            target,
            method,
            outcome: self.outcome,
            measured_at: UNIX_EPOCH + Duration::from_secs(10),
        })
    }
}
fn initialized() -> SqliteStore {
    let store = SqliteStore::in_memory().unwrap();
    store.create_network("n", "fixture", "10.0.0.0/24").unwrap();
    store.create_device("d", "n", 0).unwrap();
    store
}

#[test]
fn confirmed_monitor_persists_and_deduplicates_aggregate_alerts() {
    let scope = scope();
    assert!(Authorization::confirm(scope.clone(), vec![ProbeMethod::Icmp], "no").is_none());
    let auth = Authorization::confirm(scope.clone(), vec![ProbeMethod::Icmp], "SI").unwrap();
    let mut store = initialized();
    let mut monitor = Monitor::start(
        &auth,
        &mut store,
        "r",
        "n",
        vec![target()],
        config(),
        &[scope.interface().clone()],
        0,
    )
    .unwrap();
    let mut interfaces = Interfaces(vec![scope.interface().clone()]);
    let mut pacer = Paced(0);
    let cancelled = AtomicBool::new(false);
    let mut fake = Fake {
        outcome: ProbeOutcome::NoResponse,
        calls: 0,
    };
    let now = || (UNIX_EPOCH + Duration::from_secs(10), 10_000);
    let start = Instant::now();
    for i in 0..3 {
        assert_eq!(
            monitor
                .cycle(
                    &mut fake,
                    &mut interfaces,
                    &mut pacer,
                    &cancelled,
                    now,
                    start + Duration::from_secs(i * 31)
                )
                .unwrap(),
            1
        );
    }
    assert_eq!(
        monitor
            .cycle(
                &mut fake,
                &mut interfaces,
                &mut pacer,
                &cancelled,
                now,
                start + Duration::from_secs(63)
            )
            .unwrap(),
        0
    );
    fake.outcome = ProbeOutcome::Response {
        elapsed: Duration::from_millis(4),
    };
    monitor
        .cycle(
            &mut fake,
            &mut interfaces,
            &mut pacer,
            &cancelled,
            now,
            start + Duration::from_secs(93),
        )
        .unwrap();
    monitor.finish(RunStatus::Completed, 11_000).unwrap();
    drop(monitor);
    assert_eq!(pacer.0, 4);
    assert_eq!(store.probe_count().unwrap(), 4);
    assert_eq!(
        store.state_events("d").unwrap(),
        vec!["no_response", "reachable"]
    );
    assert_eq!(store.run_status("r").unwrap().as_deref(), Some("completed"));
}

#[test]
fn invalid_scope_interface_and_cancel_never_start_probes() {
    let scope = scope();
    let auth = Authorization::confirm(scope.clone(), vec![ProbeMethod::Icmp], "SI").unwrap();
    let mut store = initialized();
    let mut invalid = target();
    invalid.address = [10, 0, 1, 2].into();
    assert!(matches!(
        Monitor::start(
            &auth,
            &mut store,
            "bad",
            "n",
            vec![invalid],
            config(),
            &[scope.interface().clone()],
            0
        ),
        Err(ServiceError::InvalidConfig)
    ));
    let mut monitor = Monitor::start(
        &auth,
        &mut store,
        "r",
        "n",
        vec![target()],
        config(),
        &[scope.interface().clone()],
        0,
    )
    .unwrap();
    let mut fake = Fake {
        outcome: ProbeOutcome::NoResponse,
        calls: 0,
    };
    let mut pacer = Paced(0);
    let cancelled = AtomicBool::new(true);
    assert_eq!(
        monitor
            .cycle(
                &mut fake,
                &mut Interfaces(vec![scope.interface().clone()]),
                &mut pacer,
                &cancelled,
                || (UNIX_EPOCH, 0),
                Instant::now() + Duration::from_secs(1)
            )
            .unwrap(),
        0
    );
    drop(monitor);
    assert_eq!(fake.calls, 0);
    assert_eq!(store.run_status("r").unwrap().as_deref(), Some("cancelled"));
    cancelled.store(false, Ordering::SeqCst);
    let mut monitor = Monitor::start(
        &auth,
        &mut store,
        "r2",
        "n",
        vec![target()],
        config(),
        &[scope.interface().clone()],
        0,
    )
    .unwrap();
    assert!(matches!(
        monitor.cycle(
            &mut fake,
            &mut Interfaces(vec![]),
            &mut pacer,
            &cancelled,
            || (UNIX_EPOCH, 0),
            Instant::now() + Duration::from_secs(1)
        ),
        Err(ServiceError::Unauthorized)
    ));
    drop(monitor);
    assert_eq!(fake.calls, 0);
    assert_eq!(store.run_status("r2").unwrap().as_deref(), Some("failed"));
    assert!(matches!(
        Monitor::start(
            &auth,
            &mut store,
            "r3",
            "n",
            vec![target()],
            config(),
            &[scope.interface().clone()],
            0
        ),
        Err(ServiceError::Unauthorized)
    ));
}

#[test]
fn database_enforces_one_live_run_across_connections_and_recovers() {
    let path = std::env::temp_dir().join(format!(
        "netscope-lock-{}-{}.sqlite",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    {
        let mut a = SqliteStore::open(&path).unwrap();
        a.create_network("n", "fixture", "10.0.0.0/24").unwrap();
        a.create_device("d", "n", 0).unwrap();
        let mut b = SqliteStore::open(&path).unwrap();
        let scope = scope();
        let auth = Authorization::confirm(scope.clone(), vec![ProbeMethod::Icmp], "SI").unwrap();
        let live = Monitor::start(
            &auth,
            &mut a,
            "a",
            "n",
            vec![target()],
            config(),
            &[scope.interface().clone()],
            0,
        )
        .unwrap();
        assert!(Monitor::start(
            &auth,
            &mut b,
            "b",
            "n",
            vec![target()],
            config(),
            &[scope.interface().clone()],
            0
        )
        .is_err());
        drop(live);
        drop(a);
        drop(b);
    }
    {
        let mut store = SqliteStore::open(&path).unwrap();
        assert_eq!(store.recover_interrupted(5_000).unwrap(), 1);
        let scope = scope();
        let auth = Authorization::confirm(scope.clone(), vec![ProbeMethod::Icmp], "SI").unwrap();
        let mut next = Monitor::start(
            &auth,
            &mut store,
            "b",
            "n",
            vec![target()],
            config(),
            &[scope.interface().clone()],
            6_000,
        )
        .unwrap();
        next.finish(RunStatus::Completed, 7_000).unwrap();
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn invalid_persisted_probe_rolls_back_and_failed_run_is_closed() {
    let scope = scope();
    let auth = Authorization::confirm(scope.clone(), vec![ProbeMethod::Icmp], "SI").unwrap();
    let mut store = initialized();
    let mut monitor = Monitor::start(
        &auth,
        &mut store,
        "r",
        "n",
        vec![target()],
        config(),
        &[scope.interface().clone()],
        0,
    )
    .unwrap();
    let mut fake = Fake {
        outcome: ProbeOutcome::Response {
            elapsed: Duration::MAX,
        },
        calls: 0,
    };
    assert!(matches!(
        monitor.cycle(
            &mut fake,
            &mut Interfaces(vec![scope.interface().clone()]),
            &mut Paced(0),
            &AtomicBool::new(false),
            || (UNIX_EPOCH, 0),
            Instant::now() + Duration::from_secs(1)
        ),
        Err(ServiceError::Storage(_))
    ));
    drop(monitor);
    assert_eq!(store.probe_count().unwrap(), 0);
    assert!(store.state_events("d").unwrap().is_empty());
    assert_eq!(store.run_status("r").unwrap().as_deref(), Some("failed"));
}

#[test]
fn tcp_port_is_confirmed_and_errors_do_not_trigger_alerts() {
    use std::num::NonZeroU16;
    let scope = scope();
    let tcp = ProbeMethod::Tcp(NonZeroU16::new(443).unwrap());
    let another = ProbeMethod::Tcp(NonZeroU16::new(80).unwrap());
    assert!(Authorization::confirm(scope.clone(), vec![tcp, another], "SI").is_none());
    assert!(Authorization::confirm(scope.clone(), vec![tcp, tcp], "SI").is_none());
    let auth = Authorization::confirm(scope.clone(), vec![ProbeMethod::Icmp, tcp], "SI").unwrap();
    let mut store = initialized();
    let mut monitor = Monitor::start(
        &auth,
        &mut store,
        "r",
        "n",
        vec![target()],
        config(),
        &[scope.interface().clone()],
        0,
    )
    .unwrap();
    let mut fake = Fake {
        outcome: ProbeOutcome::LocalError,
        calls: 0,
    };
    monitor
        .cycle(
            &mut fake,
            &mut Interfaces(vec![scope.interface().clone()]),
            &mut Paced(0),
            &AtomicBool::new(false),
            || (UNIX_EPOCH, 0),
            Instant::now() + Duration::from_secs(1),
        )
        .unwrap();
    monitor.finish(RunStatus::Completed, 0).unwrap();
    drop(monitor);
    assert_eq!(fake.calls, 2);
    assert!(store.state_events("d").unwrap().is_empty());
    let history = store.probe_history("d", 0, 20_000, 0, 10).unwrap();
    assert_eq!(history[0].result.method, ProbeMethod::Icmp);
    assert_eq!(history[1].result.method, tcp);
}

#[test]
fn concurrent_starts_allow_only_one_monitor() {
    use std::sync::{Arc, Barrier};
    let path = std::env::temp_dir().join(format!(
        "netscope-race-{}-{}.sqlite",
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
    }
    let barrier = Arc::new(Barrier::new(2));
    let threads: Vec<_> = (0..2)
        .map(|i| {
            let path = path.clone();
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                let mut store = SqliteStore::open(path).unwrap();
                let scope = scope();
                let auth =
                    Authorization::confirm(scope.clone(), vec![ProbeMethod::Icmp], "SI").unwrap();
                barrier.wait();
                let monitor = Monitor::start(
                    &auth,
                    &mut store,
                    &format!("r{i}"),
                    "n",
                    vec![target()],
                    config(),
                    &[scope.interface().clone()],
                    0,
                );
                let won = monitor.is_ok();
                barrier.wait();
                won
            })
        })
        .collect();
    assert_eq!(
        threads
            .into_iter()
            .map(|t| t.join().unwrap())
            .filter(|won| *won)
            .count(),
        1
    );
    std::fs::remove_file(path).unwrap();
}

#[test]
fn interface_change_during_probe_discards_result_and_revokes_session() {
    struct Changes {
        calls: usize,
        interface: InterfaceIpv4,
    }
    impl InterfaceSource for Changes {
        fn interfaces(&mut self) -> Vec<InterfaceIpv4> {
            self.calls += 1;
            if self.calls < 3 {
                vec![self.interface.clone()]
            } else {
                vec![]
            }
        }
    }
    let scope = scope();
    let auth = Authorization::confirm(scope.clone(), vec![ProbeMethod::Icmp], "SI").unwrap();
    let mut store = initialized();
    let mut monitor = Monitor::start(
        &auth,
        &mut store,
        "r",
        "n",
        vec![target()],
        config(),
        &[scope.interface().clone()],
        0,
    )
    .unwrap();
    let mut fake = Fake {
        outcome: ProbeOutcome::NoResponse,
        calls: 0,
    };
    assert!(matches!(
        monitor.cycle(
            &mut fake,
            &mut Changes {
                calls: 0,
                interface: scope.interface().clone()
            },
            &mut Paced(0),
            &AtomicBool::new(false),
            || (UNIX_EPOCH, 0),
            Instant::now() + Duration::from_secs(1)
        ),
        Err(ServiceError::Unauthorized)
    ));
    drop(monitor);
    assert_eq!(fake.calls, 1);
    assert_eq!(store.probe_count().unwrap(), 0);
    assert_eq!(store.run_status("r").unwrap().as_deref(), Some("failed"));
    assert!(matches!(
        Monitor::start(
            &auth,
            &mut store,
            "r2",
            "n",
            vec![target()],
            config(),
            &[scope.interface().clone()],
            0
        ),
        Err(ServiceError::Unauthorized)
    ));
}

#[test]
fn executor_persists_notifies_then_cancels_cleanly() {
    use netscope_application::{
        executor::{self, NotificationSink},
        pacing::SharedPacer,
        service::Notification,
    };
    struct Sink<'a> {
        cancel: &'a AtomicBool,
        delivered: Vec<Notification>,
    }
    impl NotificationSink for Sink<'_> {
        type Error = ();
        fn notify(&mut self, event: &Notification) -> Result<(), ()> {
            self.delivered.push(event.clone());
            self.cancel.store(true, Ordering::SeqCst);
            Ok(())
        }
    }
    let scope = scope();
    let auth = Authorization::confirm(scope.clone(), vec![ProbeMethod::Icmp], "SI").unwrap();
    let mut store = initialized();
    let mut monitor = Monitor::start(
        &auth,
        &mut store,
        "r",
        "n",
        vec![target()],
        config(),
        &[scope.interface().clone()],
        0,
    )
    .unwrap();
    let cancel = AtomicBool::new(false);
    let mut sink = Sink {
        cancel: &cancel,
        delivered: Vec::new(),
    };
    let mut fake = Fake {
        outcome: ProbeOutcome::Response {
            elapsed: Duration::from_millis(4),
        },
        calls: 0,
    };
    executor::run(
        &mut monitor,
        &mut fake,
        &mut Interfaces(vec![scope.interface().clone()]),
        &mut SharedPacer::default(),
        &cancel,
        &mut sink,
    )
    .unwrap();
    assert_eq!(sink.delivered.len(), 1);
    assert_eq!(fake.calls, 1);
    drop(monitor);
    assert_eq!(store.probe_count().unwrap(), 1);
    assert_eq!(store.run_status("r").unwrap().as_deref(), Some("cancelled"));
    assert_eq!(store.state_events("d").unwrap(), vec!["reachable"]);
}

#[test]
fn executor_retries_failed_notification_without_duplicate_event() {
    use netscope_application::{
        executor::{self, NotificationSink},
        pacing::SharedPacer,
        service::Notification,
    };
    struct Sink<'a> {
        cancel: &'a AtomicBool,
        attempts: usize,
    }
    impl NotificationSink for Sink<'_> {
        type Error = ();
        fn notify(&mut self, _: &Notification) -> Result<(), ()> {
            self.attempts += 1;
            if self.attempts == 1 {
                Err(())
            } else {
                self.cancel.store(true, Ordering::SeqCst);
                Ok(())
            }
        }
    }
    let scope = scope();
    let auth = Authorization::confirm(scope.clone(), vec![ProbeMethod::Icmp], "SI").unwrap();
    let mut store = initialized();
    let mut monitor = Monitor::start(
        &auth,
        &mut store,
        "r",
        "n",
        vec![target()],
        config(),
        &[scope.interface().clone()],
        0,
    )
    .unwrap();
    let cancel = AtomicBool::new(false);
    let mut sink = Sink {
        cancel: &cancel,
        attempts: 0,
    };
    let mut fake = Fake {
        outcome: ProbeOutcome::Response {
            elapsed: Duration::from_millis(1),
        },
        calls: 0,
    };
    executor::run(
        &mut monitor,
        &mut fake,
        &mut Interfaces(vec![scope.interface().clone()]),
        &mut SharedPacer::default(),
        &cancel,
        &mut sink,
    )
    .unwrap();
    drop(monitor);
    assert_eq!(sink.attempts, 2);
    assert_eq!(fake.calls, 1);
    assert_eq!(store.state_events("d").unwrap(), vec!["reachable"]);
    assert_eq!(store.run_status("r").unwrap().as_deref(), Some("cancelled"));
}

#[test]
fn executor_delivers_previously_undelivered_alert_after_reopen() {
    use netscope_application::{
        executor::{self, NotificationSink},
        pacing::SharedPacer,
        service::Notification,
    };
    struct Sink<'a> {
        cancel: &'a AtomicBool,
        ids: Vec<i64>,
    }
    impl NotificationSink for Sink<'_> {
        type Error = ();
        fn notify(&mut self, alert: &Notification) -> Result<(), ()> {
            self.ids.push(alert.event_id);
            self.cancel.store(true, Ordering::SeqCst);
            Ok(())
        }
    }
    let path = std::env::temp_dir().join(format!(
        "netscope-delivery-{}-{}.sqlite",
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
        store
            .record_state_change("n", "d", "reachable", 1000)
            .unwrap();
        id = store.pending_alerts("n", 10).unwrap()[0].event_id;
    }
    {
        let mut store = SqliteStore::open(&path).unwrap();
        let scope = scope();
        let auth = Authorization::confirm(scope.clone(), vec![ProbeMethod::Icmp], "SI").unwrap();
        let mut monitor = Monitor::start(
            &auth,
            &mut store,
            "r",
            "n",
            vec![target()],
            config(),
            &[scope.interface().clone()],
            0,
        )
        .unwrap();
        let cancel = AtomicBool::new(false);
        let mut sink = Sink {
            cancel: &cancel,
            ids: vec![],
        };
        let mut fake = Fake {
            outcome: ProbeOutcome::NoResponse,
            calls: 0,
        };
        executor::run(
            &mut monitor,
            &mut fake,
            &mut Interfaces(vec![scope.interface().clone()]),
            &mut SharedPacer::default(),
            &cancel,
            &mut sink,
        )
        .unwrap();
        assert_eq!(sink.ids, vec![id]);
        drop(monitor);
        assert!(store.pending_alerts("n", 10).unwrap().is_empty());
    }
    {
        let store = SqliteStore::open(&path).unwrap();
        assert!(store.pending_alerts("n", 10).unwrap().is_empty());
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn durable_executor_stages_pending_alert_on_shutdown() {
    use netscope_application::{executor, pacing::SharedPacer};
    let scope = scope();
    let auth = Authorization::confirm(scope.clone(), vec![ProbeMethod::Icmp], "SI").unwrap();
    let mut store = initialized();
    store.record_state_change("n", "d", "reachable", 1).unwrap();
    let mut monitor = Monitor::start(
        &auth,
        &mut store,
        "r",
        "n",
        vec![target()],
        config(),
        &[scope.interface().clone()],
        2,
    )
    .unwrap();
    let mut fake = Fake {
        outcome: ProbeOutcome::NoResponse,
        calls: 0,
    };
    executor::run_durable(
        &mut monitor,
        &mut fake,
        &mut Interfaces(vec![scope.interface().clone()]),
        &mut SharedPacer::default(),
        &AtomicBool::new(true),
    )
    .unwrap();
    drop(monitor);
    assert_eq!(fake.calls, 0);
    assert!(store.pending_alerts("n", 10).unwrap().is_empty());
    assert_eq!(store.inbox_alerts("n", 0, 10).unwrap().len(), 1);
}

#[test]
fn simulated_monitor_runs_in_background_and_stops_without_new_probes() {
    use netscope_application::{executor, pacing::SharedPacer};
    use std::sync::{atomic::AtomicUsize, Arc};
    struct Counted(Arc<AtomicUsize>);
    impl BoundedProbe for Counted {
        type Error = ();
        fn is_bound_to(&self, _: &InterfaceIpv4) -> bool {
            true
        }
        fn supports(&self, _: ProbeMethod) -> bool {
            true
        }
        fn probe(
            &mut self,
            target: std::net::Ipv4Addr,
            method: ProbeMethod,
            _: Duration,
            _: &AtomicBool,
        ) -> Result<ProbeResult, ()> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(ProbeResult {
                target,
                method,
                outcome: ProbeOutcome::Response {
                    elapsed: Duration::from_millis(1),
                },
                measured_at: UNIX_EPOCH + Duration::from_secs(1),
            })
        }
    }
    let flag = Arc::new(AtomicBool::new(false));
    let calls = Arc::new(AtomicUsize::new(0));
    let child_flag = flag.clone();
    let child_calls = calls.clone();
    let handle = std::thread::spawn(move || {
        let mut store = initialized();
        let scope = scope();
        let auth = Authorization::confirm(scope.clone(), vec![ProbeMethod::Icmp], "SI").unwrap();
        let mut monitor = Monitor::start(
            &auth,
            &mut store,
            "r",
            "n",
            vec![target()],
            config(),
            &[scope.interface().clone()],
            0,
        )
        .unwrap();
        executor::run_durable(
            &mut monitor,
            &mut Counted(child_calls),
            &mut Interfaces(vec![scope.interface().clone()]),
            &mut SharedPacer::default(),
            &child_flag,
        )
        .unwrap();
        drop(monitor);
        store
    });
    let deadline = Instant::now() + Duration::from_secs(2);
    while calls.load(Ordering::SeqCst) == 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    flag.store(true, Ordering::SeqCst);
    let store = handle.join().unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(store.run_status("r").unwrap().as_deref(), Some("cancelled"));
    assert_eq!(store.probe_count().unwrap(), 1);
    assert_eq!(store.inbox_alerts("n", 0, 10).unwrap().len(), 1);
}

#[test]
fn monitoring_recovery_preserves_metrics_and_acknowledged_alerts() {
    let path = std::env::temp_dir().join(format!(
        "netscope-integral-{}-{}.sqlite",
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
        let scope = scope();
        let auth = Authorization::confirm(scope.clone(), vec![ProbeMethod::Icmp], "SI").unwrap();
        let mut monitor = Monitor::start(
            &auth,
            &mut store,
            "r",
            "n",
            vec![target()],
            config(),
            &[scope.interface().clone()],
            0,
        )
        .unwrap();
        let mut fake = Fake {
            outcome: ProbeOutcome::NoResponse,
            calls: 0,
        };
        let mut interfaces = Interfaces(vec![scope.interface().clone()]);
        let mut pacer = Paced(0);
        let start = Instant::now();
        for i in 0..2 {
            monitor
                .cycle(
                    &mut fake,
                    &mut interfaces,
                    &mut pacer,
                    &AtomicBool::new(false),
                    || (UNIX_EPOCH + Duration::from_secs(10), 10_000),
                    start + Duration::from_secs(31 * i),
                )
                .unwrap();
        }
        fake.outcome = ProbeOutcome::Response {
            elapsed: Duration::from_millis(4),
        };
        monitor
            .cycle(
                &mut fake,
                &mut interfaces,
                &mut pacer,
                &AtomicBool::new(false),
                || (UNIX_EPOCH + Duration::from_secs(10), 10_000),
                start + Duration::from_secs(62),
            )
            .unwrap();
        // Simula la pérdida del proceso antes de cerrar el trabajo.
        drop(monitor);
    }
    {
        let mut store = SqliteStore::open(&path).unwrap();
        assert_eq!(store.recover_interrupted(20_000).unwrap(), 1);
        assert_eq!(store.recover_interrupted(20_001).unwrap(), 0);
        assert_eq!(
            store.run_status("r").unwrap().as_deref(),
            Some("interrupted")
        );
        assert_eq!(store.probe_count().unwrap(), 3);
        let metrics = store.metrics("d", 0, 20_000, ProbeMethod::Icmp).unwrap();
        assert_eq!(metrics.responses, 1);
        assert_eq!(metrics.average_latency, Some(Duration::from_millis(4)));
        assert_eq!(metrics.icmp_loss, Some(2.0 / 3.0));
        assert_eq!(store.sync_inbox("n", 20_000, 10).unwrap(), 2);
        let alerts = store.inbox_alerts("n", 0, 10).unwrap();
        assert_eq!(
            alerts.iter().map(|a| a.kind.as_str()).collect::<Vec<_>>(),
            vec!["no_response", "reachable"]
        );
        event_id = alerts[0].event_id;
        assert!(store
            .acknowledge_inbox_alert("n", event_id, 21_000)
            .unwrap());
    }
    {
        let mut store = SqliteStore::open(&path).unwrap();
        assert_eq!(store.sync_inbox("n", 22_000, 10).unwrap(), 0);
        let alerts = store.inbox_alerts("n", 0, 10).unwrap();
        assert_eq!(alerts.len(), 2);
        assert_eq!(alerts[0].event_id, event_id);
        assert_eq!(alerts[0].read_at_ms, Some(21_000));
        assert_eq!(alerts[1].read_at_ms, None);
        assert_eq!(store.probe_history("d", 0, 20_000, 0, 10).unwrap().len(), 3);
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn consecutive_failures_continue_after_reopening_database() {
    let path = std::env::temp_dir().join(format!(
        "netscope-streak-{}-{}.sqlite",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    for run in 0..2 {
        let mut store = SqliteStore::open(&path).unwrap();
        if run == 0 {
            store.create_network("n", "fixture", "10.0.0.0/24").unwrap();
            store.create_device("d", "n", 0).unwrap();
        }
        let scope = scope();
        let auth = Authorization::confirm(scope.clone(), vec![ProbeMethod::Icmp], "SI").unwrap();
        let mut monitor = Monitor::start(
            &auth,
            &mut store,
            &format!("r{run}"),
            "n",
            vec![target()],
            config(),
            &[scope.interface().clone()],
            0,
        )
        .unwrap();
        let mut fake = Fake {
            outcome: ProbeOutcome::NoResponse,
            calls: 0,
        };
        monitor
            .cycle(
                &mut fake,
                &mut Interfaces(vec![scope.interface().clone()]),
                &mut Paced(0),
                &AtomicBool::new(false),
                || (UNIX_EPOCH + Duration::from_secs(10), 10_000),
                Instant::now() + Duration::from_secs(1),
            )
            .unwrap();
        monitor.finish(RunStatus::Completed, 11_000).unwrap();
        drop(monitor);
        if run == 0 {
            assert_eq!(store.prune_probes(20_000).unwrap(), 1);
        }
        assert_eq!(
            store.state_events("d").unwrap(),
            if run == 0 {
                vec![]
            } else {
                vec!["no_response"]
            }
        );
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
#[ignore = "prueba de carga prolongada del motor"]
fn monitoring_engine_soak() {
    let seconds: u64 = std::env::var("NETSCOPE_SOAK_SECONDS")
        .unwrap_or_else(|_| "120".into())
        .parse()
        .unwrap();
    assert!(
        (1..=600).contains(&seconds),
        "La carga debe durar entre 1 y 600 segundos"
    );
    let path = std::env::temp_dir().join(format!(
        "netscope-engine-soak-{}-{}.sqlite",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let mut store = SqliteStore::open(&path).unwrap();
    store.create_network("n", "fixture", "10.0.0.0/24").unwrap();
    let mut targets = Vec::new();
    for i in 1..=254 {
        let device_id = format!("d{i}");
        store.create_device(&device_id, "n", 0).unwrap();
        targets.push(Target {
            device_id,
            address: [10, 0, 0, i].into(),
            observed: true,
        });
    }
    let scope = scope();
    let auth = Authorization::confirm(scope.clone(), vec![ProbeMethod::Icmp], "SI").unwrap();
    let mut monitor = Monitor::start(
        &auth,
        &mut store,
        "r",
        "n",
        targets,
        config(),
        &[scope.interface().clone()],
        0,
    )
    .unwrap();
    let mut fake = Fake {
        outcome: ProbeOutcome::Response {
            elapsed: Duration::from_millis(4),
        },
        calls: 0,
    };
    let mut interfaces = Interfaces(vec![scope.interface().clone()]);
    let mut pacer = Paced(0);
    let cancel = AtomicBool::new(false);
    let start = Instant::now();
    let mut cycles = 0;
    while start.elapsed() < Duration::from_secs(seconds) {
        let tick = Instant::now();
        let result = monitor
            .cycle(
                &mut fake,
                &mut interfaces,
                &mut pacer,
                &cancel,
                || {
                    let now = std::time::SystemTime::now();
                    (
                        now,
                        now.duration_since(UNIX_EPOCH).unwrap().as_millis() as i64,
                    )
                },
                tick,
            )
            .unwrap();
        assert_eq!(result, 254);
        cycles += 1;
        let output = std::process::Command::new("ps")
            .args(["-o", "rss=", "-p", &std::process::id().to_string()])
            .output()
            .unwrap();
        assert!(output.status.success());
        println!(
            "elapsed={}s cycles={cycles} probes={} rss_kb={}",
            start.elapsed().as_secs(),
            fake.calls,
            String::from_utf8_lossy(&output.stdout).trim()
        );
        std::thread::sleep(
            Duration::from_secs(31)
                .saturating_sub(start.elapsed() - tick.duration_since(start))
                .min(Duration::from_secs(seconds).saturating_sub(start.elapsed())),
        );
    }
    monitor.finish(RunStatus::Completed, 1).unwrap();
    drop(monitor);
    assert_eq!(store.probe_count().unwrap() as usize, fake.calls);
    println!(
        "engine soak completed elapsed={:?} cycles={cycles} probes={}",
        start.elapsed(),
        fake.calls
    );
    drop(store);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn parallel_cycle_bounds_in_flight_work_and_persists_every_result() {
    use std::sync::{atomic::AtomicUsize, Arc};
    #[derive(Clone)]
    struct Parallel {
        live: Arc<AtomicUsize>,
        peak: Arc<AtomicUsize>,
    }
    impl BoundedProbe for Parallel {
        type Error = ();
        fn is_bound_to(&self, _: &InterfaceIpv4) -> bool {
            true
        }
        fn supports(&self, _: ProbeMethod) -> bool {
            true
        }
        fn probe(
            &mut self,
            target: std::net::Ipv4Addr,
            method: ProbeMethod,
            _: Duration,
            _: &AtomicBool,
        ) -> Result<ProbeResult, ()> {
            let live = self.live.fetch_add(1, Ordering::SeqCst) + 1;
            self.peak.fetch_max(live, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(80));
            self.live.fetch_sub(1, Ordering::SeqCst);
            Ok(ProbeResult {
                target,
                method,
                outcome: ProbeOutcome::Response {
                    elapsed: Duration::from_millis(5),
                },
                measured_at: UNIX_EPOCH + Duration::from_secs(10),
            })
        }
    }
    let mut store = SqliteStore::in_memory().unwrap();
    store.create_network("n", "fixture", "10.0.0.0/24").unwrap();
    let mut targets = Vec::new();
    for i in 2..=5 {
        let id = format!("d{i}");
        store.create_device(&id, "n", 0).unwrap();
        targets.push(Target {
            device_id: id,
            address: [10, 0, 0, i].into(),
            observed: true,
        });
    }
    let scoped = scope();
    let interface = scoped.interface().clone();
    let auth = Authorization::confirm(scoped, vec![ProbeMethod::Icmp], "SI").unwrap();
    let mut monitor = Monitor::start(
        &auth,
        &mut store,
        "run",
        "n",
        targets,
        config(),
        std::slice::from_ref(&interface),
        0,
    )
    .unwrap();
    let peak = Arc::new(AtomicUsize::new(0));
    let adapter = Parallel {
        live: Arc::new(AtomicUsize::new(0)),
        peak: peak.clone(),
    };
    let mut pacer = Paced(0);
    let count = monitor
        .cycle_parallel(
            &adapter,
            &mut Interfaces(vec![interface]),
            &mut pacer,
            &AtomicBool::new(false),
            || (UNIX_EPOCH + Duration::from_secs(10), 10_000),
            Instant::now(),
            2,
        )
        .unwrap();
    assert_eq!(count, 4);
    assert_eq!(peak.load(Ordering::SeqCst), 2);
    assert_eq!(pacer.0, 4);
    monitor.finish(RunStatus::Completed, 11_000).unwrap();
    assert_eq!(store.probe_count().unwrap(), 4);
}

#[test]
fn parallel_cycle_discards_results_on_cancel_or_interface_change() {
    use std::sync::Arc;
    #[derive(Clone)]
    struct Effect {
        changed: Arc<AtomicBool>,
        cancel: bool,
    }
    impl BoundedProbe for Effect {
        type Error = ();
        fn is_bound_to(&self, _: &InterfaceIpv4) -> bool {
            true
        }
        fn supports(&self, _: ProbeMethod) -> bool {
            true
        }
        fn probe(
            &mut self,
            target: std::net::Ipv4Addr,
            method: ProbeMethod,
            _: Duration,
            cancelled: &AtomicBool,
        ) -> Result<ProbeResult, ()> {
            if self.cancel {
                cancelled.store(true, Ordering::SeqCst);
            } else {
                self.changed.store(true, Ordering::SeqCst);
            }
            Ok(ProbeResult {
                target,
                method,
                outcome: ProbeOutcome::Response {
                    elapsed: Duration::from_millis(1),
                },
                measured_at: UNIX_EPOCH + Duration::from_secs(10),
            })
        }
    }
    struct Changing {
        interface: InterfaceIpv4,
        changed: Arc<AtomicBool>,
    }
    impl InterfaceSource for Changing {
        fn interfaces(&mut self) -> Vec<InterfaceIpv4> {
            if self.changed.load(Ordering::SeqCst) {
                vec![]
            } else {
                vec![self.interface.clone()]
            }
        }
    }
    for cancel in [true, false] {
        let mut store = initialized();
        let scoped = scope();
        let interface = scoped.interface().clone();
        let auth = Authorization::confirm(scoped, vec![ProbeMethod::Icmp], "SI").unwrap();
        let mut monitor = Monitor::start(
            &auth,
            &mut store,
            "run",
            "n",
            vec![target()],
            config(),
            std::slice::from_ref(&interface),
            0,
        )
        .unwrap();
        let changed = Arc::new(AtomicBool::new(false));
        let flag = AtomicBool::new(false);
        let result = monitor.cycle_parallel(
            &Effect {
                changed: changed.clone(),
                cancel,
            },
            &mut Changing { interface, changed },
            &mut Paced(0),
            &flag,
            || (UNIX_EPOCH + Duration::from_secs(10), 10_000),
            Instant::now(),
            2,
        );
        if cancel {
            assert_eq!(result, Ok(0));
        } else {
            assert_eq!(result, Err(ServiceError::Unauthorized));
        }
        assert!(monitor.is_finished());
        assert_eq!(store.probe_count().unwrap(), 0);
    }
}
