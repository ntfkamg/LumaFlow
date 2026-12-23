mod ai_engine;
mod audio;
mod color;
mod drivers;
mod effects;
mod reccobeats;
mod remote;
mod spotify;
mod state;
mod track_profile;
mod zero_hour;

use crate::drivers::hue::{HueEntertainmentArea, HuePairingResult};
use crate::drivers::hyperx::HyperXDetectionInfo;
use crate::drivers::trust_gxt160::TrustGxt160DetectionInfo;
use crate::remote::{RemoteController, RemoteInfo, RemoteSettings};
use crate::state::{
    AiModelStatus, AppConfig, AppSnapshot, AppState, AudioAppSession, AudioTelemetry, BassStyle,
    DeviceConfig, EffectStyle, LightMode, MoodKind, RgbColor,
};
use crate::track_profile::{ProfileSettings, TrackProfileSummary};
use crate::zero_hour::{SavedMainWindowState, SecondaryOverlayInfo, ZeroHourConfig, ZeroHourStatus};
use std::sync::Arc;
use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};
use tracing::{info, warn};

/// Creates one hidden pre-warmed overlay window (`zero-hour-overlay-{i}`) for each secondary
/// monitor ONCE during `setup()` so runtime Zero Hour transitions NEVER call `.build()`
/// (avoiding Windows WebView2 deadlocks completely).
fn precreate_secondary_zero_hour_overlays(app: &AppHandle, state: &Arc<AppState>) {
    let monitors = match app.available_monitors() {
        Ok(list) => list,
        Err(e) => {
            warn!("Zero Hour: available_monitors() failed during setup: {e}");
            return;
        }
    };
    if monitors.len() <= 1 {
        return;
    }

    // Identify the monitor currently hosting `main` (or fall back to primary / index 0)
    let main_mon = app
        .get_webview_window("main")
        .and_then(|w| w.current_monitor().ok().flatten())
        .or_else(|| app.primary_monitor().ok().flatten());
    let main_geom = main_mon.map(|m| (*m.position(), *m.size()));

    let mut secondary_idx = 0usize;
    let mut created = Vec::new();
    let mut skipped_main = false;

    for (idx, monitor) in monitors.iter().enumerate() {
        let pos = *monitor.position();
        let size = *monitor.size();

        let is_main_monitor = match main_geom {
            Some((mp, ms)) => !skipped_main && mp == pos && ms == size,
            None => idx == 0,
        };
        if is_main_monitor {
            skipped_main = true;
            continue;
        }

        let label = format!("zero-hour-overlay-{secondary_idx}");
        secondary_idx += 1;

        let scale = monitor.scale_factor().max(0.5);
        let logical_x = pos.x as f64 / scale;
        let logical_y = pos.y as f64 / scale;
        let logical_w = size.width as f64 / scale;
        let logical_h = size.height as f64 / scale;

        match WebviewWindowBuilder::new(
            app,
            &label,
            WebviewUrl::App("index.html?overlay=zero-hour".into()),
        )
        .title("LumaFlow Zero Hour")
        .visible(false)
        .decorations(false)
        .transparent(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .shadow(false)
        .position(logical_x, logical_y)
        .inner_size(logical_w, logical_h)
        .build()
        {
            Ok(win) => {
                // Pin exact physical monitor geometry for multi-DPI Windows 11 setups
                let _ = win.set_position(tauri::Position::Physical(pos));
                let _ = win.set_size(tauri::Size::Physical(size));
                let _ = win.hide();
                info!(
                    "Pre-created hidden Zero Hour overlay '{label}' for secondary monitor ({}x{} at {},{})",
                    size.width, size.height, pos.x, pos.y
                );
                created.push(SecondaryOverlayInfo {
                    label,
                    pos_x: pos.x,
                    pos_y: pos.y,
                    width: size.width,
                    height: size.height,
                });
            }
            Err(e) => {
                warn!("Failed pre-creating secondary Zero Hour overlay '{label}': {e}");
            }
        }
    }

    state.zero_hour.register_secondary_overlays(created);
}

/// Safely transitions `main` into fullscreen + always-on-top AND reveals all pre-created
/// secondary monitor overlay windows via `show()` ONLY (never builds windows at runtime).
pub fn enter_zero_hour_fullscreen(app: &AppHandle, state: &Arc<AppState>) {
    if !state.zero_hour.try_enter_overlay() {
        return;
    }

    let app_c = app.clone();
    let state_c = Arc::clone(state);
    if let Err(e) = app.run_on_main_thread(move || {
        // 1. Reveal all pre-created secondary monitor overlays via show() only
        for ov in state_c.zero_hour.secondary_overlays() {
            if let Some(win) = app_c.get_webview_window(&ov.label) {
                let _ = win.set_position(tauri::Position::Physical(tauri::PhysicalPosition::new(
                    ov.pos_x, ov.pos_y,
                )));
                let _ = win.set_size(tauri::Size::Physical(tauri::PhysicalSize::new(
                    ov.width, ov.height,
                )));
                let _ = win.set_always_on_top(true);
                let _ = win.show();
            }
        }

        // 2. Switch primary `main` window to fullscreen + always-on-top
        if let Some(win) = app_c.get_webview_window("main") {
            let saved = SavedMainWindowState {
                was_fullscreen: win.is_fullscreen().unwrap_or(false),
                was_maximized: win.is_maximized().unwrap_or(false),
                was_minimized: win.is_minimized().unwrap_or(false),
            };
            state_c.zero_hour.save_window_state(saved);

            if saved.was_minimized {
                let _ = win.unminimize();
            }
            let _ = win.show();
            let _ = win.set_always_on_top(true);
            if !saved.was_fullscreen {
                if let Err(err) = win.set_fullscreen(true) {
                    warn!("Zero Hour: failed entering fullscreen on main window: {err}");
                }
            }
            let _ = win.set_focus();
            info!("Zero Hour overlay entered fullscreen across all monitors");
        }
    }) {
        // Roll back guard if main-thread dispatch failed
        let _ = state.zero_hour.try_exit_overlay();
        warn!("Zero Hour: run_on_main_thread(enter) failed: {e}");
    }
}

/// Safely restores `main` back to its prior window state AND hides all secondary overlays
/// via `hide()` ONLY so they remain ready for future countdowns.
pub fn exit_zero_hour_fullscreen(app: &AppHandle, state: &Arc<AppState>) {
    if !state.zero_hour.try_exit_overlay() {
        return;
    }

    let app_c = app.clone();
    let state_c = Arc::clone(state);
    if let Err(e) = app.run_on_main_thread(move || {
        // 1. Hide all pre-created secondary monitor overlays
        for ov in state_c.zero_hour.secondary_overlays() {
            if let Some(win) = app_c.get_webview_window(&ov.label) {
                let _ = win.set_always_on_top(false);
                let _ = win.hide();
            }
        }

        // 2. Restore primary `main` window
        if let Some(win) = app_c.get_webview_window("main") {
            let saved = state_c.zero_hour.take_saved_window_state();
            let _ = win.set_always_on_top(false);
            let restore_fs = saved.map(|s| s.was_fullscreen).unwrap_or(false);
            if let Err(err) = win.set_fullscreen(restore_fs) {
                warn!("Zero Hour: failed restoring fullscreen state on main window: {err}");
            }
            if let Some(s) = saved {
                if s.was_maximized && !s.was_fullscreen {
                    let _ = win.maximize();
                }
            }
            info!("Zero Hour overlay hidden on all monitors and main window restored");
        }
    }) {
        warn!("Zero Hour: run_on_main_thread(exit) failed: {e}");
    }
}

#[tauri::command]
fn get_snapshot(state: State<'_, Arc<AppState>>) -> AppSnapshot {
    state.snapshot()
}

#[tauri::command]
fn list_audio_devices() -> Vec<String> {
    audio::list_loopback_devices()
}

#[tauri::command]
fn list_audio_apps() -> Vec<AudioAppSession> {
    audio::list_audio_apps()
}

#[tauri::command]
fn set_audio_source(
    state: State<'_, Arc<AppState>>,
    audio_device_name: Option<String>,
    audio_target_pid: Option<u32>,
    audio_target_app: Option<String>,
) -> Result<AppConfig, String> {
    {
        let mut cfg = state.config.write();
        cfg.audio_device_name = audio_device_name;
        cfg.audio_target_pid = audio_target_pid;
        cfg.audio_target_app = audio_target_app;
    }
    state.bump_config_revision();
    state.save_config()?;
    Ok(state.config.read().clone())
}

#[tauri::command]
fn set_sync_enabled(
    state: State<'_, Arc<AppState>>,
    sync_enabled: bool,
) -> Result<AppConfig, String> {
    {
        let mut cfg = state.config.write();
        cfg.sync_enabled = sync_enabled;
    }
    if !sync_enabled {
        // Immediately drop all USB HID handles (HyperX onboard restore + Trust GXT 160) synchronously
        drivers::hyperx::release_all_hyperx_devices();
        drivers::trust_gxt160::release_all_trust_gxt160_devices();
    }
    state.save_config()?;
    state.notify_remote_state();
    Ok(state.config.read().clone())
}

#[tauri::command]
fn set_language(state: State<'_, Arc<AppState>>, language: String) -> Result<AppConfig, String> {
    let normalized = match language.trim().to_lowercase().as_str() {
        "cs" | "cz" | "sk" => "cs".to_string(),
        "en" => "en".to_string(),
        other => return Err(format!("Unsupported language: {other}")),
    };
    {
        let mut cfg = state.config.write();
        cfg.language = Some(normalized);
    }
    state.save_config()?;
    state.notify_remote_state();
    Ok(state.config.read().clone())
}

/// Streams real-time 60 Hz AudioTelemetry directly to the frontend `<canvas>` visualizer
/// via a low-overhead Tauri v2 IPC Channel.
#[tauri::command]
fn subscribe_audio_telemetry(
    state: State<'_, Arc<AppState>>,
    on_frame: Channel<AudioTelemetry>,
) {
    let mut rx = state.audio_tx.subscribe();
    tauri::async_runtime::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(frame) => {
                    if on_frame.send(frame).is_err() {
                        break;
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });
}

#[tauri::command]
fn set_global_mode(state: State<'_, Arc<AppState>>, mode: LightMode) -> Result<AppConfig, String> {
    {
        let mut cfg = state.config.write();
        cfg.global_mode = mode;
    }
    state.save_config()?;
    state.notify_remote_state();
    Ok(state.config.read().clone())
}

#[tauri::command]
fn set_mood_override(
    state: State<'_, Arc<AppState>>,
    app_handle: AppHandle,
    mood_override: Option<MoodKind>,
) -> Result<AppConfig, String> {
    {
        let mut cfg = state.config.write();
        cfg.mood_override = mood_override;
    }
    state.save_config()?;
    ai_engine::refresh_mood_palette_now(&state, &app_handle);
    state.notify_remote_state();
    Ok(state.config.read().clone())
}

#[tauri::command]
fn set_effect_style(
    state: State<'_, Arc<AppState>>,
    effect_style: EffectStyle,
) -> Result<AppConfig, String> {
    {
        let mut cfg = state.config.write();
        cfg.effect_style = effect_style;
    }
    state.save_config()?;
    state.notify_remote_state();
    Ok(state.config.read().clone())
}

#[tauri::command]
fn set_palette_only(
    state: State<'_, Arc<AppState>>,
    app_handle: AppHandle,
    palette_only: bool,
) -> Result<AppConfig, String> {
    {
        let mut cfg = state.config.write();
        cfg.palette_only = palette_only;
    }
    state.save_config()?;
    ai_engine::refresh_mood_palette_now(&state, &app_handle);
    Ok(state.config.read().clone())
}

#[tauri::command]
fn set_beat_blackout(
    state: State<'_, Arc<AppState>>,
    beat_blackout: bool,
) -> Result<AppConfig, String> {
    {
        let mut cfg = state.config.write();
        cfg.beat_blackout = beat_blackout;
    }
    state.save_config()?;
    Ok(state.config.read().clone())
}

#[derive(serde::Deserialize)]
struct GlobalSettingsPatch {
    global_brightness: Option<f32>,
    global_static_color: Option<RgbColor>,
    global_use_album_color: Option<bool>,
    global_bass_style: Option<BassStyle>,
    audio_sensitivity: Option<f32>,
    audio_device_name: Option<Option<String>>,
    mood_override: Option<Option<MoodKind>>,
    effect_style: Option<EffectStyle>,
    palette_only: Option<bool>,
    beat_blackout: Option<bool>,
}

#[tauri::command]
fn update_global_settings(
    state: State<'_, Arc<AppState>>,
    app_handle: AppHandle,
    patch: GlobalSettingsPatch,
) -> Result<AppConfig, String> {
    let mut audio_changed = false;
    let mut mood_changed = false;
    {
        let mut cfg = state.config.write();
        if let Some(b) = patch.global_brightness {
            cfg.global_brightness = b.clamp(0.0, 1.0);
        }
        if let Some(c) = patch.global_static_color {
            cfg.global_static_color = c;
        }
        if let Some(use_album) = patch.global_use_album_color {
            cfg.global_use_album_color = use_album;
        }
        if let Some(style) = patch.global_bass_style {
            cfg.global_bass_style = style;
        }
        if let Some(sens) = patch.audio_sensitivity {
            cfg.audio_sensitivity = sens.clamp(0.2, 3.0);
        }
        if let Some(dev_opt) = patch.audio_device_name {
            if cfg.audio_device_name != dev_opt {
                cfg.audio_device_name = dev_opt;
                audio_changed = true;
            }
        }
        if let Some(m_opt) = patch.mood_override {
            if cfg.mood_override != m_opt {
                cfg.mood_override = m_opt;
                mood_changed = true;
            }
        }
        if let Some(ef) = patch.effect_style {
            cfg.effect_style = ef;
        }
        if let Some(po) = patch.palette_only {
            if cfg.palette_only != po {
                cfg.palette_only = po;
                mood_changed = true;
            }
        }
        if let Some(bb) = patch.beat_blackout {
            cfg.beat_blackout = bb;
        }
    }
    if audio_changed {
        state.bump_config_revision();
    }
    if mood_changed {
        ai_engine::refresh_mood_palette_now(&state, &app_handle);
    }
    state.save_config()?;
    state.notify_remote_state();
    Ok(state.config.read().clone())
}

#[tauri::command]
fn get_ai_model_status(state: State<'_, Arc<AppState>>) -> AiModelStatus {
    state.refresh_model_status_from_disk()
}

#[tauri::command]
async fn download_ai_model(
    state: State<'_, Arc<AppState>>,
    app_handle: AppHandle,
    custom_url: Option<String>,
) -> Result<AiModelStatus, String> {
    ai_engine::download_ai_model(Arc::clone(&state), app_handle, custom_url).await
}

#[tauri::command]
fn delete_ai_model(
    state: State<'_, Arc<AppState>>,
    app_handle: AppHandle,
) -> Result<AiModelStatus, String> {
    ai_engine::delete_ai_model(&state, &app_handle)
}

#[tauri::command]
fn open_models_folder(state: State<'_, Arc<AppState>>) -> Result<String, String> {
    ai_engine::open_models_folder(&state)
}

#[tauri::command]
fn upsert_device(
    state: State<'_, Arc<AppState>>,
    mut device: DeviceConfig,
) -> Result<AppConfig, String> {
    if device.id.trim().is_empty() {
        device.id = uuid::Uuid::new_v4().to_string();
    }
    device.brightness = device.brightness.clamp(0.0, 1.0);

    {
        let mut cfg = state.config.write();
        if let Some(existing) = cfg.devices.iter_mut().find(|d| d.id == device.id) {
            *existing = device;
        } else {
            cfg.devices.push(device);
        }
    }
    state.bump_config_revision();
    state.save_config()?;
    Ok(state.config.read().clone())
}

#[tauri::command]
fn delete_device(state: State<'_, Arc<AppState>>, device_id: String) -> Result<AppConfig, String> {
    drivers::hyperx::unregister_hyperx_slot(&device_id);
    drivers::trust_gxt160::unregister_trust_gxt160_slot(&device_id);
    {
        let mut cfg = state.config.write();
        cfg.devices.retain(|d| d.id != device_id);
    }
    state.bump_config_revision();
    state.save_config()?;
    Ok(state.config.read().clone())
}

#[tauri::command]
fn set_device_mode(
    state: State<'_, Arc<AppState>>,
    device_id: String,
    mode_override: Option<LightMode>,
) -> Result<AppConfig, String> {
    {
        let mut cfg = state.config.write();
        if let Some(dev) = cfg.devices.iter_mut().find(|d| d.id == device_id) {
            dev.mode_override = mode_override;
        } else {
            return Err("Device not found".to_string());
        }
    }
    state.save_config()?;
    Ok(state.config.read().clone())
}

#[tauri::command]
fn set_device_enabled(
    state: State<'_, Arc<AppState>>,
    device_id: String,
    enabled: bool,
) -> Result<AppConfig, String> {
    {
        let mut cfg = state.config.write();
        if let Some(dev) = cfg.devices.iter_mut().find(|d| d.id == device_id) {
            dev.enabled = enabled;
        } else {
            return Err("Device not found".to_string());
        }
    }
    if !enabled {
        // Immediately release USB HID handles synchronously (HyperX onboard restore + Trust GXT 160)
        drivers::hyperx::release_hyperx_device(&device_id);
        drivers::trust_gxt160::release_trust_gxt160_device(&device_id);
    }
    state.bump_config_revision();
    state.save_config()?;
    Ok(state.config.read().clone())
}

#[tauri::command]
fn set_device_brightness(
    state: State<'_, Arc<AppState>>,
    device_id: String,
    brightness: f32,
) -> Result<AppConfig, String> {
    {
        let mut cfg = state.config.write();
        if let Some(dev) = cfg.devices.iter_mut().find(|d| d.id == device_id) {
            dev.brightness = brightness.clamp(0.0, 1.0);
        } else {
            return Err("Device not found".to_string());
        }
    }
    state.save_config()?;
    Ok(state.config.read().clone())
}

#[tauri::command]
fn set_device_static_color(
    state: State<'_, Arc<AppState>>,
    device_id: String,
    color: RgbColor,
    use_album_color: bool,
) -> Result<AppConfig, String> {
    {
        let mut cfg = state.config.write();
        if let Some(dev) = cfg.devices.iter_mut().find(|d| d.id == device_id) {
            dev.static_color = color;
            dev.use_album_color = use_album_color;
        } else {
            return Err("Device not found".to_string());
        }
    }
    state.save_config()?;
    Ok(state.config.read().clone())
}

#[tauri::command]
async fn pair_hue_bridge(bridge_ip: String) -> Result<HuePairingResult, String> {
    drivers::hue::pair_hue_bridge(&bridge_ip).await
}

#[tauri::command]
async fn list_hue_entertainment_areas(
    bridge_ip: String,
    username: String,
) -> Result<Vec<HueEntertainmentArea>, String> {
    drivers::hue::list_entertainment_areas(&bridge_ip, &username).await
}

#[tauri::command]
async fn test_ha_connection(
    ha_url: String,
    access_token: String,
    entity_id: String,
) -> Result<String, String> {
    drivers::aqara::test_ha_connection(&ha_url, &access_token, &entity_id).await
}

#[tauri::command]
async fn detect_hyperx_keyboard() -> HyperXDetectionInfo {
    tokio::task::spawn_blocking(drivers::hyperx::detect_hyperx_keyboard)
        .await
        .unwrap_or_default()
}

#[tauri::command]
fn release_hyperx_keyboard(device_id: Option<String>) {
    match device_id {
        Some(id) => drivers::hyperx::release_hyperx_device(&id),
        None => drivers::hyperx::release_all_hyperx_devices(),
    }
}

#[tauri::command]
async fn detect_trust_gxt160() -> TrustGxt160DetectionInfo {
    tokio::task::spawn_blocking(drivers::trust_gxt160::detect_trust_gxt160)
        .await
        .unwrap_or_default()
}

#[tauri::command]
fn release_trust_gxt160(device_id: Option<String>) {
    match device_id {
        Some(id) => drivers::trust_gxt160::release_trust_gxt160_device(&id),
        None => drivers::trust_gxt160::release_all_trust_gxt160_devices(),
    }
}

#[tauri::command]
fn media_control(action: String) -> Result<(), String> {
    spotify::send_media_command(&action)
}

#[tauri::command]
fn list_track_profiles(state: State<'_, Arc<AppState>>) -> Vec<TrackProfileSummary> {
    state.profile_store.list_summaries()
}

#[tauri::command]
fn delete_track_profile(
    state: State<'_, Arc<AppState>>,
    key: String,
) -> Result<Vec<TrackProfileSummary>, String> {
    state.profile_store.delete(&key)?;
    Ok(state.profile_store.list_summaries())
}

#[tauri::command]
fn clear_track_profiles(state: State<'_, Arc<AppState>>) -> Result<usize, String> {
    state.profile_store.clear()
}

#[tauri::command]
fn get_profile_settings(state: State<'_, Arc<AppState>>) -> ProfileSettings {
    state.config.read().profile_settings.clone()
}

#[tauri::command]
fn set_profile_settings(
    state: State<'_, Arc<AppState>>,
    settings: ProfileSettings,
) -> Result<ProfileSettings, String> {
    {
        let mut cfg = state.config.write();
        cfg.profile_settings = settings.clone();
    }
    state.save_config()?;
    Ok(settings)
}

#[tauri::command]
async fn export_track_profile(
    state: State<'_, Arc<AppState>>,
    key: String,
) -> Result<Option<String>, String> {
    let profile = state
        .profile_store
        .get_by_key(&key)
        .ok_or_else(|| "Profil skladby nebyl nalezen.".to_string())?;
    let default_name =
        track_profile::suggested_luma_filename(&profile.track.artist, &profile.track.title);

    let chosen = tokio::task::spawn_blocking(move || {
        track_profile::native_save_luma_dialog(&default_name)
    })
    .await
    .map_err(|e| format!("Chyba dialogu pro uložení: {e}"))?;

    let Some(path) = chosen else {
        return Ok(None);
    };
    track_profile::write_single_luma_file(&path, &profile)?;
    Ok(Some(path.display().to_string()))
}

#[tauri::command]
async fn export_all_track_profiles(
    state: State<'_, Arc<AppState>>,
) -> Result<Option<String>, String> {
    let profiles = state.profile_store.all_profiles();
    if profiles.is_empty() {
        return Err("Nejsou uložené žádné profily k exportu.".to_string());
    }

    let chosen = tokio::task::spawn_blocking(|| {
        track_profile::native_save_luma_dialog("LumaFlow_profiles.luma")
    })
    .await
    .map_err(|e| format!("Chyba dialogu pro uložení: {e}"))?;

    let Some(path) = chosen else {
        return Ok(None);
    };
    track_profile::write_bundle_luma_file(&path, profiles)?;
    Ok(Some(path.display().to_string()))
}

#[tauri::command]
async fn import_track_profile(
    state: State<'_, Arc<AppState>>,
) -> Result<Option<usize>, String> {
    let chosen = tokio::task::spawn_blocking(track_profile::native_open_luma_dialog)
        .await
        .map_err(|e| format!("Chyba dialogu pro otevření: {e}"))?;

    let Some(path) = chosen else {
        return Ok(None);
    };
    let raw = std::fs::read_to_string(&path)
        .map_err(|e| format!("Nelze přečíst soubor {}: {e}", path.display()))?;
    let profiles = track_profile::parse_luma_json(&raw)?;
    let mut imported = 0usize;
    for prof in profiles {
        state.profile_store.upsert(prof)?;
        imported += 1;
    }
    Ok(Some(imported))
}

#[tauri::command]
fn get_remote_settings(state: State<'_, Arc<AppState>>) -> RemoteSettings {
    state.config.read().remote_settings.clone()
}

#[tauri::command]
fn get_remote_info(
    state: State<'_, Arc<AppState>>,
    remote_ctrl: State<'_, Arc<RemoteController>>,
) -> RemoteInfo {
    let settings = state.config.read().remote_settings.clone();
    remote_ctrl.info(&settings)
}

#[tauri::command]
async fn set_remote_settings(
    state: State<'_, Arc<AppState>>,
    remote_ctrl: State<'_, Arc<RemoteController>>,
    app_handle: AppHandle,
    mut settings: RemoteSettings,
) -> Result<RemoteInfo, String> {
    settings.hostname = remote::sanitize_hostname(&settings.hostname);
    if settings.port < 1024 {
        return Err("Port musí být v rozsahu 1024–65535 / Port must be 1024–65535.".to_string());
    }

    if settings.pin.trim().is_empty() {
        if settings.enabled {
            let existing = state.config.read().remote_settings.pin.clone();
            if remote::validate_pin(&existing).is_ok() {
                settings.pin = existing;
            } else {
                settings.pin = remote::generate_random_pin();
            }
        } else {
            settings.pin = state.config.read().remote_settings.pin.clone();
        }
    } else {
        settings.pin = remote::validate_pin(&settings.pin)?;
    }

    // Apply live without restarting the app (opens/closes TCP port & mDNS immediately)
    if let Err(err) = remote_ctrl
        .apply_settings(&settings, Arc::clone(&state), app_handle)
        .await
    {
        return Err(err);
    }

    {
        let mut cfg = state.config.write();
        cfg.remote_settings = settings.clone();
    }
    state.save_config()?;
    Ok(remote_ctrl.info(&settings))
}

#[tauri::command]
fn set_remote_pin(
    state: State<'_, Arc<AppState>>,
    remote_ctrl: State<'_, Arc<RemoteController>>,
    pin: String,
) -> Result<RemoteInfo, String> {
    let valid_pin = remote::validate_pin(&pin)?;
    let updated = {
        let mut cfg = state.config.write();
        cfg.remote_settings.pin = valid_pin.clone();
        cfg.remote_settings.clone()
    };
    remote_ctrl.update_pin(valid_pin);
    state.save_config()?;
    Ok(remote_ctrl.info(&updated))
}

#[tauri::command]
fn regenerate_remote_pin(
    state: State<'_, Arc<AppState>>,
    remote_ctrl: State<'_, Arc<RemoteController>>,
) -> Result<RemoteInfo, String> {
    let new_pin = remote::generate_random_pin();
    let updated = {
        let mut cfg = state.config.write();
        cfg.remote_settings.pin = new_pin.clone();
        cfg.remote_settings.clone()
    };
    remote_ctrl.update_pin(new_pin);
    state.save_config()?;
    Ok(remote_ctrl.info(&updated))
}

#[tauri::command]
fn get_zero_hour_config(state: State<'_, Arc<AppState>>) -> ZeroHourConfig {
    state.config.read().zero_hour_config.clone()
}

#[tauri::command]
fn set_zero_hour_config(
    state: State<'_, Arc<AppState>>,
    app_handle: AppHandle,
    config: ZeroHourConfig,
) -> Result<ZeroHourConfig, String> {
    let clean = config.sanitized();
    {
        let mut cfg = state.config.write();
        cfg.zero_hour_config = clean.clone();
    }
    state.zero_hour.reset_overlay_dismissal();
    state.save_config()?;
    let updated_cfg = state.config.read().clone();
    let status = state.zero_hour.current_status(&clean);
    if !status.overlay_active {
        exit_zero_hour_fullscreen(&app_handle, &state);
    }
    let _ = app_handle.emit("lumaflow://config-update", &updated_cfg);
    let _ = app_handle.emit("lumaflow://zero-hour-status", &status);
    state.notify_remote_state();
    Ok(clean)
}

#[tauri::command]
fn trigger_zero_hour_test(
    state: State<'_, Arc<AppState>>,
    app_handle: AppHandle,
) -> ZeroHourStatus {
    let base = state.config.read().zero_hour_config.clone();
    let status = state.zero_hour.start_test(&base);
    if status.overlay_active {
        enter_zero_hour_fullscreen(&app_handle, &state);
    }
    let _ = app_handle.emit("lumaflow://zero-hour-status", &status);
    state.notify_remote_state();
    info!("Zero Hour 10s test countdown triggered");
    status
}

#[tauri::command]
fn cancel_zero_hour(
    state: State<'_, Arc<AppState>>,
    app_handle: AppHandle,
) -> Result<ZeroHourStatus, String> {
    let cancelled_test = state.zero_hour.cancel_test();
    exit_zero_hour_fullscreen(&app_handle, &state);
    if !cancelled_test {
        {
            let mut cfg = state.config.write();
            cfg.zero_hour_config.enabled = false;
        }
        state.save_config()?;
        let updated_cfg = state.config.read().clone();
        let _ = app_handle.emit("lumaflow://config-update", &updated_cfg);
    }
    let persisted = state.config.read().zero_hour_config.clone();
    let status = state.zero_hour.current_status(&persisted);
    let _ = app_handle.emit("lumaflow://zero-hour-status", &status);
    state.notify_remote_state();
    info!("Zero Hour cancelled (was_test={cancelled_test})");
    Ok(status)
}

/// Dismisses ONLY the fullscreen overlay and restores the main window while allowing
/// the Zero Hour lighting countdown/show to finish uninterrupted.
#[tauri::command]
fn dismiss_zero_hour_overlay(
    state: State<'_, Arc<AppState>>,
    app_handle: AppHandle,
) -> ZeroHourStatus {
    let persisted = state.config.read().zero_hour_config.clone();
    state.zero_hour.dismiss_overlay(&persisted);
    exit_zero_hour_fullscreen(&app_handle, &state);
    let status = state.zero_hour.current_status(&persisted);
    let _ = app_handle.emit("lumaflow://zero-hour-status", &status);
    info!("Zero Hour fullscreen overlay dismissed by user (lights continue)");
    status
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("lumaflow=info,warn")),
        )
        .try_init();

    let app_state = AppState::new();
    let app_state_exit = Arc::clone(&app_state);
    let initial_remote_pin = app_state.config.read().remote_settings.pin.clone();
    let remote_controller = RemoteController::new(initial_remote_pin);
    let remote_ctrl_setup = Arc::clone(&remote_controller);
    let remote_ctrl_exit = Arc::clone(&remote_controller);

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .manage(Arc::clone(&app_state))
        .manage(Arc::clone(&remote_controller))
        .setup(move |app| {
            if let Some(window) = app.get_webview_window("main") {
                if let Some(icon) = app.default_window_icon() {
                    if let Err(e) = window.set_icon(icon.clone()) {
                        warn!("Nepodařilo se nastavit ikonu okna: {:?}", e);
                    } else {
                        info!("Ikona hlavního okna byla explicitně nastavena");
                    }
                } else {
                    warn!("default_window_icon() vrátilo None");
                }

                #[cfg(target_os = "windows")]
                match window_vibrancy::apply_mica(&window, Some(true)) {
                    Ok(()) => info!("Windows 11 Mica dark vibrancy applied to main window"),
                    Err(mica_err) => {
                        warn!("Could not apply Windows 11 Mica vibrancy: {mica_err}; falling back to Acrylic");
                        if let Err(acrylic_err) =
                            window_vibrancy::apply_acrylic(&window, Some((14, 14, 18, 125)))
                        {
                            warn!("Could not apply Windows Acrylic fallback vibrancy: {acrylic_err}");
                        } else {
                            info!("Windows Acrylic fallback vibrancy applied to main window");
                        }
                    }
                }
            } else {
                warn!("Main window 'main' not found during setup; skipping icon & vibrancy");
            }

            let handle = app.handle().clone();
            // Pre-create hidden overlay windows for all secondary monitors ONCE at startup
            precreate_secondary_zero_hour_overlays(&handle, &app_state);

            audio::spawn_audio_engine(Arc::clone(&app_state));
            spotify::spawn_smtc_monitor(Arc::clone(&app_state), handle.clone());
            ai_engine::spawn_ai_engine(Arc::clone(&app_state), handle.clone());
            drivers::spawn_lighting_supervisor(Arc::clone(&app_state), handle.clone());

            // Strictly opt-in: only start LAN remote if persisted config explicitly enabled it
            let saved_remote = app_state.config.read().remote_settings.clone();
            if saved_remote.enabled {
                let mut boot_remote = saved_remote;
                if remote::validate_pin(&boot_remote.pin).is_err() {
                    boot_remote.pin = remote::generate_random_pin();
                    app_state.config.write().remote_settings.pin = boot_remote.pin.clone();
                    let _ = app_state.save_config();
                }
                let state_for_remote = Arc::clone(&app_state);
                let ctrl_for_remote = Arc::clone(&remote_ctrl_setup);
                let handle_for_remote = handle.clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(e) = ctrl_for_remote
                        .apply_settings(&boot_remote, state_for_remote, handle_for_remote)
                        .await
                    {
                        warn!("Failed auto-starting opt-in LAN remote: {e}");
                    }
                });
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_snapshot,
            list_audio_devices,
            list_audio_apps,
            set_audio_source,
            set_sync_enabled,
            set_language,
            subscribe_audio_telemetry,
            set_global_mode,
            set_mood_override,
            set_effect_style,
            set_palette_only,
            set_beat_blackout,
            update_global_settings,
            get_ai_model_status,
            download_ai_model,
            delete_ai_model,
            open_models_folder,
            upsert_device,
            delete_device,
            set_device_mode,
            set_device_enabled,
            set_device_brightness,
            set_device_static_color,
            pair_hue_bridge,
            list_hue_entertainment_areas,
            test_ha_connection,
            detect_hyperx_keyboard,
            release_hyperx_keyboard,
            detect_trust_gxt160,
            release_trust_gxt160,
            media_control,
            list_track_profiles,
            delete_track_profile,
            clear_track_profiles,
            get_profile_settings,
            set_profile_settings,
            export_track_profile,
            export_all_track_profiles,
            import_track_profile,
            get_remote_settings,
            set_remote_settings,
            set_remote_pin,
            regenerate_remote_pin,
            get_remote_info,
            get_zero_hour_config,
            set_zero_hour_config,
            trigger_zero_hour_test,
            cancel_zero_hour,
            dismiss_zero_hour_overlay,
        ])
        .build(tauri::generate_context!())
        .expect("error while building LumaFlow")
        .run(move |app_handle, event| {
            if let tauri::RunEvent::Exit | tauri::RunEvent::ExitRequested { .. } = event {
                exit_zero_hour_fullscreen(app_handle, &app_state_exit);
                // Immediately shut down LAN remote (send mDNS goodbye & release TCP port)
                remote_ctrl_exit.shutdown_sync();
                // Guarantee all USB HID handles (HyperX & Trust GXT 160) are released on exit
                drivers::hyperx::release_all_hyperx_devices();
                drivers::trust_gxt160::release_all_trust_gxt160_devices();
            }
        });
}
