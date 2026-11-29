//! TCP en macOS: IP_BOUND_IF y dirección de origen confirmada, sin shell.
use netscope_application::service::BoundedProbe;
use netscope_domain::{InterfaceIpv4, ProbeMethod, ProbeOutcome, ProbeResult};
use nix::poll::{poll, PollFd, PollFlags};
use socket2::{Domain, Protocol, Socket, Type};
use std::io;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::num::NonZeroU32;
use std::os::fd::{AsFd, BorrowedFd};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

#[derive(Clone)]
pub struct MacOsTcpProbe {
    interface: InterfaceIpv4,
}
impl MacOsTcpProbe {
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
        let started = Instant::now();
        let deadline = started
            .checked_add(timeout)
            .ok_or(io::ErrorKind::InvalidInput)?;
        let index =
            nix::net::if_::if_nametoindex(self.interface.id.as_str()).map_err(io::Error::other)?;
        let index = NonZeroU32::new(index).ok_or(io::ErrorKind::NotFound)?;
        let socket = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP))?;
        socket.bind_device_by_index_v4(Some(index))?;
        if socket.device_index_v4()? != Some(index) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        socket.bind(&SocketAddrV4::new(self.interface.address, 0).into())?;
        socket.set_nonblocking(true)?;
        if cancelled.load(Ordering::SeqCst) {
            return Ok(ProbeOutcome::Cancelled);
        }
        if Instant::now() >= deadline {
            return Ok(ProbeOutcome::NoResponse);
        }
        match socket.connect(&SocketAddrV4::new(target, port).into()) {
            Ok(()) => {
                return Ok(ProbeOutcome::Response {
                    elapsed: started.elapsed(),
                })
            }
            Err(e)
                if e.raw_os_error() == Some(nix::errno::Errno::EINPROGRESS as i32)
                    || e.kind() == io::ErrorKind::WouldBlock => {}
            Err(e) => return Ok(classify(e)),
        }
        match wait_fd(socket.as_fd(), PollFlags::POLLOUT, deadline, cancelled)? {
            Wait::Cancelled => Ok(ProbeOutcome::Cancelled),
            Wait::Timeout => Ok(ProbeOutcome::NoResponse),
            Wait::Ready if cancelled.load(Ordering::SeqCst) => Ok(ProbeOutcome::Cancelled),
            Wait::Ready if Instant::now() >= deadline => Ok(ProbeOutcome::NoResponse),
            Wait::Ready => match socket.take_error()? {
                Some(error) => Ok(classify(error)),
                None => match socket.peer_addr() {
                    Ok(_) => Ok(ProbeOutcome::Response {
                        elapsed: started.elapsed(),
                    }),
                    Err(error) => Ok(classify(error)),
                },
            },
        }
    }
}
fn classify(error: io::Error) -> ProbeOutcome {
    // Refusal and local/routing errors do not prove a timeout or availability.
    if error.kind() == io::ErrorKind::TimedOut {
        ProbeOutcome::NoResponse
    } else {
        ProbeOutcome::LocalError
    }
}
#[derive(Debug, PartialEq, Eq)]
enum Wait {
    Ready,
    Timeout,
    Cancelled,
}
fn wait_fd(
    fd: BorrowedFd<'_>,
    flags: PollFlags,
    deadline: Instant,
    cancelled: &AtomicBool,
) -> io::Result<Wait> {
    loop {
        if cancelled.load(Ordering::SeqCst) {
            return Ok(Wait::Cancelled);
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Ok(Wait::Timeout);
        }
        let ms = remaining.as_millis().clamp(1, 20) as u16;
        let mut fds = [PollFd::new(fd, flags)];
        match poll(&mut fds, ms) {
            Ok(0) => {}
            Ok(_) => return Ok(Wait::Ready),
            Err(nix::errno::Errno::EINTR) => {}
            Err(error) => return Err(io::Error::other(error)),
        }
    }
}
impl BoundedProbe for MacOsTcpProbe {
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
    use std::os::unix::net::UnixStream;
    #[test]
    fn waiting_has_deadline_and_reacts_to_cancellation() {
        let (stream, _peer) = UnixStream::pair().unwrap();
        let cancel = AtomicBool::new(false);
        assert_eq!(
            wait_fd(
                stream.as_fd(),
                PollFlags::POLLIN,
                Instant::now() + Duration::from_millis(40),
                &cancel
            )
            .unwrap(),
            Wait::Timeout
        );
        std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(Duration::from_millis(30));
                cancel.store(true, Ordering::SeqCst);
            });
            let start = Instant::now();
            assert_eq!(
                wait_fd(
                    stream.as_fd(),
                    PollFlags::POLLIN,
                    start + Duration::from_secs(2),
                    &cancel
                )
                .unwrap(),
                Wait::Cancelled
            );
            assert!(start.elapsed() < Duration::from_secs(1));
        });
    }
}

