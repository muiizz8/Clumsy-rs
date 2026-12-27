#![cfg(target_os = "linux")]

use clumsy_backend::{BackendError, NfqueueBackend};
use clumsy_core::{Engine, ModuleConfig};

#[test]
fn core_engine_uses_linux_backend_through_shared_trait() {
    fn assert_packet_backend<B: clumsy_core::PacketBackend>() {}
    assert_packet_backend::<NfqueueBackend>();

    // Invalid filter fails in the backend before any privileges are needed,
    // proving Engine drives the Linux backend through the same abstraction.
    let err = match Engine::start(
        "outbound and ip",
        ModuleConfig::default(),
        NfqueueBackend::new(),
    ) {
        Ok(_) => panic!("WinDivert filter should not be valid on Linux"),
        Err(err) => err,
    };
    assert!(matches!(err, BackendError::Open(_)));
    assert!(err.to_string().contains("nftables"));
}
