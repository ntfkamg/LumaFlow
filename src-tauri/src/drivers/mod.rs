pub mod aqara;
pub mod hue;
pub mod hyperx;
pub mod trust_gxt160;
pub mod wled;

use crate::drivers::aqara::AqaraHaDriver;
use crate::drivers::hue::HueEntertainmentDriver;
use crate::drivers::hyperx::{
    register_hyperx_slot, release_hyperx_device, unregister_hyperx_slot, HyperXDriver,
};
use crate::drivers::trust_gxt160::{
    register_trust_gxt160_slot, release_trust_gxt160_device, unregister_trust_gxt160_slot,
    TrustGxt160Driver, MAX_SAFE_FPS, MIN_SAFE_FPS,
};
use crate::drivers::wled::WledDdpDriver;
use crate::effects::EffectsEngine;
use crate::state::{
    AppState, DeviceConfig, DeviceRuntimeStatus, DriverConfig, LightMode, RgbColor,
};
use crate::zero_hour::{AfterZeroHourAction, ZeroHourPhase, ZeroHourStatus};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::async_runtime::JoinHandle;
use tauri::{AppHandle, Emitter};
use tracing::{info, warn};

struct ActiveWorker {
    signature: String,
    handle: JoinHandle<()>,
}

/// Computes a structural signature of a device's network/driver connection settings.
/// Mode, brightness, and static color changes are applied live without restarting the connection!
fn driver_connection_signature(device: &DeviceConfig) -> String {
    let driver_part = match &device.driver {
        DriverConfig::Wled {
            ip,
            port,
            led_count,
            fps,
        } => format!("wled:{ip}:{port}:{led_count}:{fps}"),
        DriverConfig::Hue {
            bridge_ip,
            username,
            client_key,
            application_id,
            entertainment_area_id,
            channel_count,
        } => format!(
            "hue:{bridge_ip}:{username}:{client_key}:{application_id}:{entertainment_area_id}:{channel_count}"
        ),
        DriverConfig::Aqara {
            ha_url,
            access_token,
            entity_id,
            min_interval_ms,
            transition_secs,
        } => format!("aqara:{ha_url}:{access_token}:{entity_id}:{min_interval_ms}:{transition_secs}"),
        DriverConfig::HyperX { columns, fps } => format!("hyperx:{columns}:{fps}"),
        DriverConfig::TrustGxt160 { fps } => format!("trust_gxt160:{fps}"),
    };
    format!("{}:{driver_part}", device.enabled)
}

/// Spawns the non-blocking Tokio lighting supervisor that manages one isolated async task
/// per enabled device and pushes throttled device status snapshots to the UI.
pub fn spawn_lighting_supervisor(state: Arc<AppState>, app_handle: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut workers: HashMap<String, ActiveWorker> = HashMap::new();
        let mut last_revision = 0u64;
        let mut last_zh_status: Option<ZeroHourStatus> = None;
        let mut overlays_open = false;
        let mut status_tick = tokio::time::interval(Duration::from_millis(250));
        status_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        loop {
            status_tick.tick().await;

            // Evaluate scheduled/test Zero Hour lifecycle & handle post-show actions
            let persisted_zh = state.config.read().zero_hour_config.clone();
            let (zh_status, finished_evt) = state.zero_hour.tick_supervisor(&persisted_zh);
            let want_overlay = zh_status.overlay_active;

            if finished_evt.is_some() || (!want_overlay && overlays_open) {
                crate::close_zero_hour_overlays(&app_handle);
                overlays_open = false;
            } else if want_overlay && !overlays_open {
                crate::open_zero_hour_overlays(&app_handle);
                overlays_open = true;
            }

            if let Some((is_test, after_action, hold_color)) = finished_evt {
                if !is_test {
                    info!(
                        "Zero Hour finished -> executing after_action={:?} and disabling repeat",
                        after_action
                    );
                    let mut release_hid = false;
                    {
                        let mut cfg = state.config.write();
                        cfg.zero_hour_config.enabled = false;
                        match after_action {
                            AfterZeroHourAction::ReturnToSync => {}
                            AfterZeroHourAction::StayOff => {
                                cfg.sync_enabled = false;
                                release_hid = true;
                            }
                            AfterZeroHourAction::AmbientHold => {
                                cfg.sync_enabled = true;
                                cfg.global_mode = LightMode::Static;
                                cfg.global_use_album_color = false;
                                cfg.global_static_color = hold_color;
                                cfg.global_brightness = cfg.global_brightness.min(0.45);
                            }
                        }
                    }
                    if release_hid {
                        hyperx::release_all_hyperx_devices();
                        trust_gxt160::release_all_trust_gxt160_devices();
                    }
                    let _ = state.save_config();
                    let updated_cfg = state.config.read().clone();
                    let _ = app_handle.emit("lumaflow://config-update", &updated_cfg);
                } else {
                    info!("Zero Hour 10s test run completed");
                }
                let _ = app_handle.emit("lumaflow://zero-hour-status", &zh_status);
                state.notify_remote_state();
                last_zh_status = Some(zh_status);
            } else {
                let status_changed = match &last_zh_status {
                    None => true,
                    Some(prev) => {
                        prev.state != zh_status.state
                            || prev.enabled != zh_status.enabled
                            || prev.is_test != zh_status.is_test
                            || prev.overlay_active != zh_status.overlay_active
                            || prev.seconds_remaining != zh_status.seconds_remaining
                            || prev.preset != zh_status.preset
                    }
                };
                if status_changed {
                    let _ = app_handle.emit("lumaflow://zero-hour-status", &zh_status);
                    state.notify_remote_state();
                    last_zh_status = Some(zh_status);
                }
            }

            let rev = state.current_config_revision();
            if rev != last_revision {
                last_revision = rev;
                reconcile_workers(&state, &mut workers);
            }

            let statuses = state.device_statuses.read().clone();
            let _ = app_handle.emit("lumaflow://device-statuses", &statuses);
        }
    });
}

