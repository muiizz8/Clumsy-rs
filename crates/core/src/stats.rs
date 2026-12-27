use serde::Serialize;

#[derive(Debug, Default, Clone, Copy, Serialize)]
pub struct Stats {
    pub received: u64,
    pub sent: u64,
    pub dropped: u64,
    /// Packets currently held by impairment modules.
    pub delayed: u64,
    pub send_errors: u64,
}
