use std::collections::VecDeque;
use std::time::{Duration, Instant};

use clumsy_core::{
    BackendError, BandwidthConfig, Context, Direction, DropConfig, DuplicateConfig, Engine,
    LagConfig, Module, ModuleConfig, ModuleSettings, OutOfOrderConfig, Packet, PacketBackend,
    Pipeline, PacketQueue, ResetConfig, Stats, TamperConfig, ThrottleConfig,
};

fn packet(id: u64, outbound: bool) -> Packet {
    Packet::new(
        id,
        vec![id as u8],
        if outbound {
            Direction::Outbound
        } else {
            Direction::Inbound
        },
        vec![],
    )
}

fn ids(queue: &PacketQueue) -> Vec<u64> {
    queue.iter().map(|p| p.id).collect()
}

fn drain_ids(queue: &mut PacketQueue) -> Vec<u64> {
    queue.drain().map(|p| p.id).collect()
}

#[test]
fn queue_preserves_order_and_filters() {
    let mut queue = PacketQueue::new();
    for id in 1..=4 {
        queue.push_back(packet(id, true));
    }
    assert_eq!(queue.len(), 4);

    let taken = queue.take_matching_from_back(2, |p| p.id % 2 == 0);
    assert_eq!(taken.iter().map(|p| p.id).collect::<Vec<_>>(), vec![4, 2]);
    queue.retain(|p| p.id != 1);
    assert_eq!(ids(&queue), vec![3]);
}

#[test]
fn lag_holds_then_releases_in_order_and_flushes_on_stop() {
    let config = LagConfig {
        enabled: true,
        delay_ms: 100,
        ..Default::default()
    };
    let mut lag = clumsy_core::modules::lag::LagModule::new(config);
    let mut queue = PacketQueue::new();
    queue.push_back(packet(1, true));
    queue.push_back(packet(2, false));

    let t0 = Instant::now();
    let mut stats = Stats::default();
    lag.process(&mut queue, &mut Context { now: t0, stats: &mut stats });
    assert_eq!(lag.pending(), 2);
    assert!(queue.is_empty());

    lag.process(
        &mut queue,
        &mut Context {
            now: t0 + Duration::from_millis(50),
            stats: &mut stats,
        },
    );
    assert_eq!(lag.pending(), 2);

    lag.process(
        &mut queue,
        &mut Context {
            now: t0 + Duration::from_millis(101),
            stats: &mut stats,
        },
    );
    assert_eq!(lag.pending(), 0);
    assert_eq!(drain_ids(&mut queue), vec![1, 2]);

    queue.push_back(packet(3, true));
    lag.process(&mut queue, &mut Context { now: t0 + Duration::from_millis(200), stats: &mut stats });
    lag.stop(&mut queue);
    assert_eq!(lag.pending(), 0);
    assert_eq!(ids(&queue), vec![3]);
}

#[test]
fn lag_respects_direction() {
    let mut lag = clumsy_core::modules::lag::LagModule::new(LagConfig {
        enabled: true,
        delay_ms: 100,
        inbound: false,
        outbound: true,
        ..Default::default()
    });
    let mut queue = PacketQueue::new();
    queue.push_back(packet(1, false));
    queue.push_back(packet(2, true));
    let mut stats = Stats::default();
    lag.process(&mut queue, &mut Context { now: Instant::now(), stats: &mut stats });
    assert_eq!(lag.pending(), 1);
    assert_eq!(ids(&queue), vec![1]);
}

#[test]
fn drop_respects_chance_and_direction() {
    let mut drop = clumsy_core::modules::drop::DropModule::new(DropConfig {
        enabled: true,
        inbound: false,
        outbound: true,
        chance_pct: 100.0,
        ..Default::default()
    });
    let mut queue = PacketQueue::new();
    for (id, outbound) in [(1, false), (2, true), (3, false), (4, true)] {
        queue.push_back(packet(id, outbound));
    }
    let mut stats = Stats::default();
    drop.process(&mut queue, &mut Context { now: Instant::now(), stats: &mut stats });
    assert_eq!(drain_ids(&mut queue), vec![1, 3]);
    assert_eq!(stats.dropped, 2);

    drop.set_config(DropConfig {
        chance_pct: 0.0,
        ..*drop.config()
    });
    queue.push_back(packet(5, true));
    drop.process(&mut queue, &mut Context { now: Instant::now(), stats: &mut stats });
    assert_eq!(ids(&queue), vec![5]);
    assert_eq!(stats.dropped, 2);
}