#[cfg(test)]
mod loopback_tests {
    use super::*;
    use std::net::TcpListener;
    use std::num::NonZeroU16;
    #[test]
    fn tcp_uses_loopback_interface_and_respects_cancel() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = NonZeroU16::new(listener.local_addr().unwrap().port()).unwrap();
        let interface = InterfaceIpv4 {
            id: "lo0".into(),
            address: Ipv4Addr::LOCALHOST,
            prefix: 8,
        };
        let mut adapter = MacOsTcpProbe::new(interface.clone());
        assert!(adapter.is_bound_to(&interface));
        let mut different = interface;
        different.id = "wrong-interface".into();
        assert!(!adapter.is_bound_to(&different));
        let cancelled = AtomicBool::new(false);
        let result = adapter
            .probe(
                Ipv4Addr::LOCALHOST,
                ProbeMethod::Tcp(port),
                Duration::from_secs(1),
                &cancelled,
            )
            .unwrap();
        assert!(
            matches!(result.outcome, ProbeOutcome::Response { .. }),
            "{:?}",
            result.outcome
        );
        let (_socket, peer) = listener.accept().unwrap();
        assert!(peer.ip().is_loopback());
        cancelled.store(true, Ordering::SeqCst);
        assert_eq!(
            adapter
                .probe(
                    Ipv4Addr::LOCALHOST,
                    ProbeMethod::Tcp(port),
                    Duration::from_secs(1),
                    &cancelled
                )
                .unwrap()
                .outcome,
            ProbeOutcome::Cancelled
        );
        assert!(!adapter.supports(ProbeMethod::Icmp));
    }
}