fn reconcile_workers(state: &Arc<AppState>, workers: &mut HashMap<String, ActiveWorker>) {
    let devices = state.config.read().devices.clone();
    let mut desired_ids = HashMap::new();
    for dev in devices {
        desired_ids.insert(dev.id.clone(), dev);
    }

    // Stop removed or disabled devices
    let existing_ids: Vec<String> = workers.keys().cloned().collect();
    for id in existing_ids {
        let should_stop = match desired_ids.get(&id) {
            None => true,
            Some(dev) => {
                !dev.enabled
                    || workers
                        .get(&id)
                        .map(|w| w.signature != driver_connection_signature(dev))
                        .unwrap_or(true)
            }
        };
        if should_stop {
            // Immediately release any USB HID handle (HyperX / Trust GXT 160) synchronously before aborting task
            if !desired_ids.contains_key(&id) {
                unregister_hyperx_slot(&id);
                unregister_trust_gxt160_slot(&id);
            } else {
                release_hyperx_device(&id);
                release_trust_gxt160_device(&id);
            }
            if let Some(worker) = workers.remove(&id) {
                worker.handle.abort();
            }
            if !desired_ids.contains_key(&id) {
                state.device_statuses.write().remove(&id);
            }
        }
    }

    // Start new or reconfigured enabled devices
    for (id, dev) in desired_ids {
        if !dev.enabled {
            state.update_device_status(DeviceRuntimeStatus {
                id: id.clone(),
                connected: false,
                status_text: "Pozastaveno".to_string(),
                last_error: None,
                fps_actual: 0.0,
                last_color: RgbColor::BLACK,
                packets_sent: 0,
            });
            continue;
        }

        if workers.contains_key(&id) {
            continue;
        }

        let sig = driver_connection_signature(&dev);
        let state_clone = Arc::clone(state);
        let handle = match dev.driver.clone() {
            DriverConfig::Wled {
                ip,
                port,
                led_count,
                fps,
            } => tauri::async_runtime::spawn(run_wled_worker(
                state_clone,
                id.clone(),
                ip,
                port,
                led_count,
                fps,
            )),
            DriverConfig::Hue {
                bridge_ip,
                username,
                client_key,
                application_id,
                entertainment_area_id,
                channel_count,
            } => tauri::async_runtime::spawn(run_hue_worker(
                state_clone,
                id.clone(),
                bridge_ip,
                username,
                client_key,
                application_id,
                entertainment_area_id,
                channel_count,
            )),
            DriverConfig::Aqara {
                ha_url,
                access_token,
                entity_id,
                min_interval_ms,
                transition_secs,
            } => tauri::async_runtime::spawn(run_aqara_worker(
                state_clone,
                id.clone(),
                ha_url,
                access_token,
                entity_id,
                min_interval_ms,
                transition_secs,
            )),
            DriverConfig::HyperX { columns, fps } => {
                tauri::async_runtime::spawn(run_hyperx_worker(
                    state_clone,
                    id.clone(),
                    columns,
                    fps,
                ))
            }
            DriverConfig::TrustGxt160 { fps } => {
                tauri::async_runtime::spawn(run_trust_gxt160_worker(
                    state_clone,
                    id.clone(),
                    fps,
                ))
            }
        };

        workers.insert(
            id,
            ActiveWorker {
                signature: sig,
                handle,
            },
        );
    }
}

fn find_device(state: &AppState, id: &str) -> Option<DeviceConfig> {
    state
        .config
        .read()
        .devices
        .iter()
        .find(|d| d.id == id)
        .cloned()
}