#[test]
fn throttle_buffers_for_frame_then_releases_or_drops() {
    let mut throttle = clumsy_core::modules::throttle::ThrottleModule::new(ThrottleConfig {
        enabled: true,
        chance_pct: 100.0,
        frame_ms: 50,
        drop_throttled: false,
        ..Default::default()
    });
    let mut queue = PacketQueue::new();
    queue.push_back(packet(1, true));
    queue.push_back(packet(2, false));
    let t0 = Instant::now();
    let mut stats = Stats::default();

    throttle.process(&mut queue, &mut Context { now: t0, stats: &mut stats });
    assert_eq!(throttle.pending(), 2);
    assert!(queue.is_empty());

    throttle.process(
        &mut queue,
        &mut Context {
            now: t0 + Duration::from_millis(51),
            stats: &mut stats,
        },
    );
    assert_eq!(throttle.pending(), 0);
    assert_eq!(drain_ids(&mut queue), vec![1, 2]);

    throttle.set_config(ThrottleConfig {
        drop_throttled: true,
        ..*throttle.config()
    });
    queue.push_back(packet(3, true));
    throttle.process(
        &mut queue,
        &mut Context {
            now: t0 + Duration::from_millis(100),
            stats: &mut stats,
        },
    );
    throttle.process(
        &mut queue,
        &mut Context {
            now: t0 + Duration::from_millis(200),
            stats: &mut stats,
        },
    );
    assert_eq!(throttle.pending(), 0);
    assert!(queue.is_empty());
    assert_eq!(stats.dropped, 1);
}

