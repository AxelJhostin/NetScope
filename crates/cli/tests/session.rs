use netscope_cli::{select_scope, PassiveSession};
use netscope_domain::InterfaceIpv4;

fn interface() -> InterfaceIpv4 {
    InterfaceIpv4 {
        id: "en0".into(),
        address: [192, 168, 1, 5].into(),
        prefix: 24,
    }
}

#[test]
fn session_requires_confirmation_and_matching_interface() {
    let interfaces = vec![interface()];
    let scope = select_scope(&interfaces, "en0", "192.168.1.5", "192.168.1.0/24").unwrap();
    assert!(PassiveSession::confirm(scope.clone(), "no").is_none());
    let session = PassiveSession::confirm(scope, "SI\n").unwrap();
    assert!(session.interface_is_current(&interfaces));
    let mut changed = interface();
    changed.prefix = 25;
    assert!(!session.interface_is_current(&[changed]));
    assert!(!session.interface_is_current(&[]));
    assert!(select_scope(&interfaces, "en1", "192.168.1.5", "192.168.1.0/24").is_err());
    assert!(select_scope(&interfaces, "en0", "192.168.1.5", "192.168.2.0/24").is_err());
    assert!(select_scope(
        &[interface(), interface()],
        "en0",
        "192.168.1.5",
        "192.168.1.0/24"
    )
    .is_err());
}
