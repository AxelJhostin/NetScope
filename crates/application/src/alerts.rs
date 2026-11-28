//! Casos de uso del buzón para interfaces de usuario.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alert {
    pub id: i64,
    pub device_id: Option<String>,
    pub kind: String,
    pub occurred_at_ms: i64,
    pub read_at_ms: Option<i64>,
}

pub trait AlertRepository {
    type Error;
    fn synchronize(&mut self, network: &str, at_ms: i64, limit: u16) -> Result<usize, Self::Error>;
    fn list(&self, network: &str, after_id: i64, limit: u16) -> Result<Vec<Alert>, Self::Error>;
    fn acknowledge(&mut self, network: &str, id: i64, at_ms: i64) -> Result<bool, Self::Error>;
}

#[derive(Debug, PartialEq, Eq)]
pub enum AlertError<E> {
    InvalidInput,
    Storage(E),
}

/// Recupera como máximo 1000 entradas pendientes y devuelve una página de hasta 100.
pub fn list_alerts<R: AlertRepository>(
    repository: &mut R,
    network: &str,
    after_id: i64,
    limit: u16,
    at_ms: i64,
) -> Result<Vec<Alert>, AlertError<R::Error>> {
    if network.trim().is_empty()
        || network.len() > 256
        || after_id < 0
        || !(1..=100).contains(&limit)
        || at_ms < 0
    {
        return Err(AlertError::InvalidInput);
    }
    repository
        .synchronize(network, at_ms, 1000)
        .map_err(AlertError::Storage)?;
    repository
        .list(network, after_id, limit)
        .map_err(AlertError::Storage)
}

pub fn acknowledge_alert<R: AlertRepository>(
    repository: &mut R,
    network: &str,
    id: i64,
    at_ms: i64,
) -> Result<bool, AlertError<R::Error>> {
    if network.trim().is_empty() || network.len() > 256 || id <= 0 || at_ms < 0 {
        return Err(AlertError::InvalidInput);
    }
    repository
        .acknowledge(network, id, at_ms)
        .map_err(AlertError::Storage)
}
