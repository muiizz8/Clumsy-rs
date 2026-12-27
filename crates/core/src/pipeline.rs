use crate::module::{Context, Module, ModuleConfig, ModuleSettings};
use crate::modules::{
    bandwidth::BandwidthModule, drop::DropModule, duplicate::DuplicateModule, lag::LagModule,
    out_of_order::OutOfOrderModule, reset::ResetModule, tamper::TamperModule,
    throttle::ThrottleModule,
};
use crate::queue::PacketQueue;

const N: usize = 8;

pub struct Pipeline {
    // Fixed execution order preserved from clumsy:
    // Lag -> Drop -> Throttle -> Duplicate -> OutOfOrder -> Tamper -> Reset -> Bandwidth.
    lag: LagModule,
    drop: DropModule,
    throttle: ThrottleModule,
    duplicate: DuplicateModule,
    out_of_order: OutOfOrderModule,
    tamper: TamperModule,
    reset: ResetModule,
    bandwidth: BandwidthModule,
    active: [bool; N],
}

impl Pipeline {
    pub fn new(config: &ModuleConfig) -> Self {
        Self {
            lag: LagModule::new(config.lag),
            drop: DropModule::new(config.drop),
            throttle: ThrottleModule::new(config.throttle),
            duplicate: DuplicateModule::new(config.duplicate),
            out_of_order: OutOfOrderModule::new(config.out_of_order),
            tamper: TamperModule::new(config.tamper),
            reset: ResetModule::new(config.reset),
            bandwidth: BandwidthModule::new(config.bandwidth),
            active: [false; N],
        }
    }

    pub fn config(&self) -> ModuleConfig {
        ModuleConfig {
            lag: *self.lag.config(),
            drop: *self.drop.config(),
            throttle: *self.throttle.config(),
            duplicate: *self.duplicate.config(),
            out_of_order: *self.out_of_order.config(),
            tamper: *self.tamper.config(),
            reset: *self.reset.config(),
            bandwidth: *self.bandwidth.config(),
        }
    }

    pub fn apply(&mut self, settings: ModuleSettings) {
        match settings {
            ModuleSettings::Lag(config) => self.lag.set_config(config),
            ModuleSettings::Drop(config) => self.drop.set_config(config),
            ModuleSettings::Throttle(config) => self.throttle.set_config(config),
            ModuleSettings::Duplicate(config) => self.duplicate.set_config(config),
            ModuleSettings::OutOfOrder(config) => self.out_of_order.set_config(config),
            ModuleSettings::Tamper(config) => self.tamper.set_config(config),
            ModuleSettings::Reset(config) => self.reset.set_config(config),
            ModuleSettings::Bandwidth(config) => self.bandwidth.set_config(config),
        }
    }

    pub fn process(&mut self, queue: &mut PacketQueue, ctx: &mut Context) {
        let Self {
            lag,
            drop,
            throttle,
            duplicate,
            out_of_order,
            tamper,
            reset,
            bandwidth,
            active,
        } = self;
        let mut modules: [&mut dyn Module; N] = [
            lag,
            drop,
            throttle,
            duplicate,
            out_of_order,
            tamper,
            reset,
            bandwidth,
        ];

        for (i, module) in modules.iter_mut().enumerate() {
            let enabled = module.enabled();
            if enabled && !active[i] {
                module.start();
            } else if !enabled && active[i] {
                module.stop(queue);
            }
            active[i] = enabled;
            if enabled {
                module.process(queue, ctx);
            }
        }
        ctx.stats.delayed = modules.iter().map(|module| module.pending() as u64).sum();
    }

    pub fn shutdown(&mut self, queue: &mut PacketQueue) {
        let Self {
            lag,
            drop,
            throttle,
            duplicate,
            out_of_order,
            tamper,
            reset,
            bandwidth,
            active,
        } = self;
        let modules: [&mut dyn Module; N] = [
            lag,
            drop,
            throttle,
            duplicate,
            out_of_order,
            tamper,
            reset,
            bandwidth,
        ];
        for (i, module) in modules.into_iter().enumerate() {
            if active[i] {
                module.stop(queue);
                active[i] = false;
            }
        }
    }
}
