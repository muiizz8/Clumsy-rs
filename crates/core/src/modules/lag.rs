use std::collections::VecDeque;
use std::time::Duration;

use crate::module::{check_direction, Context, LagConfig, Module};
use crate::packet::Packet;
use crate::queue::PacketQueue;

const KEEP_AT_MOST: usize = 2000;
const FLUSH_WHEN_FULL: usize = 800;

pub struct LagModule {
    config: LagConfig,
    /// Oldest at front, newest at back.
    buffer: VecDeque<Packet>,
}

impl LagModule {
    pub fn new(config: LagConfig) -> Self {
        Self {
            config,
            buffer: VecDeque::new(),
        }
    }

    pub fn config(&self) -> &LagConfig {
        &self.config
    }

    pub fn set_config(&mut self, config: LagConfig) {
        self.config = config;
    }

    fn flush(&mut self, queue: &mut PacketQueue, count: usize) -> usize {
        let mut flushed = 0;
        while flushed < count {
            match self.buffer.pop_back() {
                Some(packet) => {
                    queue.push_front(packet);
                    flushed += 1;
                }
                None => break,
            }
        }
        flushed
    }
}

impl Module for LagModule {
    fn name(&self) -> &'static str {
        "Lag"
    }

    fn enabled(&self) -> bool {
        self.config.enabled
    }

    fn set_enabled(&mut self, enabled: bool) {
        self.config.enabled = enabled;
    }

    fn stop(&mut self, queue: &mut PacketQueue) {
        let count = self.buffer.len();
        self.flush(queue, count);
    }

    fn process(&mut self, queue: &mut PacketQueue, ctx: &mut Context) {
        let picked = queue.take_matching_from_back(
            KEEP_AT_MOST.saturating_sub(self.buffer.len()),
            |packet| check_direction(packet.is_outbound(), self.config.inbound, self.config.outbound),
        );
        for mut packet in picked {
            packet.meta.timestamp = ctx.now;
            self.buffer.push_front(packet);
        }

        let delay = Duration::from_millis(u64::from(self.config.delay_ms));
        while let Some(packet) = self.buffer.back() {
            if ctx.now > packet.meta.timestamp + delay {
                let packet = self.buffer.pop_back().expect("buffer is non-empty");
                queue.push_front(packet);
            } else {
                break;
            }
        }

        if self.buffer.len() >= KEEP_AT_MOST {
            self.flush(queue, FLUSH_WHEN_FULL);
        }
    }

    fn pending(&self) -> usize {
        self.buffer.len()
    }
}
