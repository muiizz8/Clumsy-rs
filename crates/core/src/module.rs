use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::{queue::PacketQueue, stats::Stats};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LagConfig {
    pub enabled: bool,
    pub inbound: bool,
    pub outbound: bool,
    pub delay_ms: u32,
}

impl Default for LagConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            inbound: true,
            outbound: true,
            delay_ms: 50,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DropConfig {
    pub enabled: bool,
    pub inbound: bool,
    pub outbound: bool,
    pub chance_pct: f64,
}

impl Default for DropConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            inbound: true,
            outbound: true,
            chance_pct: 10.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ThrottleConfig {
    pub enabled: bool,
    pub inbound: bool,
    pub outbound: bool,
    pub chance_pct: f64,
    pub frame_ms: u32,
    pub drop_throttled: bool,
}

impl Default for ThrottleConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            inbound: true,
            outbound: true,
            chance_pct: 10.0,
            frame_ms: 30,
            drop_throttled: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DuplicateConfig {
    pub enabled: bool,
    pub inbound: bool,
    pub outbound: bool,
    pub chance_pct: f64,
    pub copies: u32,
}

impl Default for DuplicateConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            inbound: true,
            outbound: true,
            chance_pct: 10.0,
            copies: 1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct OutOfOrderConfig {
    pub enabled: bool,
    pub inbound: bool,
    pub outbound: bool,
    pub chance_pct: f64,
}

impl Default for OutOfOrderConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            inbound: true,
            outbound: true,
            chance_pct: 10.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TamperConfig {
    pub enabled: bool,
    pub inbound: bool,
    pub outbound: bool,
    pub chance_pct: f64,
}

impl Default for TamperConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            inbound: true,
            outbound: true,
            chance_pct: 10.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ResetConfig {
    pub enabled: bool,
    pub inbound: bool,
    pub outbound: bool,
    pub chance_pct: f64,
}

impl Default for ResetConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            inbound: true,
            outbound: true,
            chance_pct: 10.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BandwidthConfig {
    pub enabled: bool,
    pub inbound: bool,
    pub outbound: bool,
    pub limit_kbps: u32,
}

impl Default for BandwidthConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            inbound: true,
            outbound: true,
            limit_kbps: 256,
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ModuleConfig {
    pub lag: LagConfig,
    pub drop: DropConfig,
    pub throttle: ThrottleConfig,
    pub duplicate: DuplicateConfig,
    pub out_of_order: OutOfOrderConfig,
    pub tamper: TamperConfig,
    pub reset: ResetConfig,
    pub bandwidth: BandwidthConfig,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(tag = "module", rename_all = "snake_case")]
pub enum ModuleSettings {
    Lag(LagConfig),
    Drop(DropConfig),
    Throttle(ThrottleConfig),
    Duplicate(DuplicateConfig),
    OutOfOrder(OutOfOrderConfig),
    Tamper(TamperConfig),
    Reset(ResetConfig),
    Bandwidth(BandwidthConfig),
}

pub struct Context<'a> {
    pub now: Instant,
    pub stats: &'a mut Stats,
}

pub trait Module: Send {
    fn name(&self) -> &'static str;
    fn enabled(&self) -> bool;
    fn set_enabled(&mut self, enabled: bool);
    fn start(&mut self) {}
    /// Called when the module is disabled; held packets must be returned to `queue`.
    fn stop(&mut self, queue: &mut PacketQueue);
    fn process(&mut self, queue: &mut PacketQueue, ctx: &mut Context);
    fn pending(&self) -> usize {
        0
    }
}

pub(crate) fn check_direction(
    outbound: bool,
    handle_inbound: bool,
    handle_outbound: bool,
) -> bool {
    (handle_inbound && !outbound) || (handle_outbound && outbound)
}

/// Small deterministic PRNG matching clumsy's 1/10000 chance granularity.
pub(crate) struct Rng(u64);

impl Rng {
    pub fn from_time() -> Self {
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos() as u64;
        Self(seed | 1)
    }

    pub fn chance(&mut self, chance_pct: f64) -> bool {
        let threshold = (chance_pct.clamp(0.0, 100.0) * 100.0).round() as u32;
        threshold > 0 && (self.next_u32() % 10_000) < threshold
    }

    pub(crate) fn next_usize(&mut self, upper: usize) -> usize {
        if upper == 0 {
            return 0;
        }
        (self.next_u32() as usize) % upper
    }

    fn next_u32(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        (x >> 32) as u32
    }
}
