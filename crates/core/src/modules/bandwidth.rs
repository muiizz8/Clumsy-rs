use std::collections::VecDeque;
use std::time::Instant;

use crate::module::{check_direction, BandwidthConfig, Context, Module};
use crate::packet::Packet;
use crate::queue::PacketQueue;

const MAX_HELD: usize = 2000;

pub struct BandwidthModule {
    config: BandwidthConfig,
    buffer: VecDeque<Packet>,
    budget_bytes: f64,
    last: Option<Instant>,
}

impl BandwidthModule {
    pub fn new(config: BandwidthConfig) -> Self {
        Self {
            config,
            buffer: VecDeque::new(),
            budget_bytes: 0.0,
            last: None,
        }
    }

    pub fn config(&self) -> &BandwidthConfig {
        &self.config
    }

    pub fn set_config(&mut self, config: BandwidthConfig) {
        self.config = config;
    }

    fn flush(&mut self, queue: &mut PacketQueue) {
        while let Some(packet) = self.buffer.pop_front() {
            queue.push_back(packet);
        }
    }
}

impl Module for BandwidthModule {
    fn name(&self) -> &'static str {
        "Bandwidth"
    }

    fn enabled(&self) -> bool {
        self.config.enabled
    }

    fn set_enabled(&mut self, enabled: bool) {
        self.config.enabled = enabled;
    }

    fn stop(&mut self, queue: &mut PacketQueue) {
        self.flush(queue);
        self.last = None;
        self.budget_bytes = 0.0;
    }

    fn process(&mut self, queue: &mut PacketQueue, ctx: &mut Context) {
        let rate_bytes_per_sec = (self.config.limit_kbps.max(1) as f64) * 1000.0 / 8.0;
        let cap = rate_bytes_per_sec; // 1 second burst cap

        if let Some(last) = self.last {
            let elapsed = ctx.now.saturating_duration_since(last).as_secs_f64();
            self.budget_bytes = (self.budget_bytes + elapsed * rate_bytes_per_sec).min(cap);
        } else {
            self.budget_bytes = cap;
        }
        self.last = Some(ctx.now);

        let packets: Vec<_> = queue.drain().collect();
        for packet in packets {
            let matches = check_direction(
                packet.is_outbound(),
                self.config.inbound,
                self.config.outbound,
            );
            if matches && self.buffer.len() < MAX_HELD {
                self.buffer.push_back(packet);
            } else {
                queue.push_back(packet);
            }
        }

        while let Some(front) = self.buffer.front() {
            let size = front.bytes.len() as f64;
            if self.budget_bytes < size && self.budget_bytes < cap {
                // Not enough budget yet (and we didn't just get a full refill).
                break;
            }
            self.budget_bytes -= size;
            let packet = self.buffer.pop_front().expect("front exists");
            queue.push_back(packet);
            if self.budget_bytes <= 0.0 {
                break;
            }
        }
    }

    fn pending(&self) -> usize {
        self.buffer.len()
    }
}
