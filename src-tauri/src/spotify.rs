use crate::color::{enrich_palette_smart, hue_distance_deg};
use crate::state::{AppState, MediaState, RgbColor};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use image::imageops::FilterType;
use image::GenericImageView;
use std::io::Cursor;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tracing::{info, warn};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession, GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Storage::Streams::DataReader;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

/// Spawns a dedicated Windows SMTC monitor thread that tracks Spotify / active Windows
/// media sessions without needing Spotify Web API or OAuth tokens.
pub fn spawn_smtc_monitor(state: Arc<AppState>, app_handle: AppHandle) {
    std::thread::Builder::new()
        .name("lumaflow-smtc".to_string())
        .spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            run_smtc_loop(state, app_handle);
            unsafe {
                CoUninitialize();
            }
        })
        .expect("failed to spawn SMTC monitor thread");
}

/// Sends a playback command (play_pause / next / previous) to the active Windows SMTC session.
pub fn send_media_command(action: &str) -> Result<(), String> {
    let action_owned = action.to_string();
    std::thread::spawn(move || -> Result<(), String> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let res = (|| -> Result<(), String> {
            let manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                .map_err(|e| e.to_string())?
                .get()
                .map_err(|e| e.to_string())?;
            let session = pick_best_session(&manager)
                .ok_or_else(|| "No active Windows media session".to_string())?;
            match action_owned.as_str() {
                "play_pause" => {
                    session
                        .TryTogglePlayPauseAsync()
                        .map_err(|e| e.to_string())?
                        .get()
                        .map_err(|e| e.to_string())?;
                }
                "next" => {
                    session
                        .TrySkipNextAsync()
                        .map_err(|e| e.to_string())?
                        .get()
                        .map_err(|e| e.to_string())?;
                }
                "previous" => {
                    session
                        .TrySkipPreviousAsync()
                        .map_err(|e| e.to_string())?
                        .get()
                        .map_err(|e| e.to_string())?;
                }
                other => return Err(format!("Unsupported media action: {other}")),
            }
            Ok(())
        })();
        unsafe {
            CoUninitialize();
        }
        res
    })
    .join()
    .map_err(|_| "SMTC command thread panicked".to_string())?
}

