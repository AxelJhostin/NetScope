use std::net::Ipv4Addr;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InterfaceIpv4 {
    pub id: String,
    pub address: Ipv4Addr,
    pub prefix: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScopeError {
    InvalidCidr,
    HostBitsSet,
    TooManyAddresses,
    UnsupportedPrefix,
    InvalidInterface,
    NonPrivateRange,
    OutsideInterface,
    NoUsableTargets,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkScope {
    interface: InterfaceIpv4,
    network: Ipv4Addr,
    prefix: u8,
    first: u32,
    last: u32,
}

impl NetworkScope {
    pub fn validate(cidr: &str, interface: InterfaceIpv4) -> Result<Self, ScopeError> {
        let (address, prefix) = cidr.split_once('/').ok_or(ScopeError::InvalidCidr)?;
        let network: Ipv4Addr = address.parse().map_err(|_| ScopeError::InvalidCidr)?;
        let prefix_number: u8 = prefix.parse().map_err(|_| ScopeError::InvalidCidr)?;
        if prefix_number.to_string() != prefix {
            return Err(ScopeError::InvalidCidr);
        }
        let prefix = prefix_number;
        let mask = prefix_mask(prefix).ok_or(ScopeError::InvalidCidr)?;
        let start = u32::from(network);
        if start & mask != start {
            return Err(ScopeError::HostBitsSet);
        }
        if prefix < 24 {
            return Err(ScopeError::TooManyAddresses);
        }
        if prefix == 31 {
            return Err(ScopeError::UnsupportedPrefix);
        }
        let end = start | !mask;
        // At /24 or narrower a block cannot straddle an RFC1918 boundary
        // when both endpoints are private.
        if !network.is_private() || !Ipv4Addr::from(end).is_private() {
            return Err(ScopeError::NonPrivateRange);
        }

        let interface_mask = prefix_mask(interface.prefix).ok_or(ScopeError::InvalidInterface)?;
        if interface.id.trim().is_empty() {
            return Err(ScopeError::InvalidInterface);
        }
        let interface_start = u32::from(interface.address) & interface_mask;
        let interface_end = interface_start | !interface_mask;
        if start < interface_start || end > interface_end {
            return Err(ScopeError::OutsideInterface);
        }

        let (mut first, mut last) = usable_bounds(start, end, prefix);
        let (interface_first, interface_last) =
            usable_bounds(interface_start, interface_end, interface.prefix);
        first = first.max(interface_first);
        last = last.min(interface_last);
        if first > last {
            return Err(ScopeError::NoUsableTargets);
        }

        Ok(Self {
            interface,
            network,
            prefix,
            first,
            last,
        })
    }

    pub fn interface(&self) -> &InterfaceIpv4 {
        &self.interface
    }

    pub fn network(&self) -> Ipv4Addr {
        self.network
    }

    pub fn prefix(&self) -> u8 {
        self.prefix
    }

    pub fn contains_target(&self, address: Ipv4Addr) -> bool {
        (self.first..=self.last).contains(&u32::from(address))
    }

    pub fn targets(&self) -> impl Iterator<Item = Ipv4Addr> + '_ {
        (self.first..=self.last).map(Ipv4Addr::from)
    }
}

fn prefix_mask(prefix: u8) -> Option<u32> {
    match prefix {
        0 => Some(0),
        1..=32 => Some(u32::MAX << (32 - prefix)),
        _ => None,
    }
}

fn usable_bounds(first: u32, last: u32, prefix: u8) -> (u32, u32) {
    if prefix <= 30 {
        (first + 1, last - 1)
    } else {
        (first, last)
    }
}
