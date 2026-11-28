//! Medición manual reproducible; no genera tráfico de red.
use netscope_storage::SqliteStore;
use rusqlite::{params, Connection};
use std::time::{Instant, UNIX_EPOCH};

#[test]
#[ignore = "medición de volumen, ejecutar explícitamente en release"]
fn inventory_with_256_devices_and_100000_probes() {
    let path = std::env::temp_dir().join(format!(
        "netscope-volume-{}-{}.sqlite",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let store = SqliteStore::open(&path).unwrap();
    store.create_network("n", "fixture", "10.0.0.0/24").unwrap();
    store.start_run("r", "n", "monitoring", 0).unwrap();
    let mut db = Connection::open(&path).unwrap();
    let tx = db.transaction().unwrap();
    for i in 0..256 {
        let device = format!("d{i}");
        tx.execute(
            "INSERT INTO devices(id,network_id,first_seen,last_seen) VALUES (?1,'n',0,0)",
            [&device],
        )
        .unwrap();
        tx.execute(
            "INSERT INTO manual_targets(device_id,network_id,ip,created_at) VALUES (?1,'n',?2,0)",
            params![device, format!("10.0.0.{i}")],
        )
        .unwrap();
    }
    {
        let mut stmt = tx.prepare("INSERT INTO probes(run_id,device_id,target_ip,method,port,outcome,elapsed_ns,measured_at) VALUES ('r',?1,?2,'icmp',NULL,'response',1000000,?3)").unwrap();
        for i in 0..100_000 {
            stmt.execute(params![
                format!("d{}", i % 256),
                format!("10.0.0.{}", i % 256),
                i
            ])
            .unwrap();
        }
    }
    tx.commit().unwrap();
    assert_eq!(store.probe_count().unwrap(), 100_000);
    for _ in 0..10 {
        assert_eq!(store.observed_devices("n").unwrap().len(), 256);
    }
    let mut times = Vec::new();
    for _ in 0..100 {
        let start = Instant::now();
        assert_eq!(store.observed_devices("n").unwrap().len(), 256);
        times.push(start.elapsed());
    }
    times.sort_unstable();
    println!(
        "inventory: 256 devices, 100000 probes, 100 samples, p50={:?}, p95={:?}, max={:?}",
        times[49], times[94], times[99]
    );
    if let Ok(seconds) = std::env::var("NETSCOPE_SOAK_SECONDS") {
        let seconds: u64 = seconds.parse().unwrap();
        assert!(
            (1..=600).contains(&seconds),
            "La carga debe durar entre 1 y 600 segundos"
        );
        let start = Instant::now();
        let mut cycles = 0u64;
        while start.elapsed() < std::time::Duration::from_secs(seconds) {
            let tx = db.transaction().unwrap();
            {
                let mut stmt = tx.prepare("INSERT INTO probes(run_id,device_id,target_ip,method,port,outcome,elapsed_ns,measured_at) VALUES ('r',?1,?2,'icmp',NULL,'response',1000000,?3)").unwrap();
                for i in 0..256 {
                    stmt.execute(params![
                        format!("d{i}"),
                        format!("10.0.0.{i}"),
                        (cycles * 256 + i + 100_000) as i64
                    ])
                    .unwrap();
                }
            }
            tx.commit().unwrap();
            assert_eq!(store.observed_devices("n").unwrap().len(), 256);
            store
                .metrics("d0", 0, i64::MAX, netscope_domain::ProbeMethod::Icmp)
                .unwrap();
            cycles += 1;
            if cycles.is_multiple_of(60) {
                let output = std::process::Command::new("ps")
                    .args(["-o", "rss=", "-p", &std::process::id().to_string()])
                    .output()
                    .unwrap();
                println!(
                    "elapsed={:.0}s cycles={cycles} rss_kb={}",
                    start.elapsed().as_secs_f64(),
                    String::from_utf8_lossy(&output.stdout).trim()
                );
            }
            let target = std::time::Duration::from_secs(cycles);
            std::thread::sleep(target.saturating_sub(start.elapsed()));
        }
        println!(
            "soak completed: elapsed={:?} cycles={cycles}",
            start.elapsed()
        );
    }
    drop(db);
    drop(store);
    std::fs::remove_file(path).unwrap();
}
