use netscope_application::{pacing::SharedPacer, service::Pacer};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Barrier,
};
use std::time::{Duration, Instant};

#[test]
fn initial_delay_applies_before_first_permit() {
    let start = Instant::now();
    let mut pacer = SharedPacer::with_initial_delay(Duration::from_millis(80)).unwrap();
    assert!(pacer.wait(Duration::from_millis(80), &AtomicBool::new(false)));
    assert!(start.elapsed() >= Duration::from_millis(75));
}

#[test]
fn clones_share_rate_and_waits_can_be_cancelled() {
    let pacer = SharedPacer::default();
    let barrier = Arc::new(Barrier::new(2));
    let handles: Vec<_> = (0..2)
        .map(|_| {
            let mut pacer = pacer.clone();
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                barrier.wait();
                assert!(pacer.wait(Duration::from_millis(80), &AtomicBool::new(false)));
                Instant::now()
            })
        })
        .collect();
    let times: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    assert!(
        times[0]
            .max(times[1])
            .duration_since(times[0].min(times[1]))
            >= Duration::from_millis(65)
    );
    let cancel = AtomicBool::new(true);
    let mut pacer = pacer;
    assert!(!pacer.wait(Duration::from_millis(80), &cancel));
    assert!(cancel.load(Ordering::SeqCst));
}

#[test]
fn process_lease_excludes_other_processes_and_releases() {
    use netscope_application::pacing::ProcessLease;
    if let Some(path) = std::env::var_os("NETSCOPE_LEASE_TEST_PATH") {
        let allowed = std::env::var_os("NETSCOPE_LEASE_EXPECT_FREE").is_some();
        assert_eq!(
            ProcessLease::acquire(std::path::Path::new(&path)).is_ok(),
            allowed
        );
        return;
    }
    let path = std::env::temp_dir().join(format!(
        "netscope-rate-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let lease = ProcessLease::acquire(&path).unwrap();
    let run_child = |free: bool| {
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        command
            .args([
                "--exact",
                "process_lease_excludes_other_processes_and_releases",
            ])
            .env("NETSCOPE_LEASE_TEST_PATH", &path);
        if free {
            command.env("NETSCOPE_LEASE_EXPECT_FREE", "1");
        }
        assert!(command.status().unwrap().success());
    };
    run_child(false);
    drop(lease);
    run_child(true);
    std::fs::remove_file(path).unwrap();
}
