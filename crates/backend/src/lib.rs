pub use clumsy_core::{BackendError, PacketBackend};

#[cfg(windows)]
pub mod windows;
#[cfg(windows)]
pub use windows::WinDivertBackend;

#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(target_os = "linux")]
pub use linux::NfqueueBackend;

/// Placeholder on platforms without a packet capture backend.
/// macOS Network Extension / PF support is a separate future milestone.
#[cfg(not(any(windows, target_os = "linux")))]
pub struct UnsupportedBackend;

#[cfg(not(any(windows, target_os = "linux")))]
impl PacketBackend for UnsupportedBackend {
    fn open(&mut self, _filter: &str) -> Result<(), BackendError> {
        Err(BackendError::Unsupported(
            "Packet capture is currently supported on Windows (WinDivert) and Linux (NFQUEUE) only".to_owned(),
        ))
    }

    fn recv(&mut self) -> Result<Option<clumsy_core::Packet>, BackendError> {
        Err(BackendError::Unsupported(
            "Packet capture is currently supported on Windows (WinDivert) and Linux (NFQUEUE) only".to_owned(),
        ))
    }

    fn send(&mut self, _packet: clumsy_core::Packet) -> Result<(), BackendError> {
        Err(BackendError::Unsupported(
            "Packet capture is currently supported on Windows (WinDivert) and Linux (NFQUEUE) only".to_owned(),
        ))
    }

    fn close(&mut self) -> Result<(), BackendError> {
        Ok(())
    }
}