async fn run_wled_worker(
    state: Arc<AppState>,
    device_id: String,
    ip: String,
    port: u16,
    led_count: u16,
    fps: u8,
) {
    let target_fps = fps.clamp(10, 60) as f32;
    let frame_period = Duration::from_secs_f32(1.0 / target_fps);
    let mut effects = EffectsEngine::new();
    let mut packets_sent = 0u64;

    loop {
        // Strict startup / Idle guard: NEVER connect or transmit packets while both sync & Zero Hour are Idle/Off
        if !state.should_drive_lights() {
            state.update_device_status(DeviceRuntimeStatus {
                id: device_id.clone(),
                connected: false,
                status_text: "Idle / Off".to_string(),
                last_error: None,
                fps_actual: 0.0,
                last_color: RgbColor::BLACK,
                packets_sent,
            });
            tokio::time::sleep(Duration::from_millis(250)).await;
            continue;
        }

        let mut driver = match WledDdpDriver::connect(&ip, port).await {
            Ok(d) => {
                info!("WLED DDP worker ready for {ip}:{port} ({led_count} LEDs @ {target_fps} FPS)");
                d
            }
            Err(err) => {
                state.update_device_status(DeviceRuntimeStatus {
                    id: device_id.clone(),
                    connected: false,
                    status_text: "Chyba připojení".to_string(),
                    last_error: Some(err),
                    fps_actual: 0.0,
                    last_color: RgbColor::BLACK,
                    packets_sent,
                });
                tokio::time::sleep(Duration::from_secs(3)).await;
                continue;
            }
        };

        let mut tick = tokio::time::interval(frame_period);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut last_frame = Instant::now();
        let mut fps_window_start = Instant::now();
        let mut frames_in_window = 0u32;
        let mut measured_fps = target_fps;
        let mut was_sync_enabled = false;

        loop {
            tick.tick().await;
            let now = Instant::now();
            let dt = now.duration_since(last_frame).as_secs_f32().clamp(0.004, 0.1);
            last_frame = now;

            let Some(device) = find_device(&state, &device_id) else {
                return;
            };
            let global = state.config.read().clone();

            if !state.should_drive_lights() {
                if was_sync_enabled {
                    let calm = state
                        .mood
                        .read()
                        .palette
                        .first()
                        .copied()
                        .unwrap_or_default()
                        .scale(0.18 * (device.brightness * global.global_brightness).clamp(0.0, 1.0));
                    let calm_frame = vec![calm; led_count.max(1) as usize];
                    let _ = driver.send_frame(&calm_frame).await;
                }
                state.update_device_status(DeviceRuntimeStatus {
                    id: device_id.clone(),
                    connected: false,
                    status_text: "Idle / Off".to_string(),
                    last_error: None,
                    fps_actual: 0.0,
                    last_color: RgbColor::BLACK,
                    packets_sent,
                });
                break;
            }
            was_sync_enabled = true;

            // Zero Hour absolute priority override over music & AI engine
            let (pixels, zh_tag) = if let Some((zh_pixels, zh_phase, secs_rem)) =
                state.zero_hour.render_override_pixels(
                    &global.zero_hour_config,
                    led_count.max(1) as usize,
                    device.brightness,
                    global.global_brightness,
                ) {
                let tag = match zh_phase {
                    ZeroHourPhase::Countdown => Some(format!("ZERO HOUR T-{secs_rem}")),
                    ZeroHourPhase::Show => Some("ZERO HOUR SHOW".to_string()),
                    _ => None,
                };
                (zh_pixels, tag)
            } else {
                let audio = state.latest_audio.read().clone();
                let mood = state.mood.read().clone();
                let media = state.media.read().clone();
                let rendered = effects.render_device_pixels(
                    &device,
                    led_count.max(1) as usize,
                    &audio,
                    &mood,
                    &media,
                    &global,
                    dt,
                );
                (rendered, None)
            };
            let avg = EffectsEngine::average_color(&pixels);

            match driver.send_frame(&pixels).await {
                Ok(n) => {
                    packets_sent += n;
                    frames_in_window += 1;
                    let elapsed = fps_window_start.elapsed().as_secs_f32();
                    if elapsed >= 1.0 {
                        measured_fps = frames_in_window as f32 / elapsed;
                        frames_in_window = 0;
                        fps_window_start = Instant::now();
                    }

                    state.update_device_status(DeviceRuntimeStatus {
                        id: device_id.clone(),
                        connected: true,
                        status_text: zh_tag.unwrap_or_else(|| format!("DDP Stream ({ip}:{port})")),
                        last_error: None,
                        fps_actual: measured_fps,
                        last_color: avg,
                        packets_sent,
                    });
                }
                Err(err) => {
                    warn!("WLED DDP error ({ip}:{port}): {err}");
                    state.update_device_status(DeviceRuntimeStatus {
                        id: device_id.clone(),
                        connected: false,
                        status_text: "UDP chyba".to_string(),
                        last_error: Some(err),
                        fps_actual: 0.0,
                        last_color: avg,
                        packets_sent,
                    });
                    tokio::time::sleep(Duration::from_secs(2)).await;
                    break;
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_hue_worker(
    state: Arc<AppState>,
    device_id: String,
    bridge_ip: String,
    username: String,
    client_key: String,
    application_id: String,
    entertainment_area_id: String,
    channel_count: u8,
) {
    let mut effects = EffectsEngine::new();
    let mut packets_sent = 0u64;
    let channels = channel_count.clamp(1, 20) as usize;

    loop {
        // Strict startup / Idle guard: NEVER open Hue DTLS Entertainment session while sync & Zero Hour are Idle/Off
        if !state.should_drive_lights() {
            state.update_device_status(DeviceRuntimeStatus {
                id: device_id.clone(),
                connected: false,
                status_text: "Idle / Off".to_string(),
                last_error: None,
                fps_actual: 0.0,
                last_color: RgbColor::BLACK,
                packets_sent,
            });
            tokio::time::sleep(Duration::from_millis(250)).await;
            continue;
        }

        state.update_device_status(DeviceRuntimeStatus {
            id: device_id.clone(),
            connected: false,
            status_text: "DTLS handshake...".to_string(),
            last_error: None,
            fps_actual: 0.0,
            last_color: RgbColor::BLACK,
            packets_sent,
        });

        let mut driver = match HueEntertainmentDriver::connect(
            &bridge_ip,
            &username,
            &client_key,
            &application_id,
            &entertainment_area_id,
        )
        .await
        {
            Ok(d) => {
                info!("Hue Entertainment v2 DTLS session active on {bridge_ip}:2100");
                d
            }
            Err(err) => {
                warn!("Hue Entertainment connect failed: {err}");
                state.update_device_status(DeviceRuntimeStatus {
                    id: device_id.clone(),
                    connected: false,
                    status_text: "Nepřipojeno".to_string(),
                    last_error: Some(err),
                    fps_actual: 0.0,
                    last_color: RgbColor::BLACK,
                    packets_sent,
                });
                tokio::time::sleep(Duration::from_secs(4)).await;
                continue;
            }
        };

        // Philips Hue Entertainment API v2 natively targets 50 Hz (~20 ms)
        let mut tick = tokio::time::interval(Duration::from_millis(20));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut last_frame = Instant::now();
        let mut fps_window_start = Instant::now();
        let mut frames_in_window = 0u32;
        let mut measured_fps = 50.0f32;
        let mut was_sync_enabled = false;

        loop {
            tick.tick().await;
            let now = Instant::now();
            let dt = now.duration_since(last_frame).as_secs_f32().clamp(0.005, 0.1);
            last_frame = now;

            let Some(device) = find_device(&state, &device_id) else {
                driver.stop().await;
                return;
            };
            let global = state.config.read().clone();

            if !state.should_drive_lights() {
                if was_sync_enabled {
                    let calm = state
                        .mood
                        .read()
                        .palette
                        .first()
                        .copied()
                        .unwrap_or_default()
                        .scale(0.24 * (device.brightness * global.global_brightness).clamp(0.0, 1.0));
                    let calm_channels = vec![calm; channels];
                    let _ = driver.send_channels(&calm_channels).await;
                }
                driver.stop().await;
                state.update_device_status(DeviceRuntimeStatus {
                    id: device_id.clone(),
                    connected: false,
                    status_text: "Idle / Off".to_string(),
                    last_error: None,
                    fps_actual: 0.0,
                    last_color: RgbColor::BLACK,
                    packets_sent,
                });
                break;
            }
            was_sync_enabled = true;

            // Zero Hour absolute priority override over music & AI engine
            let (ch_colors, zh_tag) = if let Some((zh_pixels, zh_phase, secs_rem)) =
                state.zero_hour.render_override_pixels(
                    &global.zero_hour_config,
                    channels,
                    device.brightness,
                    global.global_brightness,
                ) {
                let tag = match zh_phase {
                    ZeroHourPhase::Countdown => Some(format!("ZERO HOUR T-{secs_rem}")),
                    ZeroHourPhase::Show => Some("ZERO HOUR SHOW".to_string()),
                    _ => None,
                };
                (zh_pixels, tag)
            } else {
                let audio = state.latest_audio.read().clone();
                let mood = state.mood.read().clone();
                let media = state.media.read().clone();
                let rendered = effects.render_device_pixels(
                    &device,
                    channels,
                    &audio,
                    &mood,
                    &media,
                    &global,
                    dt,
                );
                (rendered, None)
            };
            let avg = EffectsEngine::average_color(&ch_colors);

            match driver.send_channels(&ch_colors).await {
                Ok(()) => {
                    packets_sent += 1;
                    frames_in_window += 1;
                    let elapsed = fps_window_start.elapsed().as_secs_f32();
                    if elapsed >= 1.0 {
                        measured_fps = frames_in_window as f32 / elapsed;
                        frames_in_window = 0;
                        fps_window_start = Instant::now();
                    }

                    state.update_device_status(DeviceRuntimeStatus {
                        id: device_id.clone(),
                        connected: true,
                        status_text: zh_tag.unwrap_or_else(|| "DTLS/UDP :2100".to_string()),
                        last_error: None,
                        fps_actual: measured_fps,
                        last_color: avg,
                        packets_sent,
                    });
                }
                Err(err) => {
                    warn!("Hue Entertainment stream interrupted: {err}");
                    driver.stop().await;
                    state.update_device_status(DeviceRuntimeStatus {
                        id: device_id.clone(),
                        connected: false,
                        status_text: "DTLS odpojeno".to_string(),
                        last_error: Some(err),
                        fps_actual: 0.0,
                        last_color: avg,
                        packets_sent,
                    });
                    tokio::time::sleep(Duration::from_secs(3)).await;
                    break;
                }
            }
        }
    }
}

async fn run_aqara_worker(
    state: Arc<AppState>,
    device_id: String,
    ha_url: String,
    access_token: String,
    entity_id: String,
    min_interval_ms: u64,
    transition_secs: f32,
) {
    let mut effects = EffectsEngine::new();
    let mut packets_sent = 0u64;

    loop {
        // Strict startup / Idle guard: NEVER connect HA WebSocket or send Zigbee commands while sync & Zero Hour are Idle/Off
        if !state.should_drive_lights() {
            state.update_device_status(DeviceRuntimeStatus {
                id: device_id.clone(),
                connected: false,
                status_text: "Idle / Off".to_string(),
                last_error: None,
                fps_actual: 0.0,
                last_color: RgbColor::BLACK,
                packets_sent,
            });
            tokio::time::sleep(Duration::from_millis(250)).await;
            continue;
        }

        state.update_device_status(DeviceRuntimeStatus {
            id: device_id.clone(),
            connected: false,
            status_text: "HA WebSocket...".to_string(),
            last_error: None,
            fps_actual: 0.0,
            last_color: RgbColor::BLACK,
            packets_sent,
        });

        let mut driver = match AqaraHaDriver::connect(
            &ha_url,
            &access_token,
            &entity_id,
            min_interval_ms,
            transition_secs,
        )
        .await
        {
            Ok(d) => {
                info!("Aqara Home Assistant WebSocket connected for {entity_id}");
                d
            }
            Err(err) => {
                warn!("Aqara HA connect failed: {err}");
                state.update_device_status(DeviceRuntimeStatus {
                    id: device_id.clone(),
                    connected: false,
                    status_text: "HA odpojeno".to_string(),
                    last_error: Some(err),
                    fps_actual: 0.0,
                    last_color: RgbColor::BLACK,
                    packets_sent,
                });
                tokio::time::sleep(Duration::from_secs(5)).await;
                continue;
            }
        };

        // Sample the ambient engine at 10 Hz for smooth EMA accumulation, while the driver
        // strictly enforces >= 1500ms Zigbee rate-limiting before issuing any HA call_service.
        let mut tick = tokio::time::interval(Duration::from_millis(100));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut last_frame = Instant::now();
        let mut last_zh_stage: Option<u32> = None;

        loop {
            tick.tick().await;
            let now = Instant::now();
            let dt = now.duration_since(last_frame).as_secs_f32().clamp(0.02, 0.25);
            last_frame = now;

            let Some(device) = find_device(&state, &device_id) else {
                driver.close().await;
                return;
            };
            let global = state.config.read().clone();
            if !state.should_drive_lights() {
                driver.close().await;
                state.update_device_status(DeviceRuntimeStatus {
                    id: device_id.clone(),
                    connected: false,
                    status_text: "Idle / Off".to_string(),
                    last_error: None,
                    fps_actual: 0.0,
                    last_color: RgbColor::BLACK,
                    packets_sent,
                });
                break;
            }

            // Zigbee-safe Zero Hour milestone override (avoids flooding Zigbee during rapid countdown flashes)
            let (ambient, brightness, should_send, zh_tag) = if let Some((
                stage_id,
                zh_color,
                zh_bright,
                zh_phase,
            )) = state.zero_hour.render_aqara_keyframe(
                &global.zero_hour_config,
                device.brightness,
                global.global_brightness,
            ) {
                let stage_changed = last_zh_stage != Some(stage_id);
                let tag = match zh_phase {
                    ZeroHourPhase::Countdown => Some("ZERO HOUR (Zigbee-safe)".to_string()),
                    ZeroHourPhase::Show => Some("ZERO HOUR SHOW".to_string()),
                    _ => None,
                };
                (zh_color, zh_bright, stage_changed, tag)
            } else {
                last_zh_stage = None;
                let audio = state.latest_audio.read().clone();
                let mood = state.mood.read().clone();
                let media = state.media.read().clone();
                let pixels =
                    effects.render_device_pixels(&device, 1, &audio, &mood, &media, &global, dt);
                let fallback = pixels.first().copied().unwrap_or_default();
                let amb = effects.smoothed_ambient_color(&device_id, fallback);
                let bright = (device.brightness * global.global_brightness).clamp(0.05, 1.0);
                (amb, bright, true, None)
            };

            if !should_send {
                continue;
            }

            match driver.maybe_send_color(ambient, brightness).await {
                Ok(dispatched) => {
                    if dispatched {
                        packets_sent += 1;
                        if let Some((stage_id, _, _, _)) = state.zero_hour.render_aqara_keyframe(
                            &global.zero_hour_config,
                            device.brightness,
                            global.global_brightness,
                        ) {
                            last_zh_stage = Some(stage_id);
                        }
                    }
                    state.update_device_status(DeviceRuntimeStatus {
                        id: device_id.clone(),
                        connected: true,
                        status_text: zh_tag.unwrap_or_else(|| {
                            format!(
                                "HA WS ({:.1}s Zigbee limit)",
                                min_interval_ms.max(1500) as f32 / 1000.0
                            )
                        }),
                        last_error: None,
                        fps_actual: 1000.0 / min_interval_ms.max(1500) as f32,
                        last_color: ambient,
                        packets_sent,
                    });
                }
                Err(err) => {
                    warn!("Aqara HA WebSocket error: {err}");
                    driver.close().await;
                    state.update_device_status(DeviceRuntimeStatus {
                        id: device_id.clone(),
                        connected: false,
                        status_text: "WS chyba".to_string(),
                        last_error: Some(err),
                        fps_actual: 0.0,
                        last_color: ambient,
                        packets_sent,
                    });
                    tokio::time::sleep(Duration::from_secs(4)).await;
                    break;
                }
            }
        }
    }
}

/// Non-blocking HyperX Alloy Origins USB HID worker (up to 60 FPS).
/// Strictly releases the USB HID handle & restores onboard lighting whenever
/// `sync_enabled == false`, `device.enabled == false`, or on USB disconnect / app exit.
async fn run_hyperx_worker(
    state: Arc<AppState>,
    device_id: String,
    columns: u16,
    fps: u8,
) {
    let target_fps = fps.clamp(15, 60) as f32;
    let frame_period = Duration::from_secs_f32(1.0 / target_fps);
    let slot = register_hyperx_slot(&device_id);
    let mut effects = EffectsEngine::new();
    let mut packets_sent = 0u64;

    loop {
        let Some(device) = find_device(&state, &device_id) else {
            release_hyperx_device(&device_id);
            return;
        };
        let sync_enabled = state.should_drive_lights();

        // Safety guarantee: NEVER hold an open USB HID handle when sync/Zero Hour or device is disabled!
        if !sync_enabled || !device.enabled {
            release_hyperx_device(&device_id);
            state.update_device_status(DeviceRuntimeStatus {
                id: device_id.clone(),
                connected: false,
                status_text: if !sync_enabled {
                    "Idle / Off (onboard)".to_string()
                } else {
                    "Pozastaveno (onboard)".to_string()
                },
                last_error: None,
                fps_actual: 0.0,
                last_color: RgbColor::BLACK,
                packets_sent,
            });
            tokio::time::sleep(Duration::from_millis(250)).await;
            continue;
        }

        // Open USB HID handle on a blocking thread so Tokio async workers stay responsive
        let connect_res = tokio::task::spawn_blocking(HyperXDriver::connect).await;
        let (product_name, effective_cols) = match connect_res {
            Ok(Ok(drv)) => {
                let name = drv.product_name.clone();
                let cols = drv.key_columns.max(columns).clamp(8, 24) as usize;
                *slot.lock() = Some(drv);
                (name, cols)
            }
            Ok(Err(err)) => {
                state.update_device_status(DeviceRuntimeStatus {
                    id: device_id.clone(),
                    connected: false,
                    status_text: "USB klávesnice nenalezena".to_string(),
                    last_error: Some(err),
                    fps_actual: 0.0,
                    last_color: RgbColor::BLACK,
                    packets_sent,
                });
                tokio::time::sleep(Duration::from_secs(2)).await;
                continue;
            }
            Err(join_err) => {
                warn!("HyperX connect task join error: {join_err}");
                tokio::time::sleep(Duration::from_secs(2)).await;
                continue;
            }
        };

        let mut tick = tokio::time::interval(frame_period);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut last_frame = Instant::now();
        let mut fps_window_start = Instant::now();
        let mut frames_in_window = 0u32;
        let mut measured_fps = target_fps;

        loop {
            tick.tick().await;
            let now = Instant::now();
            let dt = now.duration_since(last_frame).as_secs_f32().clamp(0.004, 0.1);
            last_frame = now;

            let Some(device) = find_device(&state, &device_id) else {
                release_hyperx_device(&device_id);
                return;
            };
            let global = state.config.read().clone();

            if !state.should_drive_lights() || !device.enabled {
                release_hyperx_device(&device_id);
                state.update_device_status(DeviceRuntimeStatus {
                    id: device_id.clone(),
                    connected: false,
                    status_text: "USB uvolněno (onboard)".to_string(),
                    last_error: None,
                    fps_actual: 0.0,
                    last_color: RgbColor::BLACK,
                    packets_sent,
                });
                break;
            }

            // Zero Hour absolute priority override over music & AI engine
            let (pixels, zh_tag) = if let Some((zh_pixels, zh_phase, secs_rem)) =
                state.zero_hour.render_override_pixels(
                    &global.zero_hour_config,
                    effective_cols,
                    device.brightness,
                    global.global_brightness,
                ) {
                let tag = match zh_phase {
                    ZeroHourPhase::Countdown => Some(format!("ZERO HOUR T-{secs_rem}")),
                    ZeroHourPhase::Show => Some("ZERO HOUR SHOW".to_string()),
                    _ => None,
                };
                (zh_pixels, tag)
            } else {
                let audio = state.latest_audio.read().clone();
                let mood = state.mood.read().clone();
                let media = state.media.read().clone();
                let rendered = effects.render_device_pixels(
                    &device,
                    effective_cols,
                    &audio,
                    &mood,
                    &media,
                    &global,
                    dt,
                );
                (rendered, None)
            };
            let avg = EffectsEngine::average_color(&pixels);

            let slot_clone = Arc::clone(&slot);
            let send_res = tokio::task::spawn_blocking(move || {
                let mut guard = slot_clone.lock();
                match guard.as_mut() {
                    Some(drv) => drv.send_frame(&pixels),
                    None => Err("USB HID handle byl uvolněn".to_string()),
                }
            })
            .await;

            match send_res {
                Ok(Ok(())) => {
                    packets_sent += 1;
                    frames_in_window += 1;
                    let elapsed = fps_window_start.elapsed().as_secs_f32();
                    if elapsed >= 1.0 {
                        measured_fps = frames_in_window as f32 / elapsed;
                        frames_in_window = 0;
                        fps_window_start = Instant::now();
                    }

                    state.update_device_status(DeviceRuntimeStatus {
                        id: device_id.clone(),
                        connected: true,
                        status_text: zh_tag.unwrap_or_else(|| format!("USB HID ({product_name})")),
                        last_error: None,
                        fps_actual: measured_fps,
                        last_color: avg,
                        packets_sent,
                    });
                }
                Ok(Err(err)) => {
                    warn!("HyperX USB HID write interrupted: {err}");
                    release_hyperx_device(&device_id);
                    state.update_device_status(DeviceRuntimeStatus {
                        id: device_id.clone(),
                        connected: false,
                        status_text: "USB odpojeno — čekám na připojení".to_string(),
                        last_error: Some(err),
                        fps_actual: 0.0,
                        last_color: RgbColor::BLACK,
                        packets_sent,
                    });
                    tokio::time::sleep(Duration::from_millis(2500)).await;
                    break;
                }
                Err(_) => {
                    release_hyperx_device(&device_id);
                    tokio::time::sleep(Duration::from_secs(2)).await;
                    break;
                }
            }
        }
    }
}

/// Non-blocking Trust GXT 160 Ture USB HID worker (strictly rate-limited to 1–15 FPS).
/// Protects internal mouse memory & cursor smoothness via minimum write intervals + RGB delta-check.
/// Immediately releases all USB HID handles whenever `sync_enabled == false`, `device.enabled == false`,
/// or on USB disconnect / app exit.
async fn run_trust_gxt160_worker(state: Arc<AppState>, device_id: String, fps: u8) {
    let safe_fps = fps.clamp(MIN_SAFE_FPS, MAX_SAFE_FPS);
    let tick_ms = (1000u64 / safe_fps as u64).max(67);
    let frame_period = Duration::from_millis(tick_ms);
    let slot = register_trust_gxt160_slot(&device_id);
    let mut effects = EffectsEngine::new();
    let mut packets_sent = 0u64;

    loop {
        let Some(device) = find_device(&state, &device_id) else {
            release_trust_gxt160_device(&device_id);
            return;
        };
        let sync_enabled = state.should_drive_lights();

        // Safety guarantee: NEVER hold an open USB HID handle when sync/Zero Hour or device is disabled!
        if !sync_enabled || !device.enabled {
            release_trust_gxt160_device(&device_id);
            state.update_device_status(DeviceRuntimeStatus {
                id: device_id.clone(),
                connected: false,
                status_text: if !sync_enabled {
                    "Idle / Off".to_string()
                } else {
                    "Pozastaveno".to_string()
                },
                last_error: None,
                fps_actual: 0.0,
                last_color: RgbColor::BLACK,
                packets_sent,
            });
            tokio::time::sleep(Duration::from_millis(250)).await;
            continue;
        }

        // Open USB HID handle(s) on a blocking thread so Tokio async runtime stays responsive
        let connect_res =
            tokio::task::spawn_blocking(move || TrustGxt160Driver::connect(safe_fps)).await;
        let product_name = match connect_res {
            Ok(Ok(drv)) => {
                let name = drv.product_name.clone();
                *slot.lock() = Some(drv);
                name
            }
            Ok(Err(err)) => {
                state.update_device_status(DeviceRuntimeStatus {
                    id: device_id.clone(),
                    connected: false,
                    status_text: "USB myš nenalezena".to_string(),
                    last_error: Some(err),
                    fps_actual: 0.0,
                    last_color: RgbColor::BLACK,
                    packets_sent,
                });
                tokio::time::sleep(Duration::from_secs(2)).await;
                continue;
            }
            Err(join_err) => {
                warn!("Trust GXT 160 connect task join error: {join_err}");
                tokio::time::sleep(Duration::from_secs(2)).await;
                continue;
            }
        };

        let mut tick = tokio::time::interval(frame_period);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut last_frame = Instant::now();
        let mut fps_window_start = Instant::now();
        let mut writes_in_window = 0u32;
        let mut measured_fps = 0.0f32;

        loop {
            tick.tick().await;
            let now = Instant::now();
            let dt = now.duration_since(last_frame).as_secs_f32().clamp(0.02, 0.25);
            last_frame = now;

            let Some(device) = find_device(&state, &device_id) else {
                release_trust_gxt160_device(&device_id);
                return;
            };
            let global = state.config.read().clone();

            if !state.should_drive_lights() || !device.enabled {
                release_trust_gxt160_device(&device_id);
                state.update_device_status(DeviceRuntimeStatus {
                    id: device_id.clone(),
                    connected: false,
                    status_text: "USB uvolněno".to_string(),
                    last_error: None,
                    fps_actual: 0.0,
                    last_color: RgbColor::BLACK,
                    packets_sent,
                });
                break;
            }

            // Zero Hour override (still strictly rate-limited by TrustGxt160Driver <= 15 FPS)
            let (pixels, zh_tag) = if let Some((zh_pixels, zh_phase, secs_rem)) =
                state.zero_hour.render_override_pixels(
                    &global.zero_hour_config,
                    1,
                    device.brightness,
                    global.global_brightness,
                ) {
                let tag = match zh_phase {
                    ZeroHourPhase::Countdown => Some(format!("ZERO HOUR T-{secs_rem}")),
                    ZeroHourPhase::Show => Some("ZERO HOUR SHOW".to_string()),
                    _ => None,
                };
                (zh_pixels, tag)
            } else {
                let audio = state.latest_audio.read().clone();
                let mood = state.mood.read().clone();
                let media = state.media.read().clone();
                let rendered =
                    effects.render_device_pixels(&device, 1, &audio, &mood, &media, &global, dt);
                (rendered, None)
            };
            let color = EffectsEngine::average_color(&pixels);

            let slot_clone = Arc::clone(&slot);
            let send_res = tokio::task::spawn_blocking(move || {
                let mut guard = slot_clone.lock();
                match guard.as_mut() {
                    Some(drv) => drv.send_color(color.r, color.g, color.b),
                    None => Err("USB HID handle byl uvolněn".to_string()),
                }
            })
            .await;

            match send_res {
                Ok(Ok(dispatched)) => {
                    if dispatched {
                        packets_sent += 1;
                        writes_in_window += 1;
                    }
                    let elapsed = fps_window_start.elapsed().as_secs_f32();
                    if elapsed >= 1.0 {
                        measured_fps = writes_in_window as f32 / elapsed;
                        writes_in_window = 0;
                        fps_window_start = Instant::now();
                    }

                    state.update_device_status(DeviceRuntimeStatus {
                        id: device_id.clone(),
                        connected: true,
                        status_text: zh_tag.unwrap_or_else(|| {
                            format!("USB HID ({product_name}, limit {safe_fps} FPS)")
                        }),
                        last_error: None,
                        fps_actual: measured_fps,
                        last_color: color,
                        packets_sent,
                    });
                }
                Ok(Err(err)) => {
                    warn!("Trust GXT 160 USB HID write interrupted: {err}");
                    release_trust_gxt160_device(&device_id);
                    state.update_device_status(DeviceRuntimeStatus {
                        id: device_id.clone(),
                        connected: false,
                        status_text: "USB odpojeno — čekám na připojení".to_string(),
                        last_error: Some(err),
                        fps_actual: 0.0,
                        last_color: RgbColor::BLACK,
                        packets_sent,
                    });
                    tokio::time::sleep(Duration::from_millis(2500)).await;
                    break;
                }
                Err(_) => {
                    release_trust_gxt160_device(&device_id);
                    tokio::time::sleep(Duration::from_secs(2)).await;
                    break;
                }
            }
        }
    }
}
