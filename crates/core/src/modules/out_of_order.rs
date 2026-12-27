use std::collections::VecDeque;

use crate::module::{check_direction, Context, Module, OutOfOrderConfig, Rng};
use crate::packet::Packet;
use crate::queue::PacketQueue;

const MAX_HELD: usize = 64;

pub struct OutOfOrderModule {
    config: OutOfOrderConfig,
    rng: Rng,
    buffer: VecDeque<Packet>,
}

impl OutOfOrderModule {
    pub fn new(config: OutOfOrderConfig) -> Self {
        Self {
            config,
            rng: Rng::from_time(),
            buffer: VecDeque::new(),
        }
    }

    pub fn config(&self) -> &OutOfOrderConfig {
        &self.config
    }

    pub fn set_config(&mut self, config: OutOfOrderConfig) {
        self.config = config;
    }

    fn flush_in_order(&mut self, queue: &mut PacketQueue) {
        while let Some(packet) = self.buffer.pop_front() {
            queue.push_back(packet);
        }
    }

    fn flush_reversed(&mut self, queue: &mut PacketQueue) {
        while let Some(packet) = self.buffer.pop_back() {
            queue.push_back(packet);
        }
    }
}

impl Module for OutOfOrderModule {
    fn name(&self) -> &'static str {
        "Out of order"
    }

    fn enabled(&self) -> bool {
        self.config.enabled
    }

    fn set_enabled(&mut self, enabled: bool) {
        self.config.enabled = enabled;
    }

    fn stop(&mut self, queue: &mut PacketQueue) {
        self.flush_in_order(queue);
    }

    fn process(&mut self, queue: &mut PacketQueue, _ctx: &mut Context) {
        let packets: Vec<_> = queue.drain().collect();
        for packet in packets {
            let hold = self.buffer.len() < MAX_HELD
                && check_direction(
                    packet.is_outbound(),
                    self.config.inbound,
                    self.config.outbound,
                )
                && self.rng.chance(self.config.chance_pct);
            if hold {
                self.buffer.push_back(packet);
            } else {
                queue.push_back(packet);
            }
        }

        if self.buffer.len() >= 2 {
            self.flush_reversed(queue);
        } else if self.buffer.len() >= MAX_HELD {
            self.flush_in_order(queue);
        }
    }

    fn pending(&self) -> usize {
        self.buffer.len()
    }
}
