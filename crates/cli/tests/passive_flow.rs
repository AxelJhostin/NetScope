use std::sync::atomic::{AtomicBool, Ordering};
use std::time::UNIX_EPOCH;

use netscope_application::discovery::discover;
use netscope_cli::{select_scope, PassiveSession};
use netscope_network::macos::{parse_interfaces, MacOsNeighbors};

#[test]
fn simulated_macos_session_filters_and_cancels_without_system_commands() {
    let interfaces = parse_interfaces(
        "en0: flags=8863<UP,BROADCAST,RUNNING> mtu 1500\n\tinet 192.168.1.1 netmask 0xffffff00\n",
    );
    let scope = select_scope(&interfaces, "en0", "192.168.1.1", "192.168.1.0/29").unwrap();
    let session = PassiveSession::confirm(scope, "SI").unwrap();
    assert!(session.interface_is_current(&interfaces));
    let adapter = MacOsNeighbors::from_output(
        "? (192.168.1.1) at 0:1:2:3:4:5 on en0 ifscope [ethernet]\n? (192.168.1.2) at 0:1:2:3:4:6 on en0 ifscope [ethernet]\n? (192.168.1.3) at 0:1:2:3:4:7 on en1 ifscope [ethernet]\n",
        session.scope(),
        UNIX_EPOCH,
    );
    let cancelled = AtomicBool::new(false);
    let result = discover(&adapter, session.scope(), 10, &cancelled, |_, flag| {
        flag.store(true, Ordering::SeqCst);
    })
    .unwrap();
    assert!(result.cancelled);
    assert_eq!(result.observations.len(), 1);
    assert_eq!(
        result.observations[0].ip,
        std::net::Ipv4Addr::new(192, 168, 1, 1)
    );
}