#[test]
fn pipeline_runs_modules_in_clumsy_order() {
    let config = ModuleConfig {
        lag: LagConfig {
            enabled: true,
            delay_ms: 100,
            ..Default::default()
        },
        drop: DropConfig {
            enabled: true,
            inbound: false,
            outbound: true,
            chance_pct: 100.0,
            ..Default::default()
        },
        throttle: ThrottleConfig {
            enabled: true,
            chance_pct: 0.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut pipeline = Pipeline::new(&config);
    let mut queue = PacketQueue::new();
    queue.push_back(packet(1, true));
    queue.push_back(packet(2, false));
    let t0 = Instant::now();
    let mut stats = Stats::default();

    // Lag picks up both packets before Drop sees them.
    pipeline.process(&mut queue, &mut Context { now: t0, stats: &mut stats });
    assert_eq!(stats.delayed, 2);
    assert!(queue.is_empty());

    // Lag releases them; Drop then removes the outbound one.
    pipeline.process(
        &mut queue,
        &mut Context {
            now: t0 + Duration::from_millis(101),
            stats: &mut stats,
        },
    );
    assert_eq!(stats.dropped, 1);
    assert_eq!(ids(&queue), vec![2]);

    pipeline.apply(ModuleSettings::Drop(DropConfig {
        enabled: false,
        ..config.drop
    }));
    pipeline.apply(ModuleSettings::Lag(LagConfig {
        enabled: false,
        ..config.lag
    }));
    queue.push_back(packet(3, true));
    pipeline.process(&mut queue, &mut Context { now: t0 + Duration::from_millis(150), stats: &mut stats });
    assert_eq!(ids(&queue), vec![2, 3]);
}

#[derive(Default)]
struct MockBackend {
    incoming: VecDeque<Packet>,
    sent: Vec<Packet>,
}

impl PacketBackend for MockBackend {
    fn open(&mut self, _filter: &str) -> Result<(), BackendError> {
        Ok(())
    }

    fn recv(&mut self) -> Result<Option<Packet>, BackendError> {
        match self.incoming.pop_front() {
            Some(packet) => Ok(Some(packet)),
            None => {
                std::thread::yield_now();
                Ok(None)
            }
        }
    }

    fn send(&mut self, packet: Packet) -> Result<(), BackendError> {
        self.sent.push(packet);
        Ok(())
    }

    fn close(&mut self) -> Result<(), BackendError> {
        Ok(())
    }
}

#[test]
fn engine_round_trips_and_flushes_held_packets_on_stop() {
    let mut backend = MockBackend::default();
    backend.incoming.push_back(packet(1, true));
    backend.incoming.push_back(packet(2, false));

    let config = ModuleConfig {
        lag: LagConfig {
            enabled: true,
            delay_ms: 60_000,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut engine = Engine::start("outbound", config, backend).expect("engine starts");

    let deadline = Instant::now() + Duration::from_secs(2);
    while engine.stats().delayed < 2 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(engine.stats().received, 2);
    assert_eq!(engine.stats().delayed, 2);
    assert_eq!(engine.stats().sent, 0);

    engine.apply(ModuleSettings::Lag(LagConfig {
        enabled: false,
        ..config.lag
    }));
    while engine.stats().sent < 2 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(engine.stats().sent, 2);
    assert_eq!(engine.stats().delayed, 0);

    engine.stop().expect("engine stops cleanly").expect_no_error();
}

#[test]
fn module_settings_match_ui_payload() {
    let lag: ModuleSettings = serde_json::from_str(
        r#"{"module":"lag","enabled":true,"inbound":true,"outbound":false,"delay_ms":50}"#,
    )
    .unwrap();
    let ModuleSettings::Lag(lag) = lag else {
        panic!("expected lag settings");
    };
    assert_eq!(
        lag,
        LagConfig {
            enabled: true,
            outbound: false,
            ..LagConfig::default()
        }
    );

    let throttle: ModuleSettings = serde_json::from_str(
        r#"{"module":"throttle","enabled":true,"inbound":true,"outbound":true,"chance_pct":25,"frame_ms":30,"drop_throttled":true}"#,
    )
    .unwrap();
    let ModuleSettings::Throttle(throttle) = throttle else {
        panic!("expected throttle settings");
    };
    assert_eq!(
        throttle,
        ThrottleConfig {
            enabled: true,
            chance_pct: 25.0,
            drop_throttled: true,
            ..ThrottleConfig::default()
        }
    );
}

trait ExpectNoError {
    fn expect_no_error(self);
}
impl ExpectNoError for Option<String> {
    fn expect_no_error(self) {
        assert!(self.is_none(), "unexpected engine error: {self:?}");
    }
}

#[test]
fn duplicate_copies_matching_packets() {
    let mut dup = clumsy_core::modules::duplicate::DuplicateModule::new(DuplicateConfig {
        enabled: true,
        chance_pct: 100.0,
        copies: 2,
        ..Default::default()
    });
    let mut queue = PacketQueue::new();
    queue.push_back(packet(1, true));
    queue.push_back(packet(2, false));
    let mut stats = Stats::default();
    dup.process(&mut queue, &mut Context { now: Instant::now(), stats: &mut stats });
    // each packet duplicated twice => 3x each
    assert_eq!(drain_ids(&mut queue), vec![1, 1, 1, 2, 2, 2]);
}

#[test]
fn out_of_order_reverses_held_packets() {
    let mut ooo = clumsy_core::modules::out_of_order::OutOfOrderModule::new(OutOfOrderConfig {
        enabled: true,
        chance_pct: 100.0,
        ..Default::default()
    });
    let mut queue = PacketQueue::new();
    queue.push_back(packet(1, true));
    queue.push_back(packet(2, true));
    let mut stats = Stats::default();
    ooo.process(&mut queue, &mut Context { now: Instant::now(), stats: &mut stats });
    assert_eq!(drain_ids(&mut queue), vec![2, 1]);
}

#[test]
fn tamper_flips_a_byte() {
    let mut tamper = clumsy_core::modules::tamper::TamperModule::new(TamperConfig {
        enabled: true,
        chance_pct: 100.0,
        ..Default::default()
    });
    let mut queue = PacketQueue::new();
    let mut p = packet(1, true);
    p.bytes = vec![0xAA, 0x00, 0x55];
    queue.push_back(p);
    let mut stats = Stats::default();
    tamper.process(&mut queue, &mut Context { now: Instant::now(), stats: &mut stats });
    let out = queue.drain().next().unwrap();
    assert_eq!(out.bytes.len(), 3);
    assert_ne!(out.bytes, vec![0xAA, 0x00, 0x55]);
    // exactly one byte flipped (xor 0xFF)
    let diffs = out.bytes.iter().zip([0xAA, 0x00, 0x55]).filter(|(a, b)| **a != *b).count();
    assert_eq!(diffs, 1);
}

fn make_ipv4_tcp_packet() -> Packet {
    // Minimal IPv4 (20) + TCP (20) packet, protocol TCP, SYN.
    let mut bytes = vec![0u8; 40];
    bytes[0] = 0x45; // v4, ihl=5
    bytes[2..4].copy_from_slice(&40u16.to_be_bytes()); // total length
    bytes[8] = 64; // ttl
    bytes[9] = 6; // tcp
    bytes[12..16].copy_from_slice(&[10, 0, 0, 1]);
    bytes[16..20].copy_from_slice(&[10, 0, 0, 2]);
    // TCP
    bytes[20..22].copy_from_slice(&1234u16.to_be_bytes()); // src port
    bytes[22..24].copy_from_slice(&80u16.to_be_bytes()); // dst port
    bytes[32] = 0x50; // data offset 5
    bytes[33] = 0x02; // SYN
    Packet::new(1, bytes, Direction::Outbound, vec![])
}

#[test]
fn reset_turns_tcp_into_rst() {
    let mut reset = clumsy_core::modules::reset::ResetModule::new(ResetConfig {
        enabled: true,
        chance_pct: 100.0,
        ..Default::default()
    });
    let mut queue = PacketQueue::new();
    queue.push_back(make_ipv4_tcp_packet());
    let mut stats = Stats::default();
    reset.process(&mut queue, &mut Context { now: Instant::now(), stats: &mut stats });
    let out = queue.drain().next().unwrap();
    assert_eq!(out.bytes.len(), 40); // no payload
    assert_eq!(out.bytes[33], 0x04); // RST flag
    // IP total length
    assert_eq!(u16::from_be_bytes([out.bytes[2], out.bytes[3]]), 40);
    // IP checksum verifies
    let mut sum: u32 = 0;
    for i in (0..20).step_by(2) {
        sum += u16::from_be_bytes([out.bytes[i], out.bytes[i + 1]]) as u32;
    }
    while (sum >> 16) != 0 { sum = (sum & 0xFFFF) + (sum >> 16); }
    assert_eq!(sum as u16, 0xFFFF);
}

#[test]
fn bandwidth_holds_then_releases_by_budget() {
    let mut bw = clumsy_core::modules::bandwidth::BandwidthModule::new(BandwidthConfig {
        enabled: true,
        limit_kbps: 8, // 1000 bytes/sec
        ..Default::default()
    });
    let mut queue = PacketQueue::new();
    let mut p1 = packet(1, true); p1.bytes = vec![0u8; 600];
    let mut p2 = packet(2, true); p2.bytes = vec![0u8; 600];
    queue.push_back(p1);
    queue.push_back(p2);
    let t0 = Instant::now();
    let mut stats = Stats::default();
    bw.process(&mut queue, &mut Context { now: t0, stats: &mut stats });
    // first packet fits in initial 1s budget (1000 bytes), second does not
    assert_eq!(drain_ids(&mut queue), vec![1]);
    assert_eq!(bw.pending(), 1);

    bw.process(&mut queue, &mut Context { now: t0 + Duration::from_millis(700), stats: &mut stats });
    assert_eq!(bw.pending(), 0);
    assert_eq!(drain_ids(&mut queue), vec![2]);
}

#[test]
fn pipeline_uses_all_eight_in_fixed_order() {
    // Duplicate before Tamper: a duplicated packet is also tampered (same pass sees both).
    let config = ModuleConfig {
        duplicate: DuplicateConfig { enabled: true, chance_pct: 100.0, copies: 1, ..Default::default() },
        tamper: TamperConfig { enabled: true, chance_pct: 100.0, ..Default::default() },
        ..Default::default()
    };
    let mut pipeline = Pipeline::new(&config);
    let mut queue = PacketQueue::new();
    let mut p = packet(1, true);
    p.bytes = vec![0x00, 0x11, 0x22];
    queue.push_back(p);
    let mut stats = Stats::default();
    pipeline.process(&mut queue, &mut Context { now: Instant::now(), stats: &mut stats });
    let out: Vec<_> = queue.drain().collect();
    assert_eq!(out.len(), 2);
    // both copies tampered
    assert!(out.iter().all(|p| p.bytes != vec![0x00, 0x11, 0x22]));
}

#[test]
fn module_settings_match_new_ui_payloads() {
    let s: ModuleSettings = serde_json::from_str(
        r#"{"module":"duplicate","enabled":true,"inbound":true,"outbound":true,"chance_pct":10,"copies":2}"#,
    ).unwrap();
    assert!(matches!(s, ModuleSettings::Duplicate(DuplicateConfig { enabled: true, copies: 2, .. })));

    let s: ModuleSettings = serde_json::from_str(
        r#"{"module":"out_of_order","enabled":true,"inbound":true,"outbound":true,"chance_pct":10}"#,
    ).unwrap();
    assert!(matches!(s, ModuleSettings::OutOfOrder(OutOfOrderConfig { enabled: true, .. })));

    let s: ModuleSettings = serde_json::from_str(
        r#"{"module":"tamper","enabled":true,"inbound":true,"outbound":true,"chance_pct":10}"#,
    ).unwrap();
    assert!(matches!(s, ModuleSettings::Tamper(TamperConfig { enabled: true, .. })));

    let s: ModuleSettings = serde_json::from_str(
        r#"{"module":"reset","enabled":true,"inbound":true,"outbound":true,"chance_pct":10}"#,
    ).unwrap();
    assert!(matches!(s, ModuleSettings::Reset(ResetConfig { enabled: true, .. })));

    let s: ModuleSettings = serde_json::from_str(
        r#"{"module":"bandwidth","enabled":true,"inbound":true,"outbound":true,"limit_kbps":256}"#,
    ).unwrap();
    assert!(matches!(s, ModuleSettings::Bandwidth(BandwidthConfig { enabled: true, limit_kbps: 256, .. })));
}
