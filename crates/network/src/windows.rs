//! Inventario de interfaz y sondeo TCP vinculados en Windows.
use netscope_application::service::{BoundedProbe, InterfaceSource};
use netscope_domain::{InterfaceIpv4, ProbeMethod, ProbeOutcome, ProbeResult};
use network_interface::{Addr, NetworkInterface, NetworkInterfaceConfig};
use socket2::{Domain, Protocol, Socket, Type};
use std::{
    io,
    net::{Ipv4Addr, SocketAddrV4},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant, SystemTime},
};

fn prefix(mask: Ipv4Addr) -> Option<u8> {
    let mask = u32::from(mask);
    let prefix = mask.leading_ones() as u8;
    let expected = if prefix == 0 {
        0
    } else {
        u32::MAX << (32 - prefix)
    };
    (mask == expected).then_some(prefix)
}
/// La interfaz se revalida por nombre, IPv4, prefijo y estado antes de cada operación.
pub fn read_interfaces() -> io::Result<Vec<InterfaceIpv4>> {
    let mut result = Vec::new();
    for interface in NetworkInterface::show().map_err(io::Error::other)? {
        if !netscope_windows_bridge::interface_is_up(interface.index).unwrap_or(false) {
            continue;
        }
        for address in interface.addr {
            if let Addr::V4(v4) = address {
                if let Some(prefix) = v4.netmask.and_then(prefix) {
                    result.push(InterfaceIpv4 {
                        id: interface.name.clone(),
                        address: v4.ip,
                        prefix,
                    });
                }
            }
        }
    }
    Ok(result)
}
fn interface_index(selected: &InterfaceIpv4) -> io::Result<u32> {
    let mut indices = Vec::new();
    for interface in NetworkInterface::show().map_err(io::Error::other)? {
        if interface.name != selected.id
            || !netscope_windows_bridge::interface_is_up(interface.index).unwrap_or(false)
        {
            continue;
        }
        if interface.addr.iter().any(|a| matches!(a,Addr::V4(v4) if v4.ip == selected.address && v4.netmask.and_then(prefix) == Some(selected.prefix))) { indices.push(interface.index); }
    }
    if indices.len() != 1 {
        return Err(io::ErrorKind::NotFound.into());
    }
    Ok(indices[0])
}
pub struct WindowsInterfaces;
impl InterfaceSource for WindowsInterfaces {
    fn interfaces(&mut self) -> Vec<InterfaceIpv4> {
        read_interfaces().unwrap_or_default()
    }
}
/// Windows ofrece TCP por ahora; ICMP se rechaza en vez de cambiar de método.
#[derive(Clone)]
pub struct WindowsTcpProbe {
    interface: InterfaceIpv4,
}
impl WindowsTcpProbe {
    pub fn new(interface: InterfaceIpv4) -> Self {
        Self { interface }
    }
    fn connect(
        &self,
        target: Ipv4Addr,
        port: u16,
        timeout: Duration,
        cancelled: &AtomicBool,
    ) -> io::Result<ProbeOutcome> {
        if cancelled.load(Ordering::SeqCst) {
            return Ok(ProbeOutcome::Cancelled);
        }
        if timeout.is_zero() {
            return Ok(ProbeOutcome::LocalError);
        }
        let start = Instant::now();
        let deadline = start
            .checked_add(timeout)
            .ok_or(io::ErrorKind::InvalidInput)?;
        let index = interface_index(&self.interface)?;
        let socket = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP))?;
        netscope_windows_bridge::bind_unicast_interface(&socket, index)?;
        socket.bind(&SocketAddrV4::new(self.interface.address, 0).into())?;
        socket.set_nonblocking(true)?;
        if cancelled.load(Ordering::SeqCst) {
            return Ok(ProbeOutcome::Cancelled);
        }
        if Instant::now() >= deadline {
            return Ok(ProbeOutcome::LocalError);
        }
        match socket.connect(&SocketAddrV4::new(target, port).into()) {
            Ok(()) => {
                return Ok(ProbeOutcome::Response {
                    elapsed: start.elapsed(),
                })
            }
            Err(e)
                if e.kind() == io::ErrorKind::WouldBlock
                    || matches!(e.raw_os_error(), Some(10035..=10037)) => {}
            Err(e) => return Ok(classify(e)),
        }
        loop {
            if cancelled.load(Ordering::SeqCst) {
                return Ok(ProbeOutcome::Cancelled);
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Ok(ProbeOutcome::NoResponse);
            }
            if !netscope_windows_bridge::wait_writable(
                &socket,
                remaining.as_millis().clamp(1, 20) as u16,
            )? {
                continue;
            }
            if cancelled.load(Ordering::SeqCst) {
                return Ok(ProbeOutcome::Cancelled);
            }
            if Instant::now() >= deadline {
                return Ok(ProbeOutcome::NoResponse);
            }
            return match socket.take_error()? {
                Some(error) => Ok(classify(error)),
                None => match socket.peer_addr() {
                    Ok(_) => Ok(ProbeOutcome::Response {
                        elapsed: start.elapsed(),
                    }),
                    Err(error) => Ok(classify(error)),
                },
            };
        }
    }
}
fn classify(error: io::Error) -> ProbeOutcome {
    if error.kind() == io::ErrorKind::TimedOut {
        ProbeOutcome::NoResponse
    } else {
        ProbeOutcome::LocalError
    }
}
impl BoundedProbe for WindowsTcpProbe {
    type Error = io::Error;
    fn is_bound_to(&self, interface: &InterfaceIpv4) -> bool {
        &self.interface == interface
    }
    fn supports(&self, method: ProbeMethod) -> bool {
        matches!(method, ProbeMethod::Tcp(_))
    }
    fn probe(
        &mut self,
        target: Ipv4Addr,
        method: ProbeMethod,
        timeout: Duration,
        cancelled: &AtomicBool,
    ) -> io::Result<ProbeResult> {
        let port = match method {
            ProbeMethod::Tcp(port) => port.get(),
            ProbeMethod::Icmp => return Err(io::ErrorKind::Unsupported.into()),
        };
        let measured_at = SystemTime::now();
        let outcome = self
            .connect(target, port, timeout, cancelled)
            .unwrap_or(ProbeOutcome::LocalError);
        Ok(ProbeResult {
            target,
            method,
            outcome,
            measured_at,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prefix_validation_and_unsupported_method() {
        assert_eq!(prefix(Ipv4Addr::new(255, 255, 255, 0)), Some(24));
        assert_eq!(prefix(Ipv4Addr::new(255, 0, 255, 0)), None);
        let mut probe = WindowsTcpProbe::new(InterfaceIpv4 {
            id: "fixture".into(),
            address: Ipv4Addr::LOCALHOST,
            prefix: 8,
        });
        assert!(!probe.supports(ProbeMethod::Icmp));
        assert!(probe
            .probe(
                Ipv4Addr::LOCALHOST,
                ProbeMethod::Icmp,
                Duration::from_secs(1),
                &AtomicBool::new(false)
            )
            .is_err());
    }
    #[test]
    fn loopback_tcp_uses_interface_and_honors_cancellation() {
        use std::{net::TcpListener, num::NonZeroU16};
        let interfaces = read_interfaces().unwrap();
        let loopback = interfaces
            .into_iter()
            .find(|item| item.address == Ipv4Addr::LOCALHOST)
            .expect("IPv4 loopback disponible");
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = NonZeroU16::new(listener.local_addr().unwrap().port()).unwrap();
        let mut probe = WindowsTcpProbe::new(loopback.clone());
        let cancel = AtomicBool::new(false);
        assert!(probe.is_bound_to(&loopback));
        let result = probe
            .probe(
                Ipv4Addr::LOCALHOST,
                ProbeMethod::Tcp(port),
                Duration::from_secs(2),
                &cancel,
            )
            .unwrap();
        assert!(
            matches!(result.outcome, ProbeOutcome::Response { .. }),
            "{:?}",
            result.outcome
        );
        cancel.store(true, Ordering::SeqCst);
        assert_eq!(
            probe
                .probe(
                    Ipv4Addr::LOCALHOST,
                    ProbeMethod::Tcp(port),
                    Duration::from_secs(2),
                    &cancel
                )
                .unwrap()
                .outcome,
            ProbeOutcome::Cancelled
        );
    }
}
