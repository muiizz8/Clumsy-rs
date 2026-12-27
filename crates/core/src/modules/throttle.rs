use std::collections::VecDeque;
use std::time::Instant;

use crate::module::{check_direction, Context, Module, Rng, ThrottleConfig};
use crate::packet::Packet;
use crate::queue::PacketQueue;

const KEEP_AT_MOST: usize = 1000;

pub struct ThrottleModule {
    config: ThrottleConfig,
    /// Oldest at front, newest at back.
    buffer: VecDeque<Packet>,
    start: Option<Instant>,
    rng: Rng,
}

impl ThrottleModule {
    pub fn new(config: ThrottleConfig) -> Self {
        Self {
            config,
            buffer: VecDeque::new(),
            start: None,
            rng: Rng::from_time(),
        }
    }

    pub fn config(&self) -> &ThrottleConfig {
        &self.config
    }

    pub fn set_config(&mut self, config: ThrottleConfig) {
        self.config = config;
    }

    fn release(&mut self, queue: &mut PacketQueue) {
        // Buffer front holds the oldest packet; release oldest first (FIFO).
        while let Some(packet) = self.buffer.pop_front() {
            queue.push_back(packet);
        }
        self.start = None;
    }
}

impl Module for ThrottleModule {
    fn name(&self) -> &'static str {
        "Throttle"
    }

    fn enabled(&self) -> bool {
        self.config.enabled
    }

    fn set_enabled(&mut self, enabled: bool) {
        self.config.enabled = enabled;
    }

    fn start(&mut self) {
        self.buffer.clear();
        self.start = None;
    }

    fn stop(&mut self, queue: &mut PacketQueue) {
        self.release(queue);
    }

    fn process(&mut self, queue: &mut PacketQueue, ctx: &mut Context) {
        if self.start.is_none() {
            if queue.is_empty() || !self.rng.chance(self.config.chance_pct) {
                return;
            }
            self.start = Some(ctx.now);
        }

        let picked = queue.take_matching_from_back(
            KEEP_AT_MOST.saturating_sub(self.buffer.len()),
            |packet| {
                check_direction(
                    packet.is_outbound(),
                    self.config.inbound,
                    self.config.outbound,
                )
            },
        );
        for packet in picked {
            self.buffer.push_front(packet);
        }

        let elapsed_ms = ctx
            .now
            .saturating_duration_since(self.start.expect("start is set"))
            .as_millis();
        if self.buffer.len() >= KEEP_AT_MOST || elapsed_ms > u128::from(self.config.frame_ms) {
            if self.config.drop_throttled {
                ctx.stats.dropped += self.buffer.len() as u64;
                self.buffer.clear();
            } else {
                self.release(queue);
            }
            self.start = None;
        }
    }

    fn pending(&self) -> usize {
        self.buffer.len()
    }
}
