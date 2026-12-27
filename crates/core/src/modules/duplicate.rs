use crate::module::{check_direction, Context, DuplicateConfig, Module, Rng};
use crate::queue::PacketQueue;

pub struct DuplicateModule {
    config: DuplicateConfig,
    rng: Rng,
}

impl DuplicateModule {
    pub fn new(config: DuplicateConfig) -> Self {
        Self { config, rng: Rng::from_time() }
    }

    pub fn config(&self) -> &DuplicateConfig {
        &self.config
    }

    pub fn set_config(&mut self, config: DuplicateConfig) {
        self.config = config;
    }
}

impl Module for DuplicateModule {
    fn name(&self) -> &'static str {
        "Duplicate"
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
        for packet in packets {
            let dup = check_direction(
                packet.is_outbound(),
                self.config.inbound,
                self.config.outbound,
            ) && self.rng.chance(self.config.chance_pct);
            queue.push_back(packet.clone());
            if dup {
                for _ in 0..self.config.copies {
                    queue.push_back(packet.clone());
                }
            }
        }
    }
}