fn pick_best_session(
    manager: &GlobalSystemMediaTransportControlsSessionManager,
) -> Option<GlobalSystemMediaTransportControlsSession> {
    if let Ok(sessions) = manager.GetSessions() {
        let count = sessions.Size().unwrap_or(0);
        let mut spotify_candidate = None;
        for i in 0..count {
            if let Ok(session) = sessions.GetAt(i) {
                let app_id = session
                    .SourceAppUserModelId()
                    .map(|s| s.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                let is_playing = session
                    .GetPlaybackInfo()
                    .and_then(|p| p.PlaybackStatus())
                    .map(|st| st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
                    .unwrap_or(false);

                if app_id.contains("spotify") {
                    if is_playing {
                        return Some(session);
                    }
                    spotify_candidate = Some(session);
                }
            }
        }
        if let Some(sp) = spotify_candidate {
            if let Ok(current) = manager.GetCurrentSession() {
                let current_playing = current
                    .GetPlaybackInfo()
                    .and_then(|p| p.PlaybackStatus())
                    .map(|st| st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
                    .unwrap_or(false);
                if current_playing {
                    return Some(current);
                }
            }
            return Some(sp);
        }
    }
    manager.GetCurrentSession().ok()
}

struct TimelineTracker {
    last_raw_pos: f64,
    anchor_pos: f64,
    anchor_time: Instant,
    initialized: bool,
}

impl TimelineTracker {
    fn new() -> Self {
        Self {
            last_raw_pos: 0.0,
            anchor_pos: 0.0,
            anchor_time: Instant::now(),
            initialized: false,
        }
    }

    fn reset(&mut self) {
        self.last_raw_pos = 0.0;
        self.anchor_pos = 0.0;
        self.anchor_time = Instant::now();
        self.initialized = false;
    }

    fn update(
        &mut self,
        raw_pos: Option<f64>,
        duration: Option<f64>,
        is_playing: bool,
        track_changed: bool,
    ) -> (Option<f64>, Option<f64>) {
        let Some(dur) = duration.filter(|&d| d > 1.0) else {
            self.reset();
            return (None, None);
        };
        let raw = raw_pos.unwrap_or(0.0).clamp(0.0, dur);
        let now = Instant::now();

        if track_changed || !self.initialized {
            self.last_raw_pos = raw;
            self.anchor_pos = raw;
            self.anchor_time = now;
            self.initialized = true;
        } else if (raw - self.last_raw_pos).abs() > 0.35 {
            // SMTC pushed a fresh timeline position or user seeked -> re-anchor
            self.last_raw_pos = raw;
            self.anchor_pos = raw;
            self.anchor_time = now;
        } else if !is_playing {
            // Freeze extrapolated position while paused
            self.anchor_pos = self.anchor_pos.clamp(0.0, dur);
            self.anchor_time = now;
        }

        let effective_pos = if is_playing {
            (self.anchor_pos + now.duration_since(self.anchor_time).as_secs_f64()).clamp(0.0, dur)
        } else {
            self.anchor_pos.clamp(0.0, dur)
        };

        (Some(effective_pos), Some(dur))
    }
}

fn run_smtc_loop(state: Arc<AppState>, app_handle: AppHandle) {
    info!("Windows SMTC media monitor started");
    let mut last_track_key = String::new();
    let mut last_playing = false;
    let mut last_has_session = false;
    let mut cached_thumb_url: Option<String> = None;
    let mut cached_palette: Vec<RgbColor> = Vec::new();
    let mut timeline = TimelineTracker::new();

    loop {
        let prev_key = last_track_key.clone();
        let poll_result = poll_smtc_once(
            &mut last_track_key,
            &mut cached_thumb_url,
            &mut cached_palette,
        );

        match poll_result {
            Ok(Some(mut media)) => {
                let track_changed = state.media.read().title != media.title
                    || state.media.read().artist != media.artist
                    || last_track_key != prev_key;

                let (pos_secs, dur_secs) = timeline.update(
                    media.position_secs,
                    media.duration_secs,
                    media.is_playing,
                    track_changed,
                );
                media.position_secs = pos_secs;
                media.duration_secs = dur_secs;

                let ui_changed = media.is_playing != last_playing
                    || !last_has_session
                    || track_changed
                    || state.media.read().is_playing != media.is_playing;

                last_playing = media.is_playing;
                last_has_session = true;

                // Always keep live SMTC position/duration updated in AppState for ai_engine
                *state.media.write() = media.clone();

                if ui_changed {
                    let _ = app_handle.emit("lumaflow://media-update", &media);
                    if track_changed {
                        // Immediately refresh harmonized mood palette on track change
                        crate::ai_engine::refresh_mood_palette_now(&state, &app_handle);
                    }
                }
            }
            Ok(None) => {
                if last_has_session {
                    last_has_session = false;
                    last_playing = false;
                    last_track_key.clear();
                    cached_thumb_url = None;
                    cached_palette.clear();
                    timeline.reset();
                    let empty = MediaState::default();
                    *state.media.write() = empty.clone();
                    let _ = app_handle.emit("lumaflow://media-update", &empty);
                }
            }
            Err(e) => {
                warn!("SMTC poll warning: {e}");
            }
        }

        std::thread::sleep(Duration::from_millis(600));
    }
}

fn poll_smtc_once(
    last_track_key: &mut String,
    cached_thumb_url: &mut Option<String>,
    cached_palette: &mut Vec<RgbColor>,
) -> Result<Option<MediaState>, String> {
    let manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
        .map_err(|e| format!("SMTC RequestAsync failed: {e}"))?
        .get()
        .map_err(|e| format!("SMTC RequestAsync get failed: {e}"))?;

    let Some(session) = pick_best_session(&manager) else {
        return Ok(None);
    };

    let app_id = session
        .SourceAppUserModelId()
        .map(|s| s.to_string_lossy())
        .unwrap_or_default();

    let is_playing = session
        .GetPlaybackInfo()
        .and_then(|p| p.PlaybackStatus())
        .map(|st| st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
        .unwrap_or(false);

    let props = session
        .TryGetMediaPropertiesAsync()
        .map_err(|e| format!("TryGetMediaPropertiesAsync failed: {e}"))?
        .get()
        .map_err(|e| format!("TryGetMediaPropertiesAsync get failed: {e}"))?;

    let title = props.Title().map(|s| s.to_string_lossy()).unwrap_or_default();
    let artist = props
        .Artist()
        .map(|s| s.to_string_lossy())
        .unwrap_or_default();
    let album = props
        .AlbumTitle()
        .map(|s| s.to_string_lossy())
        .unwrap_or_default();

    let track_key = format!("{title}|{artist}|{album}");
    if track_key != *last_track_key {
        *last_track_key = track_key;
        *cached_thumb_url = None;
        cached_palette.clear();

        if let Ok(thumb_ref) = props.Thumbnail() {
            if let Ok(bytes) = read_thumbnail_bytes(&thumb_ref) {
                if let Some((data_url, palette)) = process_album_art(&bytes) {
                    *cached_thumb_url = Some(data_url);
                    *cached_palette = palette;
                }
            }
        }
    }

    let (position_secs, duration_secs) = match session.GetTimelineProperties() {
        Ok(tl) => {
            let start = tl.StartTime().map(|t| t.Duration).unwrap_or(0);
            let end = tl.EndTime().map(|t| t.Duration).unwrap_or(0);
            let pos = tl.Position().map(|t| t.Duration).unwrap_or(0);
            let dur = ((end - start) as f64) / 10_000_000.0;
            if dur > 1.0 {
                let rel_pos = (((pos - start) as f64) / 10_000_000.0).clamp(0.0, dur);
                (Some(rel_pos), Some(dur))
            } else {
                (None, None)
            }
        }
        Err(_) => (None, None),
    };

    Ok(Some(MediaState {
        title,
        artist,
        album,
        app_id,
        is_playing,
        has_session: true,
        thumbnail_data_url: cached_thumb_url.clone(),
        dominant_palette: cached_palette.clone(),
        position_secs,
        duration_secs,
    }))
}

fn read_thumbnail_bytes(
    thumb_ref: &windows::Storage::Streams::IRandomAccessStreamReference,
) -> Result<Vec<u8>, String> {
    let stream = thumb_ref
        .OpenReadAsync()
        .map_err(|e| e.to_string())?
        .get()
        .map_err(|e| e.to_string())?;
    let size = stream.Size().map_err(|e| e.to_string())?;
    if size == 0 || size > 12 * 1024 * 1024 {
        return Err("Invalid thumbnail stream size".to_string());
    }
    let input = stream.GetInputStreamAt(0).map_err(|e| e.to_string())?;
    let reader = DataReader::CreateDataReader(&input).map_err(|e| e.to_string())?;
    let loaded = reader
        .LoadAsync(size as u32)
        .map_err(|e| e.to_string())?
        .get()
        .map_err(|e| e.to_string())?;
    let mut bytes = vec![0u8; loaded as usize];
    reader.ReadBytes(&mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes)
}

/// Decodes raw SMTC album art bytes, creates a sharp 320x320 JPEG data URL for the hero
/// Now Playing UI, and extracts 4–5 vivid, high-contrast dominant colors for lighting.
fn process_album_art(bytes: &[u8]) -> Option<(String, Vec<RgbColor>)> {
    let img = image::load_from_memory(bytes).ok()?;
    let palette = extract_vivid_palette(&img, 5);

    // Sharp 320x320 cover art for the Liquid Glass Now Playing hero view
    let preview = img.resize_to_fill(320, 320, FilterType::Lanczos3);
    let mut encoded = Cursor::new(Vec::new());
    preview
        .write_to(&mut encoded, image::ImageFormat::Jpeg)
        .ok()?;
    let b64 = BASE64.encode(encoded.into_inner());
    let data_url = format!("data:image/jpeg;base64,{b64}");
    Some((data_url, palette))
}

/// Extracts 4–5 vivid, saturated, well-separated colors from album art while discarding
/// overly dark, blown-out white, and washed-out grey pixels. If extracted shades sit inside
/// a narrow hue wedge (< 45 deg) or lack saturation, automatically enriches them in HSV
/// with triadic/complementary contrasts so lighting always has genuine color depth.
fn extract_vivid_palette(img: &image::DynamicImage, target_colors: usize) -> Vec<RgbColor> {
    let small = img.resize_exact(64, 64, FilterType::Triangle);

    // Primary pass: strict chromatic filtering (ignore dark, white, and low-saturation greys)
    let mut vivid_buckets: std::collections::HashMap<(u8, u8, u8), (u64, u64, u64, u64)> =
        std::collections::HashMap::new();
    // Fallback pass for minimalist/monochrome covers
    let mut fallback_buckets: std::collections::HashMap<(u8, u8, u8), (u64, u64, u64, u64)> =
        std::collections::HashMap::new();

    for (_x, _y, px) in small.pixels() {
        let [r, g, b, a] = px.0;
        if a < 160 {
            continue;
        }
        let color = RgbColor::new(r, g, b);
        let (_h, s, v) = color.to_hsv();

        // Skip near-black or near-white in both passes
        if v < 0.14 || (v > 0.94 && s < 0.12) {
            continue;
        }

        let key = (r >> 3, g >> 3, b >> 3);
        let fb = fallback_buckets.entry(key).or_insert((0, 0, 0, 0));
        fb.0 += 1;
        fb.1 += r as u64;
        fb.2 += g as u64;
        fb.3 += b as u64;

        // Strict vivid filter: reject dark muddy shadows, bright whites, and dull greys
        if v < 0.22 || (v > 0.92 && s < 0.26) || s < 0.26 {
            continue;
        }

        let entry = vivid_buckets.entry(key).or_insert((0, 0, 0, 0));
        entry.0 += 1;
        entry.1 += r as u64;
        entry.2 += g as u64;
        entry.3 += b as u64;
    }

    let source_buckets = if vivid_buckets.len() >= 3 {
        vivid_buckets
    } else {
        fallback_buckets
    };

    let mut candidates: Vec<(f32, RgbColor, f32)> = source_buckets
        .into_values()
        .map(|(count, sr, sg, sb)| {
            let raw = RgbColor::new(
                (sr / count) as u8,
                (sg / count) as u8,
                (sb / count) as u8,
            );
            let (h, s, v) = raw.to_hsv();
            // Favor rich saturation and strong luminance while still weighting cluster area
            let lum_sweet_spot = 1.0 - ((v - 0.68).abs() * 0.65).min(0.5);
            let score = (count as f32).powf(0.45) * (0.25 + s.powf(1.35) * 3.2) * lum_sweet_spot;
            // Gently boost vividness so LEDs look crisp and rich rather than pastel-grey
            let vivid = raw.boost_vivid(0.58, 0.48);
            (score, vivid, h)
        })
        .collect();

    candidates.sort_by(|a, b| b.0.total_cmp(&a.0));

    let mut chosen: Vec<(RgbColor, f32)> = Vec::with_capacity(target_colors);
    let min_rgb_dist_sq = 76u32 * 76u32;
    let min_hue_gap = 28.0f32;

    // Pick contrasting hues first
    for &(_score, c, h) in &candidates {
        let distinct = chosen.iter().all(|&(ec, eh)| {
            ec.distance_sq(c) >= min_rgb_dist_sq && hue_distance_deg(eh, h) >= min_hue_gap
        });
        if distinct {
            chosen.push((c, h));
            if chosen.len() >= target_colors {
                break;
            }
        }
    }

    // Relax hue constraint if cover is monochromatic/analogous so we always have 3–5 shades
    if chosen.len() < 4 {
        let relaxed_dist_sq = 48u32 * 48u32;
        for &(_score, c, h) in &candidates {
            if chosen
                .iter()
                .all(|&(ec, _)| ec.distance_sq(c) >= relaxed_dist_sq)
            {
                chosen.push((c, h));
                if chosen.len() >= target_colors.min(4) {
                    break;
                }
            }
        }
    }

    let raw_colors: Vec<RgbColor> = chosen.into_iter().map(|(c, _)| c).collect();
    enrich_palette_smart(&raw_colors, 0.74, false)
}
