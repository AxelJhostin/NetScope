//! Lectura pasiva de la tabla ARP de macOS.
//!
//! Una entrada almacenada es una observación histórica y no prueba que el
//! dispositivo esté disponible en este momento.
use std::net::Ipv4Addr;
use std::time::SystemTime;

use netscope_application::NetworkAdapter;
use netscope_domain::{InterfaceIpv4, NetworkScope, Observation, ObservationSource};

/// Extrae direcciones IPv4 y máscaras contiguas de la salida de ifconfig -a.
pub fn parse_interfaces(output: &str) -> Vec<InterfaceIpv4> {
    let mut result = Vec::new();
    let mut current: Option<&str> = None;
    for line in output.lines() {
        if !line.starts_with(char::is_whitespace) {
            current = line.split_once(':').and_then(|(name, details)| {
                let flags = details.split_once('<')?.1.split_once('>')?.0;
                flags.split(',').any(|flag| flag == "UP").then_some(name)
            });
            continue;
        }
        let parts: Vec<_> = line.split_whitespace().collect();
        if parts.first() != Some(&"inet") {
            continue;
        }
        let Some(id) = current else { continue };
        let Some(address) = parts.get(1).and_then(|value| value.parse().ok()) else {
            continue;
        };
        let Some(mask_text) = parts
            .windows(2)
            .find(|pair| pair[0] == "netmask")
            .map(|pair| pair[1])
        else {
            continue;
        };
        let Some(mask) = mask_text
            .strip_prefix("0x")
            .and_then(|value| u32::from_str_radix(value, 16).ok())
        else {
            continue;
        };
        let prefix = mask.leading_ones() as u8;
        let expected = if prefix == 0 {
            0
        } else {
            u32::MAX << (32 - prefix)
        };
        if mask == expected {
            result.push(InterfaceIpv4 {
                id: id.to_owned(),
                address,
                prefix,
            });
        }
    }
    result
}

#[cfg(target_os = "macos")]
pub fn read_interfaces() -> Result<Vec<InterfaceIpv4>, ArpError> {
    let output = run_system_command("/sbin/ifconfig", &["-a"])?;
    if !output.status.success() {
        return Err(ArpError::Unavailable);
    }
    let text = std::str::from_utf8(&output.stdout).map_err(|_| ArpError::InvalidOutput)?;
    Ok(parse_interfaces(text))
}

#[derive(Debug, PartialEq, Eq)]
pub enum ArpError {
    Unavailable,
    PermissionDenied,
    InvalidOutput,
}

/// Instantánea inmutable de una lectura pasiva, filtrada otra vez al consumirla.
pub struct MacOsNeighbors {
    interface_id: String,
    observations: Vec<Observation>,
}

impl MacOsNeighbors {
    pub fn from_output(output: &str, scope: &NetworkScope, observed_at: SystemTime) -> Self {
        Self {
            interface_id: scope.interface().id.clone(),
            observations: parse_arp(output, scope, observed_at),
        }
    }

    #[cfg(target_os = "macos")]
    pub fn read(scope: &NetworkScope, observed_at: SystemTime) -> Result<Self, ArpError> {
        Ok(Self {
            interface_id: scope.interface().id.clone(),
            observations: read_neighbors(scope, observed_at)?,
        })
    }
}

impl NetworkAdapter for MacOsNeighbors {
    fn observations(&self, scope: &NetworkScope) -> Vec<Observation> {
        if self.interface_id != scope.interface().id {
            return Vec::new();
        }
        self.observations
            .iter()
            .filter(|item| scope.contains_target(item.ip))
            .cloned()
            .collect()
    }
}

/// Interpreta la salida numérica de `arp -an` y filtra por interfaz y alcance.
pub fn parse_arp(output: &str, scope: &NetworkScope, observed_at: SystemTime) -> Vec<Observation> {
    output
        .lines()
        .filter_map(|line| {
            let parts: Vec<_> = line.split_whitespace().collect();
            if parts.len() < 7
                || parts[0] != "?"
                || parts[2] != "at"
                || parts[4] != "on"
                || parts[5] != scope.interface().id
            {
                return None;
            }
            let ip: Ipv4Addr = parts[1]
                .strip_prefix('(')?
                .strip_suffix(')')?
                .parse()
                .ok()?;
            if !scope.contains_target(ip) {
                return None;
            }
            let mut mac = [0u8; 6];
            let octets: Vec<_> = parts[3].split(':').collect();
            if octets.len() != 6 {
                return None;
            }
            for (destination, octet) in mac.iter_mut().zip(octets) {
                if octet.is_empty() || octet.len() > 2 {
                    return None;
                }
                *destination = u8::from_str_radix(octet, 16).ok()?;
            }
            Some(Observation {
                ip,
                mac: Some(mac),
                hostname: None,
                source: ObservationSource::NeighborTable,
                observed_at,
            })
        })
        .collect()
}

/// Lee la caché local sin resolver nombres ni emitir sondeos.
#[cfg(target_os = "macos")]
pub fn read_neighbors(
    scope: &NetworkScope,
    observed_at: SystemTime,
) -> Result<Vec<Observation>, ArpError> {
    let output = run_system_command("/usr/sbin/arp", &["-an"])?;
    if !output.status.success() {
        return Err(ArpError::Unavailable);
    }
    let text = std::str::from_utf8(&output.stdout).map_err(|_| ArpError::InvalidOutput)?;
    Ok(parse_arp(text, scope, observed_at))
}

#[cfg(target_os = "macos")]
fn run_system_command(path: &str, args: &[&str]) -> Result<std::process::Output, ArpError> {
    use std::{
        process::{Command, Stdio},
        time::{Duration, Instant},
    };
    let mut child = Command::new(path)
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| match error.kind() {
            std::io::ErrorKind::PermissionDenied => ArpError::PermissionDenied,
            _ => ArpError::Unavailable,
        })?;
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return child.wait_with_output().map_err(|_| ArpError::Unavailable),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(ArpError::Unavailable);
            }
        }
    }
}

/// Un fallo al leer interfaces invalida la sesión por precaución.
#[cfg(target_os = "macos")]
pub struct MacOsInterfaces;
#[cfg(target_os = "macos")]
impl netscope_application::service::InterfaceSource for MacOsInterfaces {
    fn interfaces(&mut self) -> Vec<netscope_domain::InterfaceIpv4> {
        read_interfaces().unwrap_or_default()
    }
}
