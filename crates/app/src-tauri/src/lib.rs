use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use clumsy_backend::PacketBackend;
use clumsy_core::{Engine, ModuleConfig, ModuleSettings, Stats};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

#[cfg(windows)]
use clumsy_backend::WinDivertBackend;
#[cfg(target_os = "linux")]
use clumsy_backend::NfqueueBackend;
#[cfg(not(any(windows, target_os = "linux")))]
use clumsy_backend::UnsupportedBackend;

type SharedState = Arc<AppState>;

#[derive(Default)]
struct AppState {
    engine: Mutex<Option<Engine>>,
    config: Mutex<ModuleConfig>,
    filter: Mutex<String>,
}

#[derive(Clone, Serialize)]
struct EngineStatus {
    running: bool,
    filter: String,
    error: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Preset {
    name: String,
    filter: String,
    modules: ModuleConfig,
}

#[derive(Clone, Default)]
struct CliOptions {
    filter: Option<String>,
    preset: Option<String>,
    timeout_secs: Option<u64>,
    module_overrides: Vec<ModuleSettings>,
}

fn default_filter() -> String {
    #[cfg(windows)]
    {
        "outbound and ip".to_owned()
    }
    #[cfg(target_os = "linux")]
    {
        "0".to_owned()
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        String::new()
    }
}

fn status(state: &AppState, error: Option<String>) -> EngineStatus {
    let guard = state.engine.lock().unwrap_or_else(|e| e.into_inner());
    let filter = state.filter.lock().unwrap_or_else(|e| e.into_inner()).clone();
    EngineStatus {
        running: guard.as_ref().is_some_and(|e| e.is_running()),
        filter: guard
            .as_ref()
            .map(|e| e.filter().to_owned())
            .unwrap_or(filter),
        error,
    }
}

fn emit_status(app: &AppHandle, state: &AppState, error: Option<String>) {
    let _ = app.emit("engine-status", status(state, error));
}

fn backend() -> impl PacketBackend {
    #[cfg(windows)]
    {
        WinDivertBackend::new()
    }
    #[cfg(target_os = "linux")]
    {
        NfqueueBackend::new()
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        UnsupportedBackend
    }
}

#[cfg(windows)]
fn is_elevated() -> bool {
    #[link(name = "shell32")]
    extern "system" {
        fn IsUserAnAdmin() -> i32;
    }
    unsafe { IsUserAnAdmin() != 0 }
}

#[cfg(not(windows))]
fn is_elevated() -> bool {
    true
}

fn ensure_admin() -> Result<(), String> {
    if is_elevated() {
        Ok(())
    } else {
        Err("Administrator privileges are required. Restart clumsy-rs as Administrator.".to_owned())
    }
}

fn presets_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let base = app
        .path()
        .app_config_dir()
        .map_err(|e| e.to_string())?;
    let dir = base.join("presets");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

fn sanitize_preset_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Preset name is empty".to_owned());
    }
    if name.contains('/') || name.contains('\\') || name.contains("..") {
        return Err("Preset name contains invalid characters".to_owned());
    }
    Ok(name.to_owned())
}

fn preset_path(app: &AppHandle, name: &str) -> Result<PathBuf, String> {
    let name = sanitize_preset_name(name)?;
    Ok(presets_dir(app)?.join(format!("{name}.json")))
}

#[tauri::command]
fn start(
    filter: String,
    state: State<'_, SharedState>,
    app: AppHandle,
) -> Result<EngineStatus, String> {
    ensure_admin()?;
    let config = *state.config.lock().unwrap_or_else(|e| e.into_inner());
    *state.filter.lock().unwrap_or_else(|e| e.into_inner()) = filter.clone();

    let mut guard = state.engine.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(mut engine) = guard.take() {
        let _ = engine.stop();
    }

    match Engine::start(&filter, config, backend()) {
        Ok(engine) => {
            *guard = Some(engine);
            drop(guard);
            emit_status(&app, &state, None);
            Ok(status(&state, None))
        }
        Err(err) => {
            let message = err.to_string();
            drop(guard);
            emit_status(&app, &state, Some(message.clone()));
            Err(message)
        }
    }
}

#[tauri::command]
fn stop(state: State<'_, SharedState>, app: AppHandle) -> Result<EngineStatus, String> {
    let mut guard = state.engine.lock().unwrap_or_else(|e| e.into_inner());
    let error = match guard.take() {
        Some(mut engine) => engine.stop()?,
        None => None,
    };
    drop(guard);
    emit_status(&app, &state, error.clone());
    Ok(status(&state, error))
}

#[tauri::command]
fn get_config(state: State<'_, SharedState>) -> ModuleConfig {
    *state.config.lock().unwrap_or_else(|e| e.into_inner())
}

