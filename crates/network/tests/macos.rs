use std::time::UNIX_EPOCH;

use netscope_domain::{InterfaceIpv4, NetworkScope, ObservationSource};
use netscope_network::macos::{parse_arp, parse_interfaces};

#[test]
fn parses_interface_addresses_and_contiguous_masks() {
    let output = "en0: flags=8863<UP,BROADCAST,RUNNING> mtu 1500
\tinet 192.168.1.5 netmask 0xffffff00 broadcast 192.168.1.255
\tinet 192.168.1.6 netmask 0xff00ff00
en1: flags=8863<UP> mtu 1500
\tinet 10.0.0.1 netmask 0xffff0000 broadcast 10.0.255.255
";
    let interfaces = parse_interfaces(output);
    assert_eq!(interfaces.len(), 2);
    assert_eq!(interfaces[0].id, "en0");
    assert_eq!(interfaces[0].prefix, 24);
    assert_eq!(interfaces[1].id, "en1");
    assert_eq!(interfaces[1].prefix, 16);
}

fn scope() -> NetworkScope {
    NetworkScope::validate(
        "192.168.1.0/24",
        InterfaceIpv4 {
            id: "en0".into(),
            address: [192, 168, 1, 1].into(),
            prefix: 24,
        },
    )
    .unwrap()
}

#[test]
fn parses_numeric_neighbors_only_in_the_selected_scope_and_interface() {
    let output = "? (192.168.1.2) at 0:1:a:b:c:ff on en0 ifscope [ethernet]
? (192.168.1.3) at 00:11:22:33:44:55 on en1 ifscope [ethernet]
? (192.168.2.2) at 00:11:22:33:44:55 on en0 ifscope [ethernet]
? (192.168.1.4) at (incomplete) on en0 ifscope [ethernet]
? (192.168.1.5) at zz:11:22:33:44:55 on en0 ifscope [ethernet]
? (192.168.1.255) at 00:11:22:33:44:55 on en0 ifscope [ethernet]
malformed
";
    let results = parse_arp(output, &scope(), UNIX_EPOCH);
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].ip, std::net::Ipv4Addr::new(192, 168, 1, 2));
    assert_eq!(results[0].mac, Some([0, 1, 10, 11, 12, 255]));
    assert_eq!(results[0].source, ObservationSource::NeighborTable);
    assert_eq!(results[0].observed_at, UNIX_EPOCH);
}