/// Envía un único ICMP Echo mediante la utilidad del sistema, sin shell.
#[derive(Clone)]
pub struct MacOsIcmpProbe {
    interface: InterfaceIpv4,
}
impl MacOsIcmpProbe {
    pub fn new(interface: InterfaceIpv4) -> Self {
        Self { interface }
    }
}
impl BoundedProbe for MacOsIcmpProbe {
    type Error = io::Error;
    fn is_bound_to(&self, interface: &InterfaceIpv4) -> bool {
        &self.interface == interface
    }
    fn supports(&self, method: ProbeMethod) -> bool {
        method == ProbeMethod::Icmp
    }
    fn probe(
        &mut self,
        target: Ipv4Addr,
        method: ProbeMethod,
        timeout: Duration,
        cancelled: &AtomicBool,
    ) -> io::Result<ProbeResult> {
        if method != ProbeMethod::Icmp {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let measured_at = SystemTime::now();
        let outcome = if cancelled.load(Ordering::SeqCst) {
            ProbeOutcome::Cancelled
        } else {
            let mut command = std::process::Command::new("/sbin/ping");
            command.args([
                "-n",
                "-q",
                "-Q",
                "-c",
                "1",
                "-b",
                &self.interface.id,
                "-S",
                &self.interface.address.to_string(),
                "-W",
                &timeout.as_millis().max(1).to_string(),
                &target.to_string(),
            ]);
            command
                .env("LC_ALL", "C")
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::null());
            run_ping(command, timeout, cancelled).unwrap_or(ProbeOutcome::LocalError)
        };
        Ok(ProbeResult {
            target,
            method,
            outcome,
            measured_at,
        })
    }
}
fn run_ping(
    mut command: std::process::Command,
    timeout: Duration,
    cancelled: &AtomicBool,
) -> io::Result<ProbeOutcome> {
    if cancelled.load(Ordering::SeqCst) {
        return Ok(ProbeOutcome::Cancelled);
    }
    if timeout.is_zero() {
        return Ok(ProbeOutcome::LocalError);
    }
    let deadline = Instant::now()
        .checked_add(timeout)
        .ok_or(io::ErrorKind::InvalidInput)?;
    let mut child = command.spawn()?;
    loop {
        if cancelled.load(Ordering::SeqCst) {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(ProbeOutcome::Cancelled);
        }
        let status = match child.try_wait() {
            Ok(status) => status,
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error);
            }
        };
        if let Some(status) = status {
            let output = child.wait_with_output()?;
            return Ok(classify_ping(status.code(), &output.stdout, false));
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            // SIGINT asks ping to print its counters. A forced kill is never
            // treated as proof that a request was transmitted.
            let pid = i32::try_from(child.id()).map_err(io::Error::other)?;
            let _ = nix::sys::signal::kill(
                nix::unistd::Pid::from_raw(pid),
                nix::sys::signal::Signal::SIGINT,
            );
            let grace = Instant::now() + Duration::from_millis(150);
            loop {
                if cancelled.load(Ordering::SeqCst) {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Ok(ProbeOutcome::Cancelled);
                }
                match child.try_wait() {
                    Ok(Some(status)) => {
                        let output = child.wait_with_output()?;
                        return Ok(classify_ping(status.code(), &output.stdout, true));
                    }
                    Ok(None) if Instant::now() < grace => {
                        std::thread::sleep(Duration::from_millis(5))
                    }
                    _ => {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Ok(ProbeOutcome::LocalError);
                    }
                }
            }
        }
        std::thread::sleep(remaining.min(Duration::from_millis(10)));
    }
}
fn classify_ping(code: Option<i32>, output: &[u8], deadline_reached: bool) -> ProbeOutcome {
    let sent_without_response = std::str::from_utf8(output).ok().is_some_and(|text| {
        text.lines().any(|line| {
            line.trim()
                .starts_with("1 packets transmitted, 0 packets received")
        })
    });
    match code {
        Some(2) if sent_without_response => ProbeOutcome::NoResponse,
        Some(0) if !deadline_reached => parse_ping_latency(output)
            .map_or(ProbeOutcome::LocalError, |elapsed| ProbeOutcome::Response {
                elapsed,
            }),
        _ => ProbeOutcome::LocalError,
    }
}
fn parse_ping_latency(output: &[u8]) -> Option<Duration> {
    let text = std::str::from_utf8(output).ok()?;
    let line = text
        .lines()
        .find(|line| line.starts_with("round-trip min/avg/max/"))?;
    let values = line
        .split_once('=')?
        .1
        .trim()
        .split('/')
        .collect::<Vec<_>>();
    let avg = values.get(1)?.trim().parse::<f64>().ok()?;
    if !avg.is_finite() || !(0.0..=5_000.0).contains(&avg) {
        return None;
    }
    Duration::try_from_secs_f64(avg / 1000.0).ok()
}
/// Un solo adaptador permite combinar ICMP y un puerto TCP confirmado.
#[derive(Clone)]
pub struct MacOsProbe {
    icmp: MacOsIcmpProbe,
    tcp: MacOsTcpProbe,
}
impl MacOsProbe {
    pub fn new(interface: InterfaceIpv4) -> Self {
        Self {
            icmp: MacOsIcmpProbe::new(interface.clone()),
            tcp: MacOsTcpProbe::new(interface),
        }
    }
}
impl BoundedProbe for MacOsProbe {
    type Error = io::Error;
    fn is_bound_to(&self, interface: &InterfaceIpv4) -> bool {
        self.icmp.is_bound_to(interface) && self.tcp.is_bound_to(interface)
    }
    fn supports(&self, method: ProbeMethod) -> bool {
        self.icmp.supports(method) || self.tcp.supports(method)
    }
    fn probe(
        &mut self,
        target: Ipv4Addr,
        method: ProbeMethod,
        timeout: Duration,
        cancelled: &AtomicBool,
    ) -> io::Result<ProbeResult> {
        match method {
            ProbeMethod::Icmp => self.icmp.probe(target, method, timeout, cancelled),
            ProbeMethod::Tcp(_) => self.tcp.probe(target, method, timeout, cancelled),
        }
    }
}