#[tauri::command]
fn set_module(
    settings: ModuleSettings,
    state: State<'_, SharedState>,
) -> Result<ModuleConfig, String> {
    let mut guard = state.config.lock().unwrap_or_else(|e| e.into_inner());
    match settings {
        ModuleSettings::Lag(config) => guard.lag = config,
        ModuleSettings::Drop(config) => guard.drop = config,
        ModuleSettings::Throttle(config) => guard.throttle = config,
        ModuleSettings::Duplicate(config) => guard.duplicate = config,
        ModuleSettings::OutOfOrder(config) => guard.out_of_order = config,
        ModuleSettings::Tamper(config) => guard.tamper = config,
        ModuleSettings::Reset(config) => guard.reset = config,
        ModuleSettings::Bandwidth(config) => guard.bandwidth = config,
    }
    let updated = *guard;
    drop(guard);

    let engine = state.engine.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(engine) = engine.as_ref() {
        engine.apply(settings);
    }
    Ok(updated)
}

#[tauri::command]
fn get_stats(state: State<'_, SharedState>) -> Stats {
    let guard = state.engine.lock().unwrap_or_else(|e| e.into_inner());
    guard.as_ref().map(|e| e.stats()).unwrap_or_default()
}

#[tauri::command]
fn list_presets(app: AppHandle) -> Result<Vec<String>, String> {
    let dir = presets_dir(&app)?;
    let mut names = Vec::new();
    for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) == Some("json") {
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                names.push(stem.to_owned());
            }
        }
    }
    names.sort();
    Ok(names)
}

#[tauri::command]
fn save_preset(name: String, state: State<'_, SharedState>, app: AppHandle) -> Result<(), String> {
    let preset = Preset {
        name: sanitize_preset_name(&name)?,
        filter: state.filter.lock().unwrap_or_else(|e| e.into_inner()).clone(),
        modules: *state.config.lock().unwrap_or_else(|e| e.into_inner()),
    };
    let path = preset_path(&app, &name)?;
    let data = serde_json::to_string_pretty(&preset).map_err(|e| e.to_string())?;
    fs::write(path, data).map_err(|e| e.to_string())
}

#[tauri::command]
fn load_preset(
    name: String,
    state: State<'_, SharedState>,
    app: AppHandle,
) -> Result<Preset, String> {
    let path = preset_path(&app, &name)?;
    let data = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let preset: Preset = serde_json::from_str(&data).map_err(|e| e.to_string())?;
    *state.config.lock().unwrap_or_else(|e| e.into_inner()) = preset.modules;
    *state.filter.lock().unwrap_or_else(|e| e.into_inner()) = preset.filter.clone();
    // Apply live if running.
    let engine = state.engine.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(engine) = engine.as_ref() {
        let m = preset.modules;
        for s in [
            ModuleSettings::Lag(m.lag),
            ModuleSettings::Drop(m.drop),
            ModuleSettings::Throttle(m.throttle),
            ModuleSettings::Duplicate(m.duplicate),
            ModuleSettings::OutOfOrder(m.out_of_order),
            ModuleSettings::Tamper(m.tamper),
            ModuleSettings::Reset(m.reset),
            ModuleSettings::Bandwidth(m.bandwidth),
        ] {
            engine.apply(s);
        }
    }
    let _ = app.emit("config-loaded", preset.clone());
    Ok(preset)
}

#[tauri::command]
fn delete_preset(name: String, app: AppHandle) -> Result<(), String> {
    let path = preset_path(&app, &name)?;
    if path.exists() {
        fs::remove_file(path).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn parse_cli() -> CliOptions {
    let mut opts = CliOptions::default();
    let args: Vec<String> = std::env::args().collect();
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--filter" if i + 1 < args.len() => {
                i += 1;
                opts.filter = Some(args[i].clone());
            }
            "--preset" if i + 1 < args.len() => {
                i += 1;
                opts.preset = Some(args[i].clone());
            }
            "--timeout" if i + 1 < args.len() => {
                i += 1;
                opts.timeout_secs = args[i].parse().ok();
            }
            flag if flag.starts_with("--") && i + 1 < args.len() => {
                let name = flag.trim_start_matches("--");
                let on = matches!(args[i + 1].as_str(), "on" | "true" | "1");
                let off = matches!(args[i + 1].as_str(), "off" | "false" | "0");
                if on || off {
                    i += 1;
                    let enabled = on;
                    let s = match name {
                        "lag" => Some(ModuleSettings::Lag(clumsy_core::LagConfig {
                            enabled,
                            ..Default::default()
                        })),
                        "drop" => Some(ModuleSettings::Drop(clumsy_core::DropConfig {
                            enabled,
                            ..Default::default()
                        })),
                        "throttle" => Some(ModuleSettings::Throttle(clumsy_core::ThrottleConfig {
                            enabled,
                            ..Default::default()
                        })),
                        "duplicate" => Some(ModuleSettings::Duplicate(clumsy_core::DuplicateConfig {
                            enabled,
                            ..Default::default()
                        })),
                        "ood" | "out_of_order" => Some(ModuleSettings::OutOfOrder(
                            clumsy_core::OutOfOrderConfig {
                                enabled,
                                ..Default::default()
                            },
                        )),
                        "tamper" => Some(ModuleSettings::Tamper(clumsy_core::TamperConfig {
                            enabled,
                            ..Default::default()
                        })),
                        "reset" => Some(ModuleSettings::Reset(clumsy_core::ResetConfig {
                            enabled,
                            ..Default::default()
                        })),
                        "bandwidth" => Some(ModuleSettings::Bandwidth(
                            clumsy_core::BandwidthConfig {
                                enabled,
                                ..Default::default()
                            },
                        )),
                        _ => None,
                    };
                    if let Some(s) = s {
                        opts.module_overrides.push(s);
                    }
                }
            }
            _ => {}
        }
        i += 1;
    }
    opts
}

