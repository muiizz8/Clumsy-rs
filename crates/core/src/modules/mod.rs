pub mod bandwidth;
pub mod drop;
pub mod duplicate;
pub mod lag;
pub mod out_of_order;
pub mod reset;
pub mod tamper;
pub mod throttle;

use crate::module::{Module, ModuleConfig};

/// Fixed execution order preserved from clumsy.
pub fn build_modules(config: &ModuleConfig) -> Vec<Box<dyn Module>> {
    vec![
        Box::new(lag::LagModule::new(config.lag)),
        Box::new(drop::DropModule::new(config.drop)),
        Box::new(throttle::ThrottleModule::new(config.throttle)),
        Box::new(duplicate::DuplicateModule::new(config.duplicate)),
        Box::new(out_of_order::OutOfOrderModule::new(config.out_of_order)),
        Box::new(tamper::TamperModule::new(config.tamper)),
        Box::new(reset::ResetModule::new(config.reset)),
        Box::new(bandwidth::BandwidthModule::new(config.bandwidth)),
    ]
}
