use crate::module::{check_direction, Context, Module, ResetConfig, Rng};
use crate::queue::PacketQueue;

pub struct ResetModule {
    config: ResetConfig,
    rng: Rng,
}

impl ResetModule {
    pub fn new(config: ResetConfig) -> Self {
        Self { config, rng: Rng::from_time() }
    }

    pub fn config(&self) -> &ResetConfig {
        &self.config
    }

    pub fn set_config(&mut self, config: ResetConfig) {
        self.config = config;
    }
}

impl Module for ResetModule {
    fn name(&self) -> &'static str {
        "Reset"
    }

    fn enabled(&self) -> bool {
        self.config.enabled
    }

    fn set_enabled(&mut self, enabled: bool) {
        self.config.enabled = enabled;
    }

    fn stop(&mut self, _queue: &mut PacketQueue) {}

    fn process(&mut self, queue: &mut PacketQueue, _ctx: &mut Context) {
        let packets: Vec<_> = queue.drain().collect();
        for mut packet in packets {
            let hit = check_direction(
                packet.is_outbound(),
                self.config.inbound,
                self.config.outbound,
            ) && self.rng.chance(self.config.chance_pct);
            if hit {
                let _ = tcp_rst(&mut packet.bytes);
            }
            queue.push_back(packet);
        }
    }
}

/// Turns a TCP packet into an RST. Supports IPv4/IPv6. Returns true if modified.
fn tcp_rst(bytes: &mut Vec<u8>) -> bool {
    if bytes.is_empty() {
        return false;
    }
    match bytes[0] >> 4 {
        4 => rst_v4(bytes),
        6 => rst_v6(bytes),
        _ => false,
    }
}

fn rst_v4(bytes: &mut Vec<u8>) -> bool {
    if bytes.len() < 20 {
        return false;
    }
    let ihl = ((bytes[0] & 0x0f) as usize) * 4;
    if ihl < 20 || bytes.len() < ihl + 20 || bytes[9] != 6 {
        return false;
    }
    let tcp = ihl;
    let data_offset = ((bytes[tcp + 12] >> 4) as usize) * 4;
    if data_offset < 20 || bytes.len() < tcp + data_offset {
        return false;
    }
    // Keep IP+TCP headers only; set RST flag.
    bytes.truncate(tcp + data_offset);
    bytes[tcp + 13] = 0x04; // RST
    let total = bytes.len() as u16;
    bytes[2..4].copy_from_slice(&total.to_be_bytes());
    // IP checksum
    bytes[10] = 0;
    bytes[11] = 0;
    let ip_sum = checksum(&bytes[..ihl]);
    bytes[10..12].copy_from_slice(&ip_sum.to_be_bytes());
    // TCP checksum (includes pseudo-header)
    bytes[tcp + 16] = 0;
    bytes[tcp + 17] = 0;
    let tcp_len = (bytes.len() - tcp) as u16;
    let mut pseudo = Vec::with_capacity(12 + tcp_len as usize);
    pseudo.extend_from_slice(&bytes[12..20]); // src/dst
    pseudo.push(0);
    pseudo.push(6);
    pseudo.extend_from_slice(&tcp_len.to_be_bytes());
    pseudo.extend_from_slice(&bytes[tcp..]);
    let tcp_sum = checksum(&pseudo);
    bytes[tcp + 16..tcp + 18].copy_from_slice(&tcp_sum.to_be_bytes());
    true
}

fn rst_v6(bytes: &mut Vec<u8>) -> bool {
    // IPv6 fixed header is 40 bytes; next header TCP = 6.
    if bytes.len() < 60 {
        return false;
    }
    // shortcut: skips IPv6 extension headers, so reset only fires on packets where TCP is the first next header.
    if bytes[6] != 6 {
        return false;
    }
    let tcp = 40;
    let data_offset = ((bytes[tcp + 12] >> 4) as usize) * 4;
    if data_offset < 20 || bytes.len() < tcp + data_offset {
        return false;
    }
    bytes.truncate(tcp + data_offset);
    bytes[tcp + 13] = 0x04; // RST
    let payload_len = (bytes.len() - 40) as u16;
    bytes[4..6].copy_from_slice(&payload_len.to_be_bytes());
    // TCP checksum with IPv6 pseudo-header
    bytes[tcp + 16] = 0;
    bytes[tcp + 17] = 0;
    let mut pseudo = Vec::with_capacity(40 + payload_len as usize);
    pseudo.extend_from_slice(&bytes[8..40]); // src/dst
    pseudo.extend_from_slice(&(payload_len as u32).to_be_bytes());
    pseudo.extend_from_slice(&[0, 0, 0, 6]);
    pseudo.extend_from_slice(&bytes[tcp..]);
    let tcp_sum = checksum(&pseudo);
    bytes[tcp + 16..tcp + 18].copy_from_slice(&tcp_sum.to_be_bytes());
    true
}

fn checksum(data: &[u8]) -> u16 {
    let mut sum: u32 = 0;
    let mut i = 0;
    while i + 1 < data.len() {
        sum += u16::from_be_bytes([data[i], data[i + 1]]) as u32;
        i += 2;
    }
    if i < data.len() {
        sum += (data[i] as u32) << 8;
    }
    while (sum >> 16) != 0 {
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    !(sum as u16)
}
