use std::time::Instant;

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Direction {
    Inbound,
    Outbound,
}

impl Direction {
    pub fn is_outbound(self) -> bool {
        matches!(self, Direction::Outbound)
    }
}

#[derive(Debug, Clone)]
pub struct PacketMetadata {
    pub direction: Direction,
    pub timestamp: Instant,
    /// Opaque backend reinjection metadata (e.g. WINDIVERT_ADDRESS on Windows).
    pub backend_data: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct Packet {
    pub id: u64,
    pub bytes: Vec<u8>,
    pub meta: PacketMetadata,
}

impl Packet {
    pub fn new(id: u64, bytes: Vec<u8>, direction: Direction, backend_data: Vec<u8>) -> Self {
        Self {
            id,
            bytes,
            meta: PacketMetadata {
                direction,
                timestamp: Instant::now(),
                backend_data,
            },
        }
    }

    pub fn is_outbound(&self) -> bool {
        self.meta.direction.is_outbound()
    }
}