fn apply_settings_to_config(config: &mut ModuleConfig, settings: ModuleSettings) {
    match settings {
        ModuleSettings::Lag(c) => config.lag = c,
        ModuleSettings::Drop(c) => config.drop = c,
        ModuleSettings::Throttle(c) => config.throttle = c,
        ModuleSettings::Duplicate(c) => config.duplicate = c,
        ModuleSettings::OutOfOrder(c) => config.out_of_order = c,
        ModuleSettings::Tamper(c) => config.tamper = c,
        ModuleSettings::Reset(c) => config.reset = c,
        ModuleSettings::Bandwidth(c) => config.bandwidth = c,
    }
}

pub fn run() {
    let cli = parse_cli();
    let state = Arc::new(AppState::default());
    *state.filter.lock().unwrap_or_else(|e| e.into_inner()) =
        cli.filter.clone().unwrap_or_else(default_filter);

    // Apply CLI module overrides to initial config.
    {
        let mut config = state.config.lock().unwrap_or_else(|e| e.into_inner());
        for s in &cli.module_overrides {
            apply_settings_to_config(&mut config, *s);
        }
    }

    let state_setup = Arc::clone(&state);
    tauri::Builder::default()
        .manage(Arc::clone(&state))
        .setup(move |app| {
            let handle = app.handle().clone();
            let state_for_setup = Arc::clone(&state_setup);

            // Load preset from CLI if requested.
            if let Some(name) = cli.preset.clone() {
                if let Ok(path) = preset_path(&handle, &name) {
                    if let Ok(data) = fs::read_to_string(path) {
                        if let Ok(preset) = serde_json::from_str::<Preset>(&data) {
                            *state_for_setup.config.lock().unwrap_or_else(|e| e.into_inner()) =
                                preset.modules;
                            *state_for_setup.filter.lock().unwrap_or_else(|e| e.into_inner()) =
                                preset.filter;
                        }
                    }
                }
            }
            // CLI filter overrides preset filter.
            if let Some(filter) = cli.filter.clone() {
                *state_for_setup.filter.lock().unwrap_or_else(|e| e.into_inner()) = filter;
            }
            // Re-apply CLI module overrides on top of preset.
            {
                let mut config = state_for_setup.config.lock().unwrap_or_else(|e| e.into_inner());
                for s in &cli.module_overrides {
                    apply_settings_to_config(&mut config, *s);
                }
            }
            let _ = handle.emit("config-loaded", Preset {
                name: String::new(),
                filter: state_for_setup.filter.lock().unwrap_or_else(|e| e.into_inner()).clone(),
                modules: *state_for_setup.config.lock().unwrap_or_else(|e| e.into_inner()),
            });

            // Optional auto-stop timeout.
            if let Some(secs) = cli.timeout_secs {
                let h = handle.clone();
                let s = Arc::clone(&state_for_setup);
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_secs(secs));
                    let mut guard = s.engine.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(mut engine) = guard.take() {
                        let _ = engine.stop();
                    }
                    drop(guard);
                    emit_status(&h, &s, None);
                });
            }

            let state_for_poll = Arc::clone(&state_for_setup);
            tauri::async_runtime::spawn_blocking(move || loop {
                std::thread::sleep(Duration::from_millis(200));
                {
                    let guard = state_for_poll.engine.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(engine) = guard.as_ref() {
                        let _ = handle.emit("engine-stats", engine.stats());
                    }
                }
                let mut guard = state_for_poll.engine.lock().unwrap_or_else(|e| e.into_inner());
                if guard.as_ref().is_some_and(|e| !e.is_running()) {
                    let error = guard.take().and_then(|mut e| e.stop().ok().flatten());
                    drop(guard);
                    emit_status(&handle, &state_for_poll, error);
                }
            });
            Ok(())
        })
        .on_window_event({
            let state = Arc::clone(&state);
            move |_window, event| {
                if let tauri::WindowEvent::CloseRequested { .. } = event {
                    let mut guard = state.engine.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(mut engine) = guard.take() {
                        let _ = engine.stop();
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            start,
            stop,
            get_config,
            set_module,
            get_stats,
            list_presets,
            save_preset,
            load_preset,
            delete_preset
        ])
        .run(tauri::generate_context!())
        .expect("failed to run clumsy-rs");
}
