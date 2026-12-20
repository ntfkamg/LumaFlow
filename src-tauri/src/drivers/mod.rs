pub mod aqara;
pub mod hue;
pub mod wled;

use crate::drivers::aqara::AqaraHaDriver;
use crate::drivers::hue::HueEntertainmentDriver;
use crate::drivers::wled::WledDdpDriver;
use crate::effects::EffectsEngine;
use crate::state::{AppState, DeviceConfig, DeviceRuntimeStatus, DriverConfig, RgbColor};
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
    };
    format!("{}:{driver_part}", device.enabled)
}

/// Spawns the non-blocking Tokio lighting supervisor that manages one isolated async task
/// per enabled device and pushes throttled device status snapshots to the UI.
pub fn spawn_lighting_supervisor(state: Arc<AppState>, app_handle: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut workers: HashMap<String, ActiveWorker> = HashMap::new();
        let mut last_revision = 0u64;
        let mut status_tick = tokio::time::interval(Duration::from_millis(250));
        status_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        loop {
            status_tick.tick().await;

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
        let mut was_sync_enabled = true;

        loop {
            tick.tick().await;
            let now = Instant::now();
            let dt = now.duration_since(last_frame).as_secs_f32().clamp(0.004, 0.1);
            last_frame = now;

            let Some(device) = find_device(&state, &device_id) else {
                return;
            };
            let global = state.config.read().clone();

            if !global.sync_enabled {
                if was_sync_enabled {
                    was_sync_enabled = false;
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
                    connected: true,
                    status_text: "Sync pozastaven".to_string(),
                    last_error: None,
                    fps_actual: 0.0,
                    last_color: RgbColor::BLACK,
                    packets_sent,
                });
                continue;
            }
            was_sync_enabled = true;

            let audio = state.latest_audio.read().clone();
            let mood = state.mood.read().clone();
            let media = state.media.read().clone();

            let pixels = effects.render_device_pixels(
                &device,
                led_count.max(1) as usize,
                &audio,
                &mood,
                &media,
                &global,
                dt,
            );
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
                        status_text: format!("DDP Stream ({ip}:{port})"),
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
        let mut was_sync_enabled = true;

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

            if !global.sync_enabled {
                if was_sync_enabled {
                    was_sync_enabled = false;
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
                state.update_device_status(DeviceRuntimeStatus {
                    id: device_id.clone(),
                    connected: true,
                    status_text: "Sync pozastaven".to_string(),
                    last_error: None,
                    fps_actual: 0.0,
                    last_color: RgbColor::BLACK,
                    packets_sent,
                });
                continue;
            }
            was_sync_enabled = true;

            let audio = state.latest_audio.read().clone();
            let mood = state.mood.read().clone();
            let media = state.media.read().clone();

            let ch_colors = effects.render_device_pixels(
                &device,
                channels,
                &audio,
                &mood,
                &media,
                &global,
                dt,
            );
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
                        status_text: "DTLS/UDP :2100".to_string(),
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
            if !global.sync_enabled {
                state.update_device_status(DeviceRuntimeStatus {
                    id: device_id.clone(),
                    connected: true,
                    status_text: "Sync pozastaven".to_string(),
                    last_error: None,
                    fps_actual: 0.0,
                    last_color: RgbColor::BLACK,
                    packets_sent,
                });
                continue;
            }

            let audio = state.latest_audio.read().clone();
            let mood = state.mood.read().clone();
            let media = state.media.read().clone();

            let pixels = effects.render_device_pixels(&device, 1, &audio, &mood, &media, &global, dt);
            let fallback = pixels.first().copied().unwrap_or_default();
            let ambient = effects.smoothed_ambient_color(&device_id, fallback);
            let brightness = (device.brightness * global.global_brightness).clamp(0.05, 1.0);

            match driver.maybe_send_color(ambient, brightness).await {
                Ok(dispatched) => {
                    if dispatched {
                        packets_sent += 1;
                    }
                    state.update_device_status(DeviceRuntimeStatus {
                        id: device_id.clone(),
                        connected: true,
                        status_text: format!(
                            "HA WS ({:.1}s Zigbee limit)",
                            min_interval_ms.max(1500) as f32 / 1000.0
                        ),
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
