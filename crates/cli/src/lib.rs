#![forbid(unsafe_code)]

use netscope_domain::{InterfaceIpv4, NetworkScope, ScopeError};

/// Permiso efímero limitado al alcance revisado y a lectura pasiva ARP.
pub struct PassiveSession {
    scope: NetworkScope,
}

impl PassiveSession {
    pub fn confirm(scope: NetworkScope, response: &str) -> Option<Self> {
        (response.trim() == "SI").then_some(Self { scope })
    }

    pub fn scope(&self) -> &NetworkScope {
        &self.scope
    }

    pub fn interface_is_current(&self, interfaces: &[InterfaceIpv4]) -> bool {
        interfaces.contains(self.scope.interface())
    }
}

pub fn select_scope(
    interfaces: &[InterfaceIpv4],
    interface_id: &str,
    address: &str,
    cidr: &str,
) -> Result<NetworkScope, String> {
    let address: std::net::Ipv4Addr = address
        .parse()
        .map_err(|_| "IPv4 de interfaz inválida".to_owned())?;
    let mut matching = interfaces
        .iter()
        .filter(|item| item.id == interface_id && item.address == address);
    let interface = matching.next().ok_or("Interfaz o IPv4 no disponible")?;
    if matching.next().is_some() {
        return Err("IPv4 de interfaz ambigua".into());
    }
    NetworkScope::validate(cidr, interface.clone())
        .map_err(|error: ScopeError| format!("Alcance inválido: {error:?}"))
}
