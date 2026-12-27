use std::fmt;

use crate::packet::Packet;

#[derive(Debug)]
pub enum BackendError {
    Open(String),
    Recv(String),
    Send(String),
    Close(String),
    Unsupported(String),
}

impl fmt::Display for BackendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Open(msg) => write!(f, "failed to open backend: {msg}"),
            Self::Recv(msg) => write!(f, "failed to receive packet: {msg}"),
            Self::Send(msg) => write!(f, "failed to send packet: {msg}"),
            Self::Close(msg) => write!(f, "failed to close backend: {msg}"),
            Self::Unsupported(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for BackendError {}

pub trait PacketBackend: Send {
    fn open(&mut self, filter: &str) -> Result<(), BackendError>;
    /// Returns `Ok(None)` when the poll timed out with no packet available.
    fn recv(&mut self) -> Result<Option<Packet>, BackendError>;
    fn send(&mut self, packet: Packet) -> Result<(), BackendError>;
    fn close(&mut self) -> Result<(), BackendError>;
}
