use crate::module::{check_direction, Context, DropConfig, Module, Rng};
use crate::queue::PacketQueue;

pub struct DropModule {
    config: DropConfig,
    rng: Rng,
}

impl DropModule {
    pub fn new(config: DropConfig) -> Self {
        Self {
            config,
            rng: Rng::from_time(),
        }
    }

    pub fn config(&self) -> &DropConfig {
        &self.config
    }

    pub fn set_config(&mut self, config: DropConfig) {
        self.config = config;
    }
}

impl Module for DropModule {
    fn name(&self) -> &'static str {
        "Drop"
    }

    fn enabled(&self) -> bool {
        self.config.enabled
    }

    fn set_enabled(&mut self, enabled: bool) {
        self.config.enabled = enabled;
    }

    fn stop(&mut self, _queue: &mut PacketQueue) {}

    fn process(&mut self, queue: &mut PacketQueue, ctx: &mut Context) {
        let config = &self.config;
        let rng = &mut self.rng;
        let mut dropped = 0u64;
        queue.retain(|packet| {
            if check_direction(
                packet.is_outbound(),
                config.inbound,
                config.outbound,
            ) && rng.chance(config.chance_pct)
            {
                dropped += 1;
                false
            } else {
                true
            }
        });
        ctx.stats.dropped += dropped;
    }
}
