use std::net::Ipv4Addr;

use netscope_domain::{InterfaceIpv4, NetworkScope, ScopeError};

fn interface(address: [u8; 4], prefix: u8) -> InterfaceIpv4 {
    InterfaceIpv4 {
        id: "fixture-interface".into(),
        address: address.into(),
        prefix,
    }
}

#[test]
fn full_block_limit_is_checked_before_excluding_endpoints() {
    let interface = interface([192, 168, 4, 8], 23);
    let scope = NetworkScope::validate("192.168.4.0/24", interface.clone()).unwrap();
    let targets: Vec<_> = scope.targets().collect();
    assert_eq!(targets.len(), 254);
    assert_eq!(targets.first(), Some(&Ipv4Addr::new(192, 168, 4, 1)));
    assert_eq!(targets.last(), Some(&Ipv4Addr::new(192, 168, 4, 254)));
    assert_eq!(
        NetworkScope::validate("192.168.4.0/23", interface),
        Err(ScopeError::TooManyAddresses)
    );
}

#[test]
fn rejects_malformed_unaligned_and_unsupported_prefixes() {
    let interface = interface([10, 0, 0, 2], 24);
    for (cidr, error) in [
        ("10.0.0.0", ScopeError::InvalidCidr),
        ("10.0.0.0/33", ScopeError::InvalidCidr),
        ("10.0.0.0/+24", ScopeError::InvalidCidr),
        ("10.0.0.0/024", ScopeError::InvalidCidr),
        ("10.0.0.1/24", ScopeError::HostBitsSet),
        ("10.0.0.0/31", ScopeError::UnsupportedPrefix),
    ] {
        assert_eq!(NetworkScope::validate(cidr, interface.clone()), Err(error));
    }
}

#[test]
fn only_rfc1918_blocks_within_the_interface_are_accepted() {
    let interface = interface([172, 31, 9, 1], 24);
    assert!(NetworkScope::validate("172.31.9.0/30", interface.clone()).is_ok());
    for cidr in [
        "172.32.0.0/24",
        "100.64.0.1/32",
        "127.0.0.1/32",
        "224.0.0.1/32",
    ] {
        assert_eq!(
            NetworkScope::validate(cidr, interface.clone()),
            Err(ScopeError::NonPrivateRange)
        );
    }
    assert_eq!(
        NetworkScope::validate("172.31.10.0/24", interface),
        Err(ScopeError::OutsideInterface)
    );
}

#[test]
fn single_target_must_be_usable_within_the_interface() {
    let interface = interface([10, 0, 0, 2], 30);
    let scope = NetworkScope::validate("10.0.0.1/32", interface.clone()).unwrap();
    assert_eq!(
        scope.targets().collect::<Vec<_>>(),
        [Ipv4Addr::new(10, 0, 0, 1)]
    );
    for cidr in ["10.0.0.0/32", "10.0.0.3/32"] {
        assert_eq!(
            NetworkScope::validate(cidr, interface.clone()),
            Err(ScopeError::NoUsableTargets)
        );
    }
}

#[test]
fn interface_broadcast_is_excluded_even_when_requested_as_a_single_target() {
    let interface = interface([192, 168, 4, 8], 23);
    assert!(NetworkScope::validate("192.168.4.255/32", interface.clone()).is_ok());
    assert_eq!(
        NetworkScope::validate("192.168.5.255/32", interface),
        Err(ScopeError::NoUsableTargets)
    );
}

#[test]
fn invalid_interface_metadata_is_rejected() {
    let mut interface = interface([10, 0, 0, 2], 33);
    assert_eq!(
        NetworkScope::validate("10.0.0.0/24", interface.clone()),
        Err(ScopeError::InvalidInterface)
    );
    interface.prefix = 24;
    interface.id.clear();
    assert_eq!(
        NetworkScope::validate("10.0.0.0/24", interface),
        Err(ScopeError::InvalidInterface)
    );
}
