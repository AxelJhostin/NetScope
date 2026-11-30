//! Coordinación de monitoreo; los adaptadores deben ser acotados y cooperativos.
use crate::monitoring::Schedule;
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

use netscope_domain::{
    availability::{aggregate, Availability, MethodState},
    InterfaceIpv4, NetworkScope, ProbeMethod, ProbeResult,
};

/// Una confirmación es efímera y no se puede clonar ni persistir.
pub struct Authorization {
    scope: NetworkScope,
    methods: Vec<ProbeMethod>,
    revoked: AtomicBool,
}
impl Authorization {
    pub fn confirm(scope: NetworkScope, methods: Vec<ProbeMethod>, response: &str) -> Option<Self> {
        let tcp_count = methods
            .iter()
            .filter(|m| matches!(m, ProbeMethod::Tcp(_)))
            .count();
        if response.trim() != "SI"
            || methods.is_empty()
            || tcp_count > 1
            || methods
                .iter()
                .enumerate()
                .any(|(i, m)| methods[..i].contains(m))
        {
            return None;
        }
        Some(Self {
            scope,
            methods,
            revoked: AtomicBool::new(false),
        })
    }
    pub fn revoke(&self) {
        self.revoked.store(true, Ordering::SeqCst);
    }
    fn valid(&self, interfaces: &[InterfaceIpv4]) -> bool {
        if !interfaces.contains(self.scope.interface()) {
            self.revoke();
        }
        !self.revoked.load(Ordering::SeqCst)
    }
}

#[derive(Clone, Debug)]
pub struct Target {
    pub device_id: String,
    pub address: Ipv4Addr,
    pub observed: bool,
}

/// El adaptador debe respetar timeout y cancelación durante cada operación.
/// No se proporciona aquí ningún adaptador de red real.
pub trait BoundedProbe {
    type Error;
    /// Debe vincular cada operación a esta interfaz, no solo elegir una ruta.
    fn is_bound_to(&self, interface: &InterfaceIpv4) -> bool;
    fn supports(&self, method: ProbeMethod) -> bool;
    fn probe(
        &mut self,
        target: Ipv4Addr,
        method: ProbeMethod,
        timeout: Duration,
        cancelled: &AtomicBool,
    ) -> Result<ProbeResult, Self::Error>;
}
pub trait InterfaceSource {
    fn interfaces(&mut self) -> Vec<InterfaceIpv4>;
}
/// Debe esperar al menos el intervalo o devolver false al cancelar.
pub trait Pacer {
    fn wait(&mut self, interval: Duration, cancelled: &AtomicBool) -> bool;
}

