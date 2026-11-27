#![forbid(unsafe_code)]

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use netscope_application::discovery::discover;
use netscope_application::Clock;
use netscope_domain::{InterfaceIpv4, NetworkScope};
use netscope_network::{FakeNetworkAdapter, FixtureNeighbor};

struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> SystemTime {
        SystemTime::now()
    }
}

fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        if args.len() == 4 && args[0] == "macos" {
            if let Err(error) = run_macos(&args[1], &args[2], &args[3]) {
                eprintln!("{error}");
                std::process::exit(1);
            }
            return;
        }
        eprintln!("Uso: netscope-cli [macos INTERFAZ IPV4_INTERFAZ CIDR]");
        std::process::exit(2);
    }
    println!("Descubrimiento simulado. Pulse Enter para cancelar.");
    let scope = NetworkScope::validate(
        "192.168.1.0/29",
        InterfaceIpv4 {
            id: "fixture".into(),
            address: [192, 168, 1, 1].into(),
            prefix: 24,
        },
    )
    .expect("fixture de alcance válido");
    let adapter = FakeNetworkAdapter::new(
        SystemClock,
        vec![
            FixtureNeighbor {
                ip: [192, 168, 1, 2].into(),
                mac: None,
                hostname: Some("fixture-a".into()),
            },
            FixtureNeighbor {
                ip: [192, 168, 1, 4].into(),
                mac: None,
                hostname: None,
            },
        ],
    );
    let cancelled = Arc::new(AtomicBool::new(false));
    let input_cancelled = Arc::clone(&cancelled);
    thread::spawn(move || {
        let mut line = String::new();
        if io::stdin()
            .read_line(&mut line)
            .is_ok_and(|length| length > 0)
        {
            input_cancelled.store(true, Ordering::SeqCst);
        }
    });
    let result = discover(&adapter, &scope, 10, &cancelled, |duration, flag| {
        let deadline = Instant::now() + duration;
        while !flag.load(Ordering::SeqCst) && Instant::now() < deadline {
            thread::sleep(
                deadline
                    .saturating_duration_since(Instant::now())
                    .min(Duration::from_millis(10)),
            );
        }
    })
    .expect("tasa válida");
    for observation in result.observations {
        println!("{} {:?}", observation.ip, observation.hostname);
    }
    println!(
        "{}",
        if result.cancelled {
            "Cancelado"
        } else {
            "Finalizado"
        }
    );
}

#[cfg(not(target_os = "macos"))]
fn run_macos(_: &str, _: &str, _: &str) -> Result<(), String> {
    Err("El adaptador macOS requiere macOS".into())
}

#[cfg(target_os = "macos")]
fn run_macos(interface: &str, address: &str, cidr: &str) -> Result<(), String> {
    use netscope_cli::{select_scope, PassiveSession};
    use netscope_network::macos::{read_interfaces, MacOsNeighbors};

    let interfaces =
        read_interfaces().map_err(|error| format!("No se pudieron leer interfaces: {error:?}"))?;
    let scope = select_scope(&interfaces, interface, address, cidr)?;
    println!(
        "Lectura pasiva de ARP. Interfaz {} IPv4 {}/{}; alcance {}/{}.",
        scope.interface().id,
        scope.interface().address,
        scope.interface().prefix,
        scope.network(),
        scope.prefix()
    );
    println!("Escriba SI para autorizar esta sesión:");
    let mut response = String::new();
    io::stdin()
        .read_line(&mut response)
        .map_err(|error| error.to_string())?;
    let session = PassiveSession::confirm(scope, &response).ok_or("Sesión no autorizada")?;
    let current = read_interfaces().map_err(|error| format!("Error de interfaz: {error:?}"))?;
    if !session.interface_is_current(&current) {
        return Err("La interfaz cambió. Repita la autorización.".into());
    }
    let adapter = MacOsNeighbors::read(session.scope(), SystemTime::now())
        .map_err(|error| format!("No se pudo leer ARP: {error:?}"))?;
    let current = read_interfaces().map_err(|error| format!("Error de interfaz: {error:?}"))?;
    if !session.interface_is_current(&current) {
        return Err("La interfaz cambió durante la lectura. Se descartaron los resultados.".into());
    }
    println!("Pulse Enter para cancelar.");
    let cancelled = Arc::new(AtomicBool::new(false));
    let input_cancelled = Arc::clone(&cancelled);
    thread::spawn(move || {
        let mut line = String::new();
        if io::stdin()
            .read_line(&mut line)
            .is_ok_and(|length| length > 0)
        {
            input_cancelled.store(true, Ordering::SeqCst);
        }
    });
    let result = discover(
        &adapter,
        session.scope(),
        10,
        &cancelled,
        |duration, flag| {
            let deadline = Instant::now() + duration;
            while !flag.load(Ordering::SeqCst) && Instant::now() < deadline {
                thread::sleep(
                    deadline
                        .saturating_duration_since(Instant::now())
                        .min(Duration::from_millis(10)),
                );
            }
        },
    )
    .map_err(|error| format!("Error de descubrimiento: {error:?}"))?;
    let current = read_interfaces().map_err(|error| format!("Error de interfaz: {error:?}"))?;
    if !session.interface_is_current(&current) {
        return Err("La interfaz cambió durante el trabajo. Se descartaron los resultados.".into());
    }
    for observation in result.observations {
        println!("{} {:?}", observation.ip, observation.mac);
    }
    println!(
        "{}. Las entradas ARP pueden ser antiguas.",
        if result.cancelled {
            "Cancelado"
        } else {
            "Lectura finalizada"
        }
    );
    Ok(())
}
