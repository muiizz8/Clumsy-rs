use crate::module::{check_direction, Context, Module, Rng, TamperConfig};
use crate::queue::PacketQueue;

pub struct TamperModule {
    config: TamperConfig,
    rng: Rng,
}

impl TamperModule {
    pub fn new(config: TamperConfig) -> Self {
        Self { config, rng: Rng::from_time() }
    }

    pub fn config(&self) -> &TamperConfig {
        &self.config
    }

    pub fn set_config(&mut self, config: TamperConfig) {
        self.config = config;
    }
}

impl Module for TamperModule {
    fn name(&self) -> &'static str {
        "Tamper"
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
            let hit = !packet.bytes.is_empty()
                && check_direction(
                    packet.is_outbound(),
                    self.config.inbound,
                    self.config.outbound,
                )
                && self.rng.chance(self.config.chance_pct);
            if hit {
                let idx = self.rng.next_usize(packet.bytes.len());
                packet.bytes[idx] ^= 0xFF;
            }
            queue.push_back(packet);
        }
    }
}