pub trait MonitoringStore {
    type Error;
    /// Recupera el estado por dispositivo, dirección y método de sondeos anteriores.
    fn method_state(
        &mut self,
        device: &str,
        address: Ipv4Addr,
        method: ProbeMethod,
    ) -> Result<MethodState, Self::Error>;
    /// Verifica red y alcance, y adquiere exclusión por interfaz antes de comenzar.
    fn start(
        &mut self,
        run: &str,
        network: &str,
        scope: &NetworkScope,
        targets: &[Target],
        at_ms: i64,
    ) -> Result<(), Self::Error>;
    /// Inserta el sondeo y el posible cambio concluyente en una sola transacción.
    fn record(
        &mut self,
        run: &str,
        network: &str,
        device: &str,
        result: &ProbeResult,
        state: Option<Availability>,
        at_ms: i64,
    ) -> Result<Option<i64>, Self::Error>;
    /// Ejecuta el callback mientras mantiene la exclusión de entrega para esta base.
    fn deliver_next<F: FnOnce(&Notification) -> bool>(
        &mut self,
        network: &str,
        at_ms: i64,
        send: F,
    ) -> Result<Option<bool>, Self::Error>;
    fn stage_next(&mut self, network: &str, at_ms: i64) -> Result<Option<i64>, Self::Error>;
    /// Elimina sondeos anteriores al límite sin borrar los estados persistidos.
    fn prune_before(&mut self, before_ms: i64) -> Result<usize, Self::Error>;
    fn finish(&mut self, run: &str, status: RunStatus, at_ms: i64) -> Result<(), Self::Error>;
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunStatus {
    Completed,
    Cancelled,
    Failed,
}
#[derive(Debug, PartialEq, Eq)]
pub enum ServiceError<E> {
    InvalidConfig,
    Unauthorized,
    Adapter,
    MismatchedResult,
    Storage(E),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotificationKind {
    NewDevice,
    Reachable,
    NoResponse,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notification {
    pub event_id: i64,
    pub network_id: String,
    pub device_id: String,
    pub kind: NotificationKind,
    pub occurred_at_ms: i64,
}

#[derive(Clone, Copy)]
pub struct Config {
    pub interval: Duration,
    pub timeout: Duration,
    pub rate_per_second: u32,
    pub threshold: u32,
    pub freshness: Duration,
}

/// Un servicio es un trabajo vivo; sus ciclos son secuenciales por préstamo exclusivo.
pub struct Monitor<'a, S: MonitoringStore> {
    auth: &'a Authorization,
    store: &'a mut S,
    run: String,
    network: String,
    targets: Vec<Target>,
    config: Config,
    states: Vec<Vec<MethodState>>,
    finished: bool,
    schedule: Schedule,
}
impl<'a, S: MonitoringStore> Monitor<'a, S> {
    #[allow(clippy::too_many_arguments)]
    pub fn start(
        auth: &'a Authorization,
        store: &'a mut S,
        run: &str,
        network: &str,
        targets: Vec<Target>,
        config: Config,
        interfaces: &[InterfaceIpv4],
        at_ms: i64,
    ) -> Result<Self, ServiceError<S::Error>> {
        if !auth.valid(interfaces) {
            return Err(ServiceError::Unauthorized);
        }
        let schedule =
            Schedule::new(config.interval, Instant::now()).ok_or(ServiceError::InvalidConfig)?;
        if run.is_empty()
            || network.is_empty()
            || targets.is_empty()
            || targets.len() > 256
            || !(1..=20).contains(&config.rate_per_second)
            || config.timeout < Duration::from_millis(250)
            || config.timeout > Duration::from_secs(5)
            || config.threshold == 0
            || config.freshness.is_zero()
            || targets
                .iter()
                .any(|t| t.device_id.is_empty() || !auth.scope.contains_target(t.address))
            || targets.iter().enumerate().any(|(i, t)| {
                targets[..i]
                    .iter()
                    .any(|p| p.device_id == t.device_id || p.address == t.address)
            })
        {
            return Err(ServiceError::InvalidConfig);
        }
        store
            .start(run, network, &auth.scope, &targets, at_ms)
            .map_err(ServiceError::Storage)?;
        let states = targets
            .iter()
            .map(|target| {
                auth.methods
                    .iter()
                    .map(|method| store.method_state(&target.device_id, target.address, *method))
                    .collect::<Result<Vec<_>, _>>()
            })
            .collect::<Result<Vec<_>, _>>();
        let states = match states {
            Ok(states) => states,
            Err(error) => {
                let _ = store.finish(run, RunStatus::Failed, at_ms);
                return Err(ServiceError::Storage(error));
            }
        };
        Ok(Self {
            auth,
            store,
            run: run.into(),
            network: network.into(),
            targets,
            config,
            states,
            finished: false,
            schedule,
        })
    }
    pub fn cycle<A: BoundedProbe, I: InterfaceSource, P: Pacer>(
        &mut self,
        adapter: &mut A,
        interfaces: &mut I,
        pacer: &mut P,
        cancelled: &AtomicBool,
        now: impl Fn() -> (SystemTime, i64),
        tick: Instant,
    ) -> Result<usize, ServiceError<S::Error>> {
        if self.finished {
            return Err(ServiceError::Unauthorized);
        }
        if !adapter.is_bound_to(self.auth.scope.interface())
            || self
                .auth
                .methods
                .iter()
                .any(|method| !adapter.supports(*method))
        {
            let _ = self.finish(RunStatus::Failed, now().1);
            return Err(ServiceError::Unauthorized);
        }
        if cancelled.load(Ordering::SeqCst) {
            self.finish(RunStatus::Cancelled, now().1)?;
            return Ok(0);
        }
        if !self.auth.valid(&interfaces.interfaces()) {
            let _ = self.finish(RunStatus::Failed, now().1);
            return Err(ServiceError::Unauthorized);
        }
        if !self.schedule.begin(tick) {
            return Ok(0);
        }
        let result = self.cycle_inner(adapter, interfaces, pacer, cancelled, &now);
        self.schedule.finish(Instant::now().max(tick));
        if result.is_err() || cancelled.load(Ordering::SeqCst) {
            let status = if result.is_err() {
                RunStatus::Failed
            } else {
                RunStatus::Cancelled
            };
            let finish = self.finish(status, now().1);
            if result.is_ok() {
                finish?;
            }
        }
        result
    }
    fn cycle_inner<A: BoundedProbe, I: InterfaceSource, P: Pacer>(
        &mut self,
        adapter: &mut A,
        interfaces: &mut I,
        pacer: &mut P,
        cancelled: &AtomicBool,
        now: &impl Fn() -> (SystemTime, i64),
    ) -> Result<usize, ServiceError<S::Error>> {
        if self.finished {
            return Err(ServiceError::Unauthorized);
        }
        let mut count = 0;
        // A pacing interval is required even across separate cycles.
        for (ti, target) in self.targets.iter().enumerate() {
            for (mi, method) in self.auth.methods.iter().copied().enumerate() {
                let waited = pacer.wait(
                    Duration::from_secs_f64(1.0 / f64::from(self.config.rate_per_second)),
                    cancelled,
                );
                if cancelled.load(Ordering::SeqCst) {
                    return Ok(count);
                }
                if !waited {
                    return Err(ServiceError::Adapter);
                }
                if !self.auth.valid(&interfaces.interfaces()) {
                    return Err(ServiceError::Unauthorized);
                }
                let result = adapter
                    .probe(target.address, method, self.config.timeout, cancelled)
                    .map_err(|_| ServiceError::Adapter)?;
                if result.target != target.address || result.method != method {
                    return Err(ServiceError::MismatchedResult);
                }
                // Do not publish a result after revocation or interface change.
                if !self.auth.valid(&interfaces.interfaces()) {
                    return Err(ServiceError::Unauthorized);
                }
                let (time, at_ms) = now();
                let mut next = self.states[ti].clone();
                next[mi].record(result.outcome, time);
                let state = aggregate(
                    &next,
                    target.observed,
                    time,
                    self.config.freshness,
                    self.config.threshold,
                );
                let state = matches!(state, Availability::Reachable | Availability::NoResponse)
                    .then_some(state);
                self.store
                    .record(
                        &self.run,
                        &self.network,
                        &target.device_id,
                        &result,
                        state,
                        at_ms,
                    )
                    .map_err(ServiceError::Storage)?;
                self.states[ti] = next;
                count += 1;
                if cancelled.load(Ordering::SeqCst) {
                    return Ok(count);
                }
            }
        }
        Ok(count)
    }
    /// Ejecuta sondeos independientes en grupos acotados; la reserva de tasa y la
    /// escritura permanecen serializadas y se revalida la autorización al guardar.
    #[allow(clippy::too_many_arguments)]
    pub fn cycle_parallel<A: BoundedProbe + Clone + Send, I: InterfaceSource, P: Pacer>(
        &mut self,
        adapter: &A,
        interfaces: &mut I,
        pacer: &mut P,
        cancelled: &AtomicBool,
        now: impl Fn() -> (SystemTime, i64),
        tick: Instant,
        concurrency: usize,
    ) -> Result<usize, ServiceError<S::Error>> {
        if self.finished {
            return Err(ServiceError::Unauthorized);
        }
        if !(1..=32).contains(&concurrency) {
            return Err(ServiceError::InvalidConfig);
        }
        if !adapter.is_bound_to(self.auth.scope.interface())
            || self.auth.methods.iter().any(|m| !adapter.supports(*m))
        {
            let _ = self.finish(RunStatus::Failed, now().1);
            return Err(ServiceError::Unauthorized);
        }
        if cancelled.load(Ordering::SeqCst) {
            self.finish(RunStatus::Cancelled, now().1)?;
            return Ok(0);
        }
        if !self.auth.valid(&interfaces.interfaces()) {
            let _ = self.finish(RunStatus::Failed, now().1);
            return Err(ServiceError::Unauthorized);
        }
        if !self.schedule.begin(tick) {
            return Ok(0);
        }
        let tasks: Vec<_> = self
            .targets
            .iter()
            .enumerate()
            .flat_map(|(ti, t)| {
                self.auth
                    .methods
                    .iter()
                    .copied()
                    .enumerate()
                    .map(move |(mi, m)| (ti, mi, t.address, m))
            })
            .collect();
        let mut count = 0;
        let result = (|| {
            for batch in tasks.chunks(concurrency) {
                let outcomes =
                    std::thread::scope(|scope| -> Result<Vec<_>, ServiceError<S::Error>> {
                        let mut handles = Vec::new();
                        for &(ti, mi, address, method) in batch {
                            if cancelled.load(Ordering::SeqCst) {
                                break;
                            }
                            if !pacer.wait(
                                Duration::from_secs_f64(
                                    1.0 / f64::from(self.config.rate_per_second),
                                ),
                                cancelled,
                            ) {
                                if cancelled.load(Ordering::SeqCst) {
                                    break;
                                }
                                return Err(ServiceError::Adapter);
                            }
                            if cancelled.load(Ordering::SeqCst) {
                                break;
                            }
                            if !self.auth.valid(&interfaces.interfaces()) {
                                return Err(ServiceError::Unauthorized);
                            }
                            let mut worker = adapter.clone();
                            let timeout = self.config.timeout;
                            handles.push((
                                ti,
                                mi,
                                address,
                                method,
                                scope.spawn(move || {
                                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                        worker.probe(address, method, timeout, cancelled)
                                    }))
                                    .ok()
                                    .and_then(Result::ok)
                                }),
                            ));
                        }
                        let mut results = Vec::new();
                        for (ti, mi, address, method, handle) in handles {
                            let value =
                                handle.join().ok().flatten().ok_or(ServiceError::Adapter)?;
                            if value.target != address || value.method != method {
                                return Err(ServiceError::MismatchedResult);
                            }
                            results.push((ti, mi, value));
                        }
                        Ok(results)
                    })?;
                if cancelled.load(Ordering::SeqCst) {
                    break;
                }
                for (ti, mi, value) in outcomes {
                    if cancelled.load(Ordering::SeqCst) {
                        break;
                    }
                    if !self.auth.valid(&interfaces.interfaces()) {
                        return Err(ServiceError::Unauthorized);
                    }
                    let (time, at_ms) = now();
                    let mut next = self.states[ti].clone();
                    next[mi].record(value.outcome, time);
                    let target = &self.targets[ti];
                    let state = aggregate(
                        &next,
                        target.observed,
                        time,
                        self.config.freshness,
                        self.config.threshold,
                    );
                    let state = matches!(state, Availability::Reachable | Availability::NoResponse)
                        .then_some(state);
                    self.store
                        .record(
                            &self.run,
                            &self.network,
                            &target.device_id,
                            &value,
                            state,
                            at_ms,
                        )
                        .map_err(ServiceError::Storage)?;
                    self.states[ti] = next;
                    count += 1;
                }
            }
            Ok(count)
        })();
        self.schedule.finish(Instant::now().max(tick));
        if result.is_err() || cancelled.load(Ordering::SeqCst) {
            let status = if result.is_err() {
                RunStatus::Failed
            } else {
                RunStatus::Cancelled
            };
            let finish = self.finish(status, now().1);
            if result.is_ok() {
                finish?;
            }
        }
        result
    }

    /// Solo se puede aplicar una vez adquirido correctamente el trabajo.
    pub fn prune_before(&mut self, before_ms: i64) -> Result<usize, ServiceError<S::Error>> {
        if self.finished {
            return Err(ServiceError::Unauthorized);
        }
        self.store
            .prune_before(before_ms)
            .map_err(ServiceError::Storage)
    }

    pub fn deliver_next<F: FnOnce(&Notification) -> bool>(
        &mut self,
        at_ms: i64,
        send: F,
    ) -> Result<Option<bool>, ServiceError<S::Error>> {
        self.store
            .deliver_next(&self.network, at_ms, send)
            .map_err(ServiceError::Storage)
    }
    pub fn stage_next_alert(&mut self, at_ms: i64) -> Result<Option<i64>, ServiceError<S::Error>> {
        self.store
            .stage_next(&self.network, at_ms)
            .map_err(ServiceError::Storage)
    }
    pub fn is_finished(&self) -> bool {
        self.finished
    }
    pub fn finish(&mut self, status: RunStatus, at_ms: i64) -> Result<(), ServiceError<S::Error>> {
        if self.finished {
            return Err(ServiceError::InvalidConfig);
        }
        self.finished = true;
        self.store
            .finish(&self.run, status, at_ms)
            .map_err(ServiceError::Storage)
    }
}