#[cfg(test)]
mod icmp_tests {
    use super::*;
    #[test]
    fn latency_parser_rejects_invalid_values() {
        assert_eq!(
            parse_ping_latency(b"round-trip min/avg/max/stddev = 0.100/0.250/0.300/0.010 ms\n"),
            Some(Duration::from_micros(250))
        );
        assert_eq!(
            parse_ping_latency(b"round-trip min/avg/max/stddev = 0/NaN/0/0 ms"),
            None
        );
        assert_eq!(parse_ping_latency(b"bad data"), None);
    }
    #[test]
    fn timeout_requires_evidence_of_a_sent_request() {
        let sent = b"1 packets transmitted, 0 packets received, 100.0% packet loss\n";
        assert_eq!(classify_ping(Some(2), sent, true), ProbeOutcome::NoResponse);
        assert_eq!(
            classify_ping(Some(2), b"0 packets transmitted, 0 packets received", true),
            ProbeOutcome::LocalError
        );
        assert_eq!(classify_ping(None, sent, true), ProbeOutcome::LocalError);
        assert_eq!(classify_ping(Some(0), sent, true), ProbeOutcome::LocalError);
    }
    #[test]
    fn loopback_ping_and_invalid_interface() {
        let interface = InterfaceIpv4 {
            id: "lo0".into(),
            address: Ipv4Addr::LOCALHOST,
            prefix: 8,
        };
        let mut probe = MacOsIcmpProbe::new(interface.clone());
        let cancel = AtomicBool::new(false);
        let result = probe
            .probe(
                Ipv4Addr::LOCALHOST,
                ProbeMethod::Icmp,
                Duration::from_secs(2),
                &cancel,
            )
            .unwrap();
        assert!(
            matches!(result.outcome, ProbeOutcome::Response { .. }),
            "{:?}",
            result.outcome
        );
        assert!(probe.is_bound_to(&interface));
        cancel.store(true, Ordering::SeqCst);
        assert_eq!(
            probe
                .probe(
                    Ipv4Addr::LOCALHOST,
                    ProbeMethod::Icmp,
                    Duration::from_secs(2),
                    &cancel
                )
                .unwrap()
                .outcome,
            ProbeOutcome::Cancelled
        );
        cancel.store(false, Ordering::SeqCst);
        let mut wrong = interface;
        wrong.id = "not-an-interface".into();
        assert_eq!(
            MacOsIcmpProbe::new(wrong)
                .probe(
                    Ipv4Addr::LOCALHOST,
                    ProbeMethod::Icmp,
                    Duration::from_secs(2),
                    &cancel
                )
                .unwrap()
                .outcome,
            ProbeOutcome::LocalError
        );
    }
    #[test]
    fn subprocess_deadline_and_cancellation_reap_child() {
        fn sleep_command() -> std::process::Command {
            let mut cmd = std::process::Command::new("/bin/sleep");
            cmd.arg("3").stdout(std::process::Stdio::piped());
            cmd
        }
        let cancelled = AtomicBool::new(false);
        let start = Instant::now();
        assert_eq!(
            run_ping(sleep_command(), Duration::from_millis(60), &cancelled).unwrap(),
            ProbeOutcome::LocalError
        );
        assert!(start.elapsed() < Duration::from_secs(1));
        std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(Duration::from_millis(30));
                cancelled.store(true, Ordering::SeqCst);
            });
            let start = Instant::now();
            assert_eq!(
                run_ping(sleep_command(), Duration::from_secs(2), &cancelled).unwrap(),
                ProbeOutcome::Cancelled
            );
            assert!(start.elapsed() < Duration::from_secs(1));
        });
    }

    #[test]
    fn deadline_uses_child_summary_only_after_transmission() {
        let mut command = std::process::Command::new("/bin/sh");
        command.args([
            "-c",
            "trap 'printf \"1 packets transmitted, 0 packets received\\n\"; exit 2' INT; while :; do :; done",
        ]);
        command.stdout(std::process::Stdio::piped());
        assert_eq!(
            run_ping(command, Duration::from_millis(80), &AtomicBool::new(false)).unwrap(),
            ProbeOutcome::NoResponse
        );
    }
}
