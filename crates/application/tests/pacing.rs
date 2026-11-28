use netscope_application::{pacing::SharedPacer, service::Pacer};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Barrier,
};
use std::time::{Duration, Instant};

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
