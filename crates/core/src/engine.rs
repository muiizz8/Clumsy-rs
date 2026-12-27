use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Instant;

use crate::backend::{BackendError, PacketBackend};
use crate::module::{Context, ModuleConfig, ModuleSettings};
use crate::pipeline::Pipeline;
use crate::queue::PacketQueue;
use crate::stats::Stats;

pub struct Engine {
    stop: Arc<AtomicBool>,
    updates: Arc<Mutex<Vec<ModuleSettings>>>,
    stats: Arc<Mutex<Stats>>,
    thread: Option<JoinHandle<Result<(), String>>>,
    filter: String,
}

impl Engine {
    pub fn start<B>(
        filter: &str,
        config: ModuleConfig,
        mut backend: B,
    ) -> Result<Self, BackendError>
    where
        B: PacketBackend + 'static,
    {
        backend.open(filter)?;

        let stop = Arc::new(AtomicBool::new(false));
        let updates = Arc::new(Mutex::new(Vec::new()));
        let stats = Arc::new(Mutex::new(Stats::default()));

        let thread = {
            let stop = Arc::clone(&stop);
            let updates = Arc::clone(&updates);
            let stats = Arc::clone(&stats);
            std::thread::spawn(move || {
                let result = run_loop(backend, config, &stop, &updates, &stats);
                stop.store(true, Ordering::Relaxed);
                result
            })
        };

        Ok(Self {
            stop,
            updates,
            stats,
            thread: Some(thread),
            filter: filter.to_owned(),
        })
    }

    pub fn filter(&self) -> &str {
        &self.filter
    }

    pub fn is_running(&self) -> bool {
        !self.stop.load(Ordering::Relaxed)
    }

    pub fn stats(&self) -> Stats {
        *self.stats.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn apply(&self, settings: ModuleSettings) {
        self.updates
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(settings);
    }

    /// Stops the engine and returns any runtime error reported by the backend.
    pub fn stop(&mut self) -> Result<Option<String>, String> {
        self.stop.store(true, Ordering::Relaxed);
        match self.thread.take() {
            Some(handle) => match handle.join() {
                Ok(Ok(())) => Ok(None),
                Ok(Err(err)) => Ok(Some(err)),
                Err(_) => Err("engine thread panicked".to_owned()),
            },
            None => Ok(None),
        }
    }
}

fn run_loop<B: PacketBackend>(
    mut backend: B,
    config: ModuleConfig,
    stop: &AtomicBool,
    updates: &Mutex<Vec<ModuleSettings>>,
    shared_stats: &Mutex<Stats>,
) -> Result<(), String> {
    let mut pipeline = Pipeline::new(&config);
    let mut queue = PacketQueue::new();
    let mut stats = Stats::default();

    let result = 'outer: loop {
        for update in updates.lock().unwrap_or_else(|e| e.into_inner()).drain(..) {
            pipeline.apply(update);
        }

        match backend.recv() {
            Ok(Some(packet)) => {
                stats.received += 1;
                queue.push_back(packet);
            }
            Ok(None) => {}
            Err(err) => break 'outer Err(err.to_string()),
        }

        let mut ctx = Context {
            now: Instant::now(),
            stats: &mut stats,
        };
        pipeline.process(&mut queue, &mut ctx);

        for packet in queue.drain() {
            match backend.send(packet) {
                Ok(()) => stats.sent += 1,
                Err(err) => {
                    stats.send_errors += 1;
                    break 'outer Err(err.to_string());
                }
            }
        }
        *shared_stats.lock().unwrap_or_else(|e| e.into_inner()) = stats;
        if stop.load(Ordering::Relaxed) {
            break 'outer Ok(());
        }
    };

    // Release packets held by impairment modules before closing the backend.
    pipeline.shutdown(&mut queue);
    for packet in queue.drain() {
        if backend.send(packet).is_ok() {
            stats.sent += 1;
        } else {
            stats.send_errors += 1;
        }
    }
    *shared_stats.lock().unwrap_or_else(|e| e.into_inner()) = stats;
    let _ = backend.close();
    result
}
