use crate::state::{
    AppConfig, AudioTelemetry, BassStyle, DeviceConfig, DriverConfig, EffectStyle, LightMode,
    MediaState, MoodKind, MoodState, RgbColor, SongPhase,
};
use std::collections::HashMap;

const PALETTE_SLOTS: usize = 5;
const NUM_OPTICAL_ZONES: usize = 6;

#[derive(Debug, Clone)]
struct DeviceAnimationState {
    phase: f32,
    ambient_breath_phase: f32,
    hue_drift: f32,
    beat_color_step: f32,
    sub_bass_env: f32,
    bass_env: f32,
    mid_env: f32,
    high_env: f32,
    energy_env: f32,
    beat_flash: f32,
    /// Immediate Blinder / Impact Flash triggered when SongPhase enters `Drop` (~100ms smooth decay)
    drop_blinder_env: f32,
    last_song_phase: SongPhase,
    /// Stage sweep spotlight position (0.0..=1.0) and direction (+1.0 / -1.0, flips on 4th beat or Drop)
    sweep_pos: f32,
    sweep_dir: f32,
    beat_counter: u64,
    party_jump_idx: usize,
    zone_envs: [f32; NUM_OPTICAL_ZONES],
    zone_targets: [f32; NUM_OPTICAL_ZONES],
    zone_palette_idx: [usize; NUM_OPTICAL_ZONES],
    hue_dynamic_env: f32,
    contrast_env: f32,
    since_last_beat: f32,
    playback_activity: f32,
    silence_secs: f32,
    last_track_key: String,
    morphed_palette: Vec<[f32; 3]>,
    active_palette_len: usize,
    prev_pixels: Vec<[f32; 3]>,
    smoothed_ambient: [f32; 3],
    initialized: bool,
}

impl Default for DeviceAnimationState {
    fn default() -> Self {
        Self {
            phase: 0.0,
            ambient_breath_phase: 0.0,
            hue_drift: 0.0,
            beat_color_step: 0.0,
            sub_bass_env: 0.0,
            bass_env: 0.0,
            mid_env: 0.0,
            high_env: 0.0,
            energy_env: 0.0,
            beat_flash: 0.0,
            drop_blinder_env: 0.0,
            last_song_phase: SongPhase::Verse,
            sweep_pos: 0.2,
            sweep_dir: 1.0,
            beat_counter: 0,
            party_jump_idx: 0,
            zone_envs: [0.0; NUM_OPTICAL_ZONES],
            zone_targets: [0.0; NUM_OPTICAL_ZONES],
            zone_palette_idx: [0, 1, 2, 3, 4, 1],
            hue_dynamic_env: 0.5,
            contrast_env: 0.0,
            since_last_beat: 0.0,
            playback_activity: 0.0,
            silence_secs: 0.0,
            last_track_key: String::new(),
            morphed_palette: Vec::new(),
            active_palette_len: 1,
            prev_pixels: Vec::new(),
            smoothed_ambient: [0.0; 3],
            initialized: false,
        }
    }
}

/// Real-time 60 FPS professional lighting synthesizer with AI Light Director (`SongPhase`),
/// concert-grade `PAAAARTY` stage choreography, feathered optical envelopes, strict Palette Lock,
/// and device-tailored output curves for WLED, Philips Hue DTLS, and Aqara Zigbee.
pub struct EffectsEngine {
    states: HashMap<String, DeviceAnimationState>,
}

impl EffectsEngine {
    pub fn new() -> Self {
        Self {
            states: HashMap::new(),
        }
    }

    pub fn effective_mode(device: &DeviceConfig, global: &AppConfig) -> LightMode {
        device.mode_override.unwrap_or(global.global_mode)
    }

    /// Resolves active effect: uses manual override when set, otherwise follows AI Light Director's
    /// live `SongPhase`-aware `directed_effect`.
    pub fn resolve_effect_style(configured: EffectStyle, mood: &MoodState) -> EffectStyle {
        if configured != EffectStyle::Auto {
            if mood.mood == MoodKind::Focus && configured == EffectStyle::BeatPulse {
                return EffectStyle::Energy;
            }
            return configured;
        }
        mood.directed_effect
    }

    fn resolve_static_color(
        device: &DeviceConfig,
        global: &AppConfig,
        media: &MediaState,
    ) -> RgbColor {
        let use_album = if device.mode_override.is_some() {
            device.use_album_color
        } else {
            global.global_use_album_color || device.use_album_color
        };

        if use_album {
            if let Some(&album_primary) = media.dominant_palette.first() {
                return album_primary;
            }
        }

        if device.mode_override.is_some() {
            device.static_color
        } else {
            global.global_static_color
        }
    }

    fn resolve_bass_style(device: &DeviceConfig, global: &AppConfig) -> BassStyle {
        if device.mode_override.is_some() {
            device.bass_style
        } else {
            global.global_bass_style
        }
    }

    fn update_morphed_palette(
        anim: &mut DeviceAnimationState,
        target: &[RgbColor],
        dt: f32,
        is_party: bool,
    ) {
        let fallback = [RgbColor::default()];
        let src = if target.is_empty() { &fallback[..] } else { target };
        let valid_len = src.len().clamp(1, PALETTE_SLOTS);
        anim.active_palette_len = valid_len;

        if anim.morphed_palette.len() != PALETTE_SLOTS {
            anim.morphed_palette = (0..PALETTE_SLOTS)
                .map(|i| {
                    let c = src[i % valid_len];
                    [c.r as f32, c.g as f32, c.b as f32]
                })
                .collect();
            return;
        }

        let tau = if is_party { 0.28 } else { 0.68 };
        let alpha = (1.0 - (-dt / tau).exp()).clamp(0.01, 0.65);

        for i in 0..PALETTE_SLOTS {
            let c = src[i % valid_len];
            let slot = &mut anim.morphed_palette[i];
            slot[0] += (c.r as f32 - slot[0]) * alpha;
            slot[1] += (c.g as f32 - slot[1]) * alpha;
            slot[2] += (c.b as f32 - slot[2]) * alpha;
        }
    }

    fn palette_at(anim: &DeviceAnimationState, index: usize) -> RgbColor {
        if anim.morphed_palette.is_empty() {
            return RgbColor::default();
        }
        let len = anim.active_palette_len.clamp(1, anim.morphed_palette.len());
        let slot = anim.morphed_palette[index % len];
        RgbColor::new(
            slot[0].round().clamp(0.0, 255.0) as u8,
            slot[1].round().clamp(0.0, 255.0) as u8,
            slot[2].round().clamp(0.0, 255.0) as u8,
        )
    }

    fn sample_morphed_palette(anim: &DeviceAnimationState, pos: f32) -> RgbColor {
        if anim.morphed_palette.is_empty() {
            return RgbColor::default();
        }
        let len = anim.active_palette_len.clamp(1, anim.morphed_palette.len());
        if len == 1 {
            return Self::palette_at(anim, 0);
        }
        let wrapped = pos.rem_euclid(1.0) * len as f32;
        let idx = wrapped.floor() as usize % len;
        let next = (idx + 1) % len;
        let frac = wrapped.fract();

        let s = frac * frac * (3.0 - 2.0 * frac);
        let a = anim.morphed_palette[idx];
        let b = anim.morphed_palette[next];
        RgbColor::new(
            (a[0] + (b[0] - a[0]) * s).round().clamp(0.0, 255.0) as u8,
            (a[1] + (b[1] - a[1]) * s).round().clamp(0.0, 255.0) as u8,
            (a[2] + (b[2] - a[2]) * s).round().clamp(0.0, 255.0) as u8,
        )
    }

    fn step_envelope(curr: &mut f32, target: f32, dt: f32, attack_tau: f32, release_tau: f32) {
        let tau = if target > *curr {
            attack_tau
        } else {
            release_tau
        };
        let a = (1.0 - (-dt / tau).exp()).clamp(0.015, 0.88);
        *curr += (target - *curr) * a;
    }

    fn shape_contrast(value: f32, contrast: f32, floor_normal: f32, floor_contrast: f32) -> f32 {
        let v = value.clamp(0.0, 1.0);
        let floor = floor_normal + (floor_contrast - floor_normal) * contrast;
        let gamma = 1.0 + contrast * 1.45;
        let shaped = v.powf(gamma);
        (floor + (1.0 - floor) * shaped).clamp(0.0, 1.0)
    }

    fn trigger_optical_zones(
        anim: &mut DeviceAnimationState,
        beat_intensity: f32,
        mood: MoodKind,
    ) {
        anim.zone_targets.fill(0.0);
        let palette_len = anim.active_palette_len.max(1);
        let bc = anim.beat_counter;

        let pattern = if beat_intensity > 0.68 {
            1
        } else {
            (bc / 4) % 3
        };

        match pattern {
            0 => {
                let count_lit =
                    if matches!(mood, MoodKind::Party | MoodKind::Wild) && beat_intensity > 0.42 {
                        3
                    } else {
                        2
                    };
                let mut h = bc
                    .wrapping_mul(0x9E37_79B9_7F4A_7C15)
                    .rotate_left(17)
                    ^ 0xBF58_476D_1CE4_E5B9;
                for k in 0..count_lit {
                    let z = (h as usize) % NUM_OPTICAL_ZONES;
                    anim.zone_targets[z] = 1.0;
                    anim.zone_palette_idx[z] = (bc as usize + k) % palette_len;
                    h = h
                        .wrapping_mul(0x94D0_49BB_1331_11EB)
                        .rotate_right(13)
                        ^ 0x517C_C1B7;
                }
            }
            1 => {
                let center_hit = bc % 2 == 0;
                for z in 0..NUM_OPTICAL_ZONES {
                    let is_center = z == 2 || z == 3;
                    if (center_hit && is_center) || (!center_hit && (z == 0 || z == 5)) {
                        anim.zone_targets[z] = 1.0;
                        anim.zone_palette_idx[z] = (bc as usize + (z / 2)) % palette_len;
                    }
                }
            }
            _ => {
                let parity = (bc % 2) as usize;
                for z in 0..NUM_OPTICAL_ZONES {
                    if z % 2 == parity {
                        anim.zone_targets[z] = 0.92 + 0.08 * beat_intensity;
                        anim.zone_palette_idx[z] = (bc as usize + z) % palette_len;
                    }
                }
            }
        }
    }

    fn sample_feathered_zones(anim: &DeviceAnimationState, u: f32) -> (RgbColor, f32) {
        let mut r_acc = 0.0f32;
        let mut g_acc = 0.0f32;
        let mut b_acc = 0.0f32;
        let mut energy_peak = 0.0f32;
        let mut weight_sum = 0.0f32;
        let inv_two_sigma_sq = 1.0 / (2.0 * 0.125 * 0.125);

        for z in 0..NUM_OPTICAL_ZONES {
            let center_u = (z as f32 + 0.5) / NUM_OPTICAL_ZONES as f32;
            let du = u - center_u;
            let spatial = (-du * du * inv_two_sigma_sq).exp();
            let contrib = spatial * anim.zone_envs[z];

            if contrib > 0.002 {
                let c = Self::palette_at(anim, anim.zone_palette_idx[z]);
                r_acc += c.r as f32 * contrib;
                g_acc += c.g as f32 * contrib;
                b_acc += c.b as f32 * contrib;
                weight_sum += contrib;
                energy_peak = energy_peak.max(contrib);
            }
        }

        if weight_sum <= 0.002 {
            return (Self::palette_at(anim, anim.beat_counter as usize), 0.0);
        }

        let color = RgbColor::new(
            (r_acc / weight_sum).round().clamp(0.0, 255.0) as u8,
            (g_acc / weight_sum).round().clamp(0.0, 255.0) as u8,
            (b_acc / weight_sum).round().clamp(0.0, 255.0) as u8,
        );
        let intensity = (energy_peak * 0.78 + weight_sum.min(1.2) * 0.25).clamp(0.0, 1.0);
        (color, intensity)
    }

    /// Concert-grade PAAAARTY stage synthesizer for WLED strips (60 FPS):
    /// Layers 1) symmetrical center-out kick burst, 2) dual fast BPM spotlight sweeps
    /// (flipping direction & colors every 4 beats / Drop), and 3) beat/Drop blinder flash
    /// with 70–85% feathered dark contrast between hits.
    fn render_party_concert_pixel(
        anim: &DeviceAnimationState,
        u: f32,
        dist_norm: f32,
        combined_bass: f32,
        song_phase: SongPhase,
    ) -> (RgbColor, f32, f32) {
        let beat_idx = anim.beat_counter as usize;
        let bar_idx = (anim.beat_counter / 4) as usize;

        // 1. Dual fast stage sweep spotlights (Gaussian beams ~12% strip width -> 75%+ naturally dark!)
        let beam1_u = anim.sweep_pos;
        let beam2_u = (1.0 - anim.sweep_pos).clamp(0.0, 1.0);
        let sigma_sq = 0.085 * 0.085;
        let beam1 = (-(u - beam1_u).powi(2) / (2.0 * sigma_sq)).exp();
        let beam2 = (-(u - beam2_u).powi(2) / (2.0 * sigma_sq)).exp();
        let sweep_power = (beam1.max(beam2 * 0.88) * (0.55 + 0.45 * anim.energy_env)).clamp(0.0, 1.0);

        // 2. Symmetrical center-out kick explosion
        let burst_radius = (combined_bass * 0.72 + anim.beat_flash * 0.65).clamp(0.0, 1.25);
        let edge = ((burst_radius - dist_norm + 0.16) / 0.26).clamp(0.0, 1.0);
        let center_burst = (edge * edge * (3.0 - 2.0 * edge)) * anim.beat_flash;

        // 3. Feathered optical beat pockets
        let (pocket_color, pocket_intensity) = Self::sample_feathered_zones(anim, u);

        // 4. Drop / strong kick Blinder wash (smooth 110ms exponential decay!)
        let blinder = anim.drop_blinder_env * 0.95;

        // Combine stage layers cleanly while leaving 70–85% dark between kicks for maximum stage pop
        let raw_gain = match song_phase {
            SongPhase::Breakdown => {
                // Dramatic deep breather during Breakdown so the upcoming Drop explodes!
                (sweep_power * 0.48 + pocket_intensity * 0.35).clamp(0.04, 0.65)
            }
            SongPhase::BuildUp => {
                // Rising tension sweeps + pulsing center core
                (sweep_power * 0.85 + center_burst * 0.65 + pocket_intensity * 0.55).clamp(0.05, 0.96)
            }
            _ => {
                // Full festival rig on Verse / Drop
                sweep_power
                    .max(center_burst * 0.95)
                    .max(pocket_intensity * 0.92)
                    .max(blinder)
                    .clamp(0.0, 1.0)
            }
        };

        // Pick contrasting concert palette colors per layer (flipped every 4th beat / Drop)
        let c_sweep = Self::palette_at(anim, bar_idx + if beam1 >= beam2 { 0 } else { 1 });
        let c_burst = Self::palette_at(anim, beat_idx + 2);

        let mut color = if center_burst > sweep_power && center_burst > pocket_intensity {
            c_burst
        } else if pocket_intensity > sweep_power {
            pocket_color
        } else {
            c_sweep
        };

        if blinder > 0.25 {
            let c_blinder = Self::palette_at(anim, beat_idx);
            color = color.lerp(c_blinder, blinder.clamp(0.0, 0.8));
        }

        (color, raw_gain, blinder * 0.45)
    }

    fn update_playback_envelope(
        anim: &mut DeviceAnimationState,
        audio: &AudioTelemetry,
        media: &MediaState,
        dt: f32,
    ) -> f32 {
        let track_key = format!("{}|{}", media.title, media.artist);
        let track_changed = !anim.last_track_key.is_empty()
            && !media.title.is_empty()
            && track_key != anim.last_track_key;
        if !media.title.is_empty() {
            anim.last_track_key = track_key;
        }

        if track_changed {
            anim.playback_activity = anim.playback_activity.min(0.32);
        }

        let smtc_paused = media.has_session && !media.is_playing;
        let audio_below_floor = audio.is_silent || audio.raw_rms < 0.0042;

        if audio_below_floor || (smtc_paused && audio.raw_rms < 0.012) {
            anim.silence_secs = (anim.silence_secs + dt).min(10.0);
        } else {
            anim.silence_secs = 0.0;
        }

        let target_activity = if smtc_paused && audio.raw_rms < 0.015 {
            0.0
        } else if anim.silence_secs >= 0.9 {
            0.0
        } else if audio.raw_rms < 0.022 {
            ((audio.raw_rms - 0.0042) / (0.022 - 0.0042)).clamp(0.0, 1.0)
        } else {
            1.0
        };

        let tau = if target_activity > anim.playback_activity {
            0.28
        } else {
            0.55
        };
        let alpha = (1.0 - (-dt / tau).exp()).clamp(0.01, 0.35);
        anim.playback_activity += (target_activity - anim.playback_activity) * alpha;
        anim.playback_activity.clamp(0.0, 1.0)
    }

    /// Computes RGB colors for `pixel_count` channels/LEDs for one device at `dt` seconds.
    pub fn render_device_pixels(
        &mut self,
        device: &DeviceConfig,
        pixel_count: usize,
        audio: &AudioTelemetry,
        mood: &MoodState,
        media: &MediaState,
        global: &AppConfig,
        dt: f32,
    ) -> Vec<RgbColor> {
        let count = pixel_count.max(1);
        let anim = self.states.entry(device.id.clone()).or_default();

        let raw_mode = Self::effective_mode(device, global);
        let device_party_override = raw_mode == LightMode::Party;
        let mode = if device_party_override {
            LightMode::Auto
        } else {
            raw_mode
        };
        let effective_mood_kind = if device_party_override {
            MoodKind::Party
        } else {
            mood.mood
        };
        let master_brightness = (device.brightness * global.global_brightness).clamp(0.0, 1.0);
        let is_hue = matches!(device.driver, DriverConfig::Hue { .. });
        let is_aqara = matches!(device.driver, DriverConfig::Aqara { .. });
        let is_trust_mouse = matches!(device.driver, DriverConfig::TrustGxt160 { .. });
        let is_strip = count >= 8;
        let is_party = mode == LightMode::Auto && effective_mood_kind == MoodKind::Party;

        // Palette selection: `mood.palette` is already enriched & harmonized by AI Light Director
        let strict_palette = global.palette_only || (is_party && !media.dominant_palette.is_empty());
        let target_palette = if !mood.palette.is_empty() {
            &mood.palette[..]
        } else if !media.dominant_palette.is_empty() {
            &media.dominant_palette[..]
        } else {
            &[RgbColor::default()][..]
        };
        Self::update_morphed_palette(anim, target_palette, dt, is_party);

        // Static mode is completely independent of playback/silence state
        if mode == LightMode::Static {
            let base = Self::resolve_static_color(device, global, media).scale(master_brightness);
            let target_pixels = vec![base; count];
            let smoothed = Self::apply_temporal_limiter(anim, &target_pixels, dt, false, 0.24, 0.32);
            Self::update_aqara_ambient(anim, &smoothed, dt, false);
            return smoothed;
        }

        let activity = Self::update_playback_envelope(anim, audio, media, dt);
        anim.ambient_breath_phase =
            (anim.ambient_breath_phase + dt * 0.42).rem_euclid(std::f32::consts::TAU);

        // Detect SongPhase entry into `Drop` -> immediate Blinder / Impact Flash (~105ms decay) + sweep flip!
        if mood.song_phase == SongPhase::Drop && anim.last_song_phase != SongPhase::Drop && activity > 0.25 {
            anim.drop_blinder_env = 1.0;
            anim.sweep_dir = -anim.sweep_dir;
            anim.party_jump_idx = (anim.party_jump_idx + 2) % anim.active_palette_len.max(1);
        }
        anim.last_song_phase = mood.song_phase;

        let blinder_decay = (1.0 - (-dt / 0.105).exp()).clamp(0.04, 0.65);
        anim.drop_blinder_env *= 1.0 - blinder_decay;

        // SongPhase choreography multipliers (Intro / Verse / BuildUp / Drop / Breakdown / Outro)
        let (phase_speed_mul, phase_gain_mul, phase_contrast_boost): (f32, f32, f32) =
            match mood.song_phase {
                SongPhase::Intro => (0.65, 0.72, 0.45),
                SongPhase::Verse => (1.00, 0.90, 0.85),
                SongPhase::BuildUp => (1.42, 0.96, 0.92),
                SongPhase::Drop => (1.35, 1.00, 1.00),
                SongPhase::Breakdown => (0.55, 0.68, 0.55),
                SongPhase::Outro => (0.50, 0.62, 0.20),
            };

        // Smooth contrast depth envelope with mood & phase guardrails
        let blackout_requested = !is_aqara
            && effective_mood_kind != MoodKind::Focus
            && (global.beat_blackout
                || matches!(effective_mood_kind, MoodKind::Party | MoodKind::Wild)
                || mood.song_phase == SongPhase::Drop);
        let mood_contrast_cap: f32 = match effective_mood_kind {
            MoodKind::Focus => 0.0,
            MoodKind::Chill => 0.38,
            MoodKind::Euphoric => 0.74,
            _ => 1.0,
        };
        let target_contrast = if blackout_requested {
            activity * mood_contrast_cap * phase_contrast_boost
        } else {
            0.0
        };
        Self::step_envelope(&mut anim.contrast_env, target_contrast, dt, 0.22, 0.46);
        let contrast = anim.contrast_env.clamp(0.0, 1.0);

        let zone_release_tau: f32 = match effective_mood_kind {
            MoodKind::Party => 0.15,
            MoodKind::Aggressive => 0.17,
            MoodKind::Wild => 0.20,
            MoodKind::Energetic => 0.23,
            MoodKind::Euphoric => 0.28,
            MoodKind::Dark => 0.31,
            MoodKind::Chill => 0.38,
            MoodKind::Focus => 0.55,
        };
        let zone_attack_tau: f32 = match effective_mood_kind {
            MoodKind::Aggressive | MoodKind::Party => 0.014,
            MoodKind::Wild | MoodKind::Energetic => 0.020,
            MoodKind::Focus => 0.085,
            MoodKind::Chill => 0.045,
            _ => 0.026,
        };

        let raw_sub = (audio.bands[0] * activity).clamp(0.0, 1.0);
        let raw_bass = (audio.bands[1] * activity).clamp(0.0, 1.0);
        let raw_mid = (audio.bands[2] * activity).clamp(0.0, 1.0);
        let raw_high = (audio.bands[3] * activity).clamp(0.0, 1.0);
        let raw_energy =
            ((audio.rms * 0.62 + (raw_sub * 0.55 + raw_bass * 0.45) * 0.38) * activity)
                .clamp(0.0, 1.0);

        let bass_style = Self::resolve_bass_style(device, global);
        let band_release_tau = match bass_style {
            BassStyle::Smooth => (zone_release_tau * 1.15).clamp(0.18, 0.44),
            BassStyle::Pulse => zone_release_tau,
        };

        Self::step_envelope(&mut anim.sub_bass_env, raw_sub, dt, 0.016, band_release_tau);
        Self::step_envelope(&mut anim.bass_env, raw_bass, dt, 0.018, band_release_tau);
        Self::step_envelope(&mut anim.mid_env, raw_mid, dt, 0.024, zone_release_tau * 1.05);
        Self::step_envelope(&mut anim.high_env, raw_high, dt, 0.020, zone_release_tau * 0.92);
        Self::step_envelope(&mut anim.energy_env, raw_energy, dt, 0.026, zone_release_tau * 1.15);

        let combined_bass = (anim.sub_bass_env * 0.58 + anim.bass_env * 0.42).clamp(0.0, 1.0);

        // Beat handling + BPM-synced sweep motion
        anim.since_last_beat += dt;
        let bpm = if mood.estimated_bpm >= 65.0 {
            mood.estimated_bpm
        } else {
            120.0
        };
        let bpm_period = 60.0 / bpm;
        let bpm_pulse_fallback = blackout_requested
            && activity > 0.55
            && anim.energy_env > 0.28
            && anim.since_last_beat >= bpm_period * 1.18;

        let beat_triggered = (audio.beat && activity > 0.25) || bpm_pulse_fallback;
        let effective_beat_intensity = if audio.beat {
            audio.beat_intensity
        } else {
            (anim.energy_env * 0.65).clamp(0.32, 0.72)
        };

        if beat_triggered {
            anim.since_last_beat = 0.0;
            anim.beat_counter = anim.beat_counter.wrapping_add(1);

            let punch = if is_party { 1.0 } else { 0.84 } * activity;
            anim.beat_flash = (anim.beat_flash + effective_beat_intensity * punch).clamp(0.0, 1.0);

            // Reverse stage spotlight sweep direction every 4 beats so concert mode stays dynamic!
            if anim.beat_counter % 4 == 0 {
                anim.sweep_dir = -anim.sweep_dir;
            }
            // Strong kicks in PAAAARTY fire a brief stage blinder pulse (~120ms decay)
            if is_party && effective_beat_intensity > 0.62 {
                anim.drop_blinder_env = anim.drop_blinder_env.max(0.85);
            }

            if effective_beat_intensity > 0.24 {
                let step = match effective_mood_kind {
                    MoodKind::Party => 0.37,
                    MoodKind::Wild => 0.28,
                    MoodKind::Aggressive => 0.24,
                    MoodKind::Energetic => 0.20,
                    MoodKind::Euphoric => 0.16,
                    MoodKind::Dark => 0.12,
                    MoodKind::Chill => 0.08,
                    MoodKind::Focus => 0.04,
                };
                anim.beat_color_step = (anim.beat_color_step + step).rem_euclid(1.0);
                anim.party_jump_idx = (anim.party_jump_idx + 1) % anim.active_palette_len.max(1);
            }

            Self::trigger_optical_zones(anim, effective_beat_intensity, effective_mood_kind);
        } else {
            let flash_decay = (1.0 - (-dt / zone_release_tau).exp()).clamp(0.02, 0.5);
            anim.beat_flash *= 1.0 - flash_decay;
        }

        // Advance stage spotlight sweep smoothly locked to BPM
        let sweep_speed = (bpm / 120.0) * 1.15 * phase_speed_mul * (0.2 + 0.8 * activity);
        anim.sweep_pos += anim.sweep_dir * dt * sweep_speed;
        if anim.sweep_pos >= 1.0 {
            anim.sweep_pos = 1.0;
            anim.sweep_dir = -1.0;
        } else if anim.sweep_pos <= 0.0 {
            anim.sweep_pos = 0.0;
            anim.sweep_dir = 1.0;
        }

        // Update smooth optical zone envelopes
        for z in 0..NUM_OPTICAL_ZONES {
            let tgt = anim.zone_targets[z];
            if tgt > anim.zone_envs[z] {
                let a = (1.0 - (-dt / zone_attack_tau).exp()).clamp(0.05, 0.88);
                anim.zone_envs[z] += (tgt - anim.zone_envs[z]) * a;
                if anim.zone_envs[z] >= tgt * 0.90 {
                    anim.zone_targets[z] = 0.0;
                }
            } else {
                let r = (1.0 - (-dt / zone_release_tau).exp()).clamp(0.015, 0.45);
                anim.zone_envs[z] += (0.0 - anim.zone_envs[z]) * r;
            }
        }

        // Update Philips Hue single-zone blinder/wash envelope:
        // In PAAAARTY or Drop: instant 100% spike, smooth deep exponential dim (~15–22%) between beats!
        let hue_floor = match effective_mood_kind {
            MoodKind::Party => 0.16,
            MoodKind::Wild | MoodKind::Aggressive => 0.15,
            MoodKind::Dark => 0.14,
            MoodKind::Energetic | MoodKind::Euphoric => 0.22,
            MoodKind::Chill | MoodKind::Focus => 0.26,
        };
        let hue_target = if (beat_triggered || anim.drop_blinder_env > 0.5) && activity > 0.25 {
            if is_party || mood.song_phase == SongPhase::Drop {
                1.0
            } else {
                (0.90 + 0.10 * effective_beat_intensity).clamp(0.88, 1.0)
            }
        } else {
            let energy_lift = anim.energy_env * (1.0 - contrast * 0.50) + combined_bass * 0.34;
            (hue_floor + energy_lift * (1.0 - hue_floor)).clamp(hue_floor, 1.0)
        };
        let hue_tau = if hue_target > anim.hue_dynamic_env {
            if is_party { 0.015 } else { 0.022 }
        } else {
            (zone_release_tau * 1.12).clamp(0.18, 0.38)
        };
        let h_alpha = (1.0 - (-dt / hue_tau).exp()).clamp(0.015, 0.88);
        anim.hue_dynamic_env += (hue_target - anim.hue_dynamic_env) * h_alpha;

        let bpm_factor = (bpm / 120.0).clamp(0.65, 1.65);
        let base_speed = match effective_mood_kind {
            MoodKind::Focus => 0.055,
            MoodKind::Chill => 0.14 + anim.mid_env * 0.14,
            MoodKind::Dark => 0.18 + combined_bass * 0.18,
            MoodKind::Euphoric => 0.28 + anim.mid_env * 0.32,
            MoodKind::Energetic => 0.40 + anim.energy_env * 0.36,
            MoodKind::Aggressive => 0.50 + combined_bass * 0.44,
            MoodKind::Wild => 0.62 + anim.energy_env * 0.50,
            MoodKind::Party => 0.82 + anim.energy_env * 0.68,
        };
        anim.phase = (anim.phase
            + dt * base_speed * bpm_factor * phase_speed_mul * (0.15 + 0.85 * activity))
            .rem_euclid(1000.0);

        let hue_offset_deg = if strict_palette {
            0.0
        } else {
            let hue_amp = match effective_mood_kind {
                MoodKind::Focus => 6.0,
                MoodKind::Chill | MoodKind::Dark => 10.0,
                MoodKind::Euphoric | MoodKind::Energetic => 15.0,
                MoodKind::Aggressive => 12.0,
                MoodKind::Wild | MoodKind::Party => 18.0,
            };
            anim.hue_drift = (anim.hue_drift + dt * (0.24 + anim.high_env * 0.45) * activity)
                .rem_euclid(std::f32::consts::TAU);
            anim.hue_drift.sin() * hue_amp
        };

        let center = (count as f32 - 1.0) * 0.5;
        let max_dist = center.max(1.0);
        let active_effect = Self::resolve_effect_style(global.effect_style, mood);
        let beat_idx = anim.beat_counter as usize;

        let mut target_pixels = Vec::with_capacity(count);

        for i in 0..count {
            let u = if count == 1 {
                0.0
            } else {
                i as f32 / (count - 1) as f32
            };
            let dist_norm = ((i as f32 - center).abs() / max_dist).clamp(0.0, 1.0);

            // Serene unified ambient breathing when paused or silent
            let breath = 0.5 + 0.5 * (anim.ambient_breath_phase + u * 1.6).sin();
            let ambient_color = Self::sample_morphed_palette(anim, u * 0.35 + anim.phase * 0.08);
            let ambient_gain = if is_hue {
                0.24 + 0.10 * breath
            } else {
                0.16 + 0.08 * breath
            };
            let calm_pixel = ambient_color.scale(ambient_gain * master_brightness);

            let (mut color, mut raw_gain, white_accent) = if mode == LightMode::BassOnly {
                let bass_c = if strict_palette {
                    Self::palette_at(anim, beat_idx)
                } else {
                    Self::sample_morphed_palette(anim, anim.phase * 0.12 + anim.beat_color_step * 0.3)
                };
                let accent_c = Self::palette_at(anim, beat_idx + 1);
                let g = if !is_strip {
                    Self::shape_contrast(combined_bass, contrast, 0.26, 0.10)
                } else {
                    let reach = (combined_bass * (1.22 + 0.18 * contrast) - dist_norm).clamp(0.0, 1.0);
                    let feathered = reach * reach * (3.0 - 2.0 * reach);
                    let floor = 0.12 * (1.0 - contrast);
                    (floor + (1.0 - floor) * feathered).clamp(0.0, 1.0)
                };
                (bass_c.lerp(accent_c, (combined_bass * 0.5).clamp(0.0, 0.55)), g, 0.0)
            } else if is_party && is_strip && global.effect_style == EffectStyle::Auto {
                // Full Concert Stage Show for WLED in PAAAARTY (Auto effect)!
                Self::render_party_concert_pixel(anim, u, dist_norm, combined_bass, mood.song_phase)
            } else {
                Self::render_standard_effect_pixel(
                    anim,
                    active_effect,
                    audio,
                    mood,
                    i,
                    u,
                    dist_norm,
                    is_strip,
                    is_party,
                    strict_palette,
                    activity,
                    contrast,
                    combined_bass,
                )
            };

            // Add Drop Blinder impact flash seamlessly across effects
            if anim.drop_blinder_env > 0.05 && effective_mood_kind != MoodKind::Focus && !is_aqara {
                raw_gain = (raw_gain + anim.drop_blinder_env * 0.55).clamp(0.0, 1.0);
            }

            if !strict_palette {
                color = color.shift_hue(hue_offset_deg, if is_party { 1.15 } else { 1.06 });
                if white_accent > 0.02 {
                    color = color.lerp(RgbColor::new(255, 255, 255), white_accent.clamp(0.0, 0.42));
                }
            }

            // Distinct mood luminance character + SongPhase intensity scaling
            raw_gain = (raw_gain * phase_gain_mul).clamp(0.0, 1.0);
            match effective_mood_kind {
                MoodKind::Dark => raw_gain *= 0.78,
                MoodKind::Focus => raw_gain = (0.44 + raw_gain * 0.28).clamp(0.42, 0.72),
                MoodKind::Euphoric => {
                    raw_gain = (raw_gain * 0.88 + 0.12 + anim.high_env * 0.14).clamp(0.28, 1.0);
                }
                MoodKind::Aggressive => {
                    raw_gain = (raw_gain.powf(1.20) + anim.beat_flash * 0.25).clamp(0.08, 1.0);
                }
                _ => {}
            }

            // Device-specific luminance calibration:
            // - Hue: Stage blinder/wash in PAAAARTY/Drop (100% spike -> smooth 15-22% dip)
            // - Aqara: Full rich saturated color in PAAAARTY (protected by >= 1.5s Zigbee limiter)
            let calibrated_gain = if is_hue {
                if contrast > 0.05 || is_party {
                    let dynamic_hue = anim.hue_dynamic_env * 0.76 + raw_gain * 0.24;
                    let lifted = dynamic_hue.powf(0.80).clamp(0.12, 1.0);
                    if is_party && (anim.beat_flash > 0.45 || anim.drop_blinder_env > 0.35) {
                        1.0
                    } else {
                        lifted
                    }
                } else {
                    let lifted = (0.34 + 0.66 * raw_gain.powf(0.72)).clamp(0.32, 1.0);
                    if anim.energy_env > 0.45 || anim.beat_flash > 0.4 {
                        lifted.max(0.86 + 0.14 * anim.energy_env.max(anim.beat_flash))
                    } else {
                        lifted
                    }
                }
            } else if is_aqara && is_party {
                1.0
            } else if is_trust_mouse {
                // Vivid single-zone mouse RGB curve: bright & responsive within 10–15 FPS budget
                let lifted = (0.30 + 0.70 * raw_gain.powf(0.76)).clamp(0.22, 1.0);
                if is_party && (anim.beat_flash > 0.45 || anim.drop_blinder_env > 0.35) {
                    1.0
                } else {
                    lifted
                }
            } else {
                raw_gain.clamp(0.0, 1.0)
            };

            // In PAAAARTY on Hue & single-zone mouse, jump vividly across contrasting palette colors on beats!
            if (is_hue || is_trust_mouse) && is_party && activity > 0.25 {
                let party_hue_color = Self::palette_at(anim, anim.party_jump_idx + i);
                color = color.lerp(party_hue_color, 0.78);
            }

            let active_pixel = color.scale(calibrated_gain * master_brightness);
            target_pixels.push(calm_pixel.lerp(active_pixel, activity));
        }

        let (attack_tau, release_tau) = match (mode, effective_mood_kind) {
            (_, MoodKind::Focus) => (0.38, 0.72),
            (_, MoodKind::Chill) => (0.14, 0.34),
            (_, MoodKind::Dark) => (0.12, 0.30),
            (_, MoodKind::Party) => (0.016, 0.11),
            (_, MoodKind::Wild) => (0.022, 0.13),
            (_, MoodKind::Aggressive) => (0.022, 0.14),
            _ => (0.045, 0.18),
        };

        let final_pixels = Self::apply_temporal_limiter(
            anim,
            &target_pixels,
            dt,
            false,
            attack_tau,
            release_tau,
        );

        Self::update_aqara_ambient(anim, &final_pixels, dt, is_party);
        final_pixels
    }

    #[allow(clippy::too_many_arguments)]
    fn render_standard_effect_pixel(
        anim: &DeviceAnimationState,
        active_effect: EffectStyle,
        audio: &AudioTelemetry,
        mood: &MoodState,
        i: usize,
        u: f32,
        dist_norm: f32,
        is_strip: bool,
        is_party: bool,
        strict_palette: bool,
        activity: f32,
        contrast: f32,
        combined_bass: f32,
    ) -> (RgbColor, f32, f32) {
        let beat_idx = anim.beat_counter as usize;

        match active_effect {
            EffectStyle::Magnitude | EffectStyle::Auto => {
                let mag = (combined_bass * 0.62 + anim.energy_env * 0.38 + anim.beat_flash * 0.28)
                    .clamp(0.0, 1.0);
                let g = if !is_strip {
                    Self::shape_contrast(mag, contrast, 0.32, 0.12)
                } else {
                    let radius = mag * (1.18 + 0.14 * contrast);
                    let feather_w = 0.24;
                    let edge = ((radius - dist_norm + feather_w) / (feather_w * 1.45)).clamp(0.0, 1.0);
                    let smooth_burst = edge * edge * (3.0 - 2.0 * edge);
                    let core_base = (1.0 - dist_norm).powf(1.5) * (0.24 - 0.18 * contrast);
                    (core_base + smooth_burst * (0.45 + 0.55 * mag)).clamp(0.0, 1.0)
                };
                let c = if strict_palette && is_party {
                    Self::palette_at(anim, beat_idx).lerp(Self::palette_at(anim, beat_idx + 1), dist_norm)
                } else {
                    let pos = dist_norm * 0.52 + anim.beat_color_step * 0.75 + anim.phase * 0.20;
                    Self::sample_morphed_palette(anim, pos)
                };
                (c, g, anim.beat_flash * if is_party { 0.25 } else { 0.10 })
            }

            EffectStyle::FrequencyBands => {
                if !is_strip {
                    let (band_v, idx) = match i % 4 {
                        0 => (anim.sub_bass_env, beat_idx),
                        1 => (anim.bass_env, beat_idx + 1),
                        2 => (anim.mid_env, beat_idx + 2),
                        _ => (anim.high_env, beat_idx + 3),
                    };
                    let g = Self::shape_contrast(band_v, contrast, 0.28, 0.10);
                    (Self::palette_at(anim, idx), g, anim.beat_flash * 0.10)
                } else {
                    let centers = [0.08f32, 0.34, 0.64, 0.90];
                    let raw_vals = [anim.sub_bass_env, anim.bass_env, anim.mid_env, anim.high_env];
                    let inv_2s2 = 1.0 / (2.0 * 0.17 * 0.17);

                    let mut r_acc = 0.0f32;
                    let mut g_acc = 0.0f32;
                    let mut b_acc = 0.0f32;
                    let mut w_sum = 0.0f32;
                    let mut peak_g = 0.0f32;

                    for b in 0..4 {
                        let d = dist_norm - centers[b];
                        let spatial = (-d * d * inv_2s2).exp();
                        let gated = Self::shape_contrast(raw_vals[b], contrast, 0.18, 0.0);
                        let contrib = spatial * gated;
                        if contrib > 0.002 {
                            let bc = if strict_palette {
                                Self::palette_at(anim, beat_idx + b)
                            } else {
                                Self::sample_morphed_palette(
                                    anim,
                                    b as f32 * 0.25 + anim.beat_color_step * 0.4 + anim.phase * 0.14,
                                )
                            };
                            r_acc += bc.r as f32 * contrib;
                            g_acc += bc.g as f32 * contrib;
                            b_acc += bc.b as f32 * contrib;
                            w_sum += contrib;
                            peak_g = peak_g.max(contrib);
                        }
                    }

                    let c = if w_sum > 0.002 {
                        RgbColor::new(
                            (r_acc / w_sum).round().clamp(0.0, 255.0) as u8,
                            (g_acc / w_sum).round().clamp(0.0, 255.0) as u8,
                            (b_acc / w_sum).round().clamp(0.0, 255.0) as u8,
                        )
                    } else {
                        Self::palette_at(anim, beat_idx)
                    };
                    let g = (peak_g * 0.85 + w_sum.min(1.0) * 0.22).clamp(0.0, 1.0);
                    (c, g, anim.beat_flash * if is_party { 0.24 } else { 0.08 })
                }
            }

            EffectStyle::Energy => {
                let power = (anim.energy_env * 0.72 + combined_bass * 0.28).clamp(0.0, 1.0);
                let focus_scale = if mood.mood == MoodKind::Focus { 0.42 } else { 1.0 };
                let shaped = Self::shape_contrast(
                    power * focus_scale + anim.beat_flash * 0.18 * focus_scale,
                    contrast,
                    0.30,
                    0.06,
                );
                let spatial = if is_strip {
                    1.0 - dist_norm * (0.28 * contrast)
                } else {
                    1.0
                };
                let pos = u * 0.45 + anim.phase * 0.16 + anim.beat_color_step * 0.45;
                let c = Self::sample_morphed_palette(anim, pos);
                (c, (shaped * spatial).clamp(0.0, 1.0), 0.0)
            }

            EffectStyle::BeatPulse => {
                if !is_strip {
                    let c = Self::palette_at(anim, anim.party_jump_idx + i);
                    let g = (anim.beat_flash * 0.72 + combined_bass * 0.42).clamp(0.0, 1.0);
                    (c, Self::shape_contrast(g, contrast, 0.28, 0.10), anim.beat_flash * 0.22)
                } else {
                    let (zone_color, zone_intensity) = Self::sample_feathered_zones(anim, u);
                    let ripple = (1.0 - (dist_norm - anim.beat_flash * 0.92).abs() * 1.8)
                        .clamp(0.0, 1.0)
                        * anim.beat_flash;
                    let base_glow =
                        (0.18 * (1.0 - contrast) + ripple * 0.42 * (1.0 - contrast * 0.5))
                            .clamp(0.0, 1.0);
                    let g = zone_intensity.max(base_glow).clamp(0.0, 1.0);
                    let accent = if anim.beat_flash > 0.50 {
                        (anim.beat_flash - 0.50) * if is_party { 0.45 } else { 0.22 }
                    } else {
                        0.0
                    };
                    (zone_color, g, accent)
                }
            }

            EffectStyle::Wavelength => {
                let spec_len = audio.spectrum.len().max(1);
                let f_idx = u * (spec_len - 1) as f32;
                let lo = f_idx.floor() as usize;
                let hi = (lo + 1).min(spec_len - 1);
                let frac = f_idx.fract();
                let v_lo = audio.spectrum.get(lo).copied().unwrap_or(0.0);
                let v_hi = audio.spectrum.get(hi).copied().unwrap_or(0.0);
                let bin_val = ((v_lo + (v_hi - v_lo) * frac) * activity).clamp(0.0, 1.0);

                let g = if !is_strip {
                    let avg_b = (combined_bass + anim.mid_env + anim.high_env) / 3.0;
                    Self::shape_contrast(avg_b.max(bin_val), contrast, 0.30, 0.10)
                } else {
                    let valley_wave =
                        ((u * 2.5 - anim.phase * 0.85) * std::f32::consts::TAU).sin() * 0.5 + 0.5;
                    let valley_mod = 1.0 - contrast * 0.45 * (1.0 - valley_wave);
                    let shaped = Self::shape_contrast(bin_val, contrast, 0.20, 0.0);
                    (shaped * valley_mod + anim.beat_flash * 0.12 * (1.0 - contrast * 0.5))
                        .clamp(0.0, 1.0)
                };
                let pos = u * 0.92 + anim.phase * 0.20 + anim.beat_color_step * 0.32;
                let c = Self::sample_morphed_palette(anim, pos);
                (c, g, anim.beat_flash * 0.08)
            }

            EffectStyle::KineticWave => {
                let amp = (0.35 + 0.50 * anim.mid_env + 0.25 * combined_bass).clamp(0.0, 1.0);
                let wave1 =
                    ((u * 2.0 - anim.phase * 1.05) * std::f32::consts::TAU).sin() * 0.5 + 0.5;
                let wave2 =
                    ((u * 3.2 + anim.phase * 0.55) * std::f32::consts::TAU).cos() * 0.5 + 0.5;
                let combined = (wave1 * 0.68 + wave2 * 0.32).clamp(0.0, 1.0);
                let valley_shaped = combined.powf(1.0 + contrast * 2.6);
                let floor = 0.24 * (1.0 - contrast);
                let g = (floor + valley_shaped * (0.25 + 0.75 * amp) + anim.beat_flash * 0.16 * combined)
                    .clamp(0.0, 1.0);
                let pos = u * 0.62 + anim.phase * 0.26 + wave1 * 0.18 + anim.beat_color_step * 0.35;
                let c = Self::sample_morphed_palette(anim, pos);
                (c, g, anim.beat_flash * 0.06)
            }
        }
    }

    fn apply_temporal_limiter(
        anim: &mut DeviceAnimationState,
        target_pixels: &[RgbColor],
        dt: f32,
        bypass: bool,
        attack_tau: f32,
        release_tau: f32,
    ) -> Vec<RgbColor> {
        let count = target_pixels.len();
        if bypass {
            anim.prev_pixels = target_pixels
                .iter()
                .map(|p| [p.r as f32, p.g as f32, p.b as f32])
                .collect();
            return target_pixels.to_vec();
        }

        if anim.prev_pixels.len() != count {
            anim.prev_pixels = target_pixels
                .iter()
                .map(|p| [p.r as f32, p.g as f32, p.b as f32])
                .collect();
        }

        let attack_alpha = (1.0 - (-dt / attack_tau).exp()).clamp(0.02, 0.88);
        let release_alpha = (1.0 - (-dt / release_tau).exp()).clamp(0.015, 0.65);

        let mut smoothed = Vec::with_capacity(count);
        for (i, tgt) in target_pixels.iter().enumerate() {
            let prev = &mut anim.prev_pixels[i];
            let tgt_arr = [tgt.r as f32, tgt.g as f32, tgt.b as f32];
            for ch in 0..3 {
                let a = if tgt_arr[ch] >= prev[ch] {
                    attack_alpha
                } else {
                    release_alpha
                };
                prev[ch] += (tgt_arr[ch] - prev[ch]) * a;
            }
            smoothed.push(RgbColor::new(
                prev[0].round().clamp(0.0, 255.0) as u8,
                prev[1].round().clamp(0.0, 255.0) as u8,
                prev[2].round().clamp(0.0, 255.0) as u8,
            ));
        }
        smoothed
    }

    fn update_aqara_ambient(
        anim: &mut DeviceAnimationState,
        pixels: &[RgbColor],
        dt: f32,
        is_party: bool,
    ) {
        let avg = Self::average_color(pixels);
        if !anim.initialized {
            anim.smoothed_ambient = [avg.r as f32, avg.g as f32, avg.b as f32];
            anim.initialized = true;
        } else {
            let alpha = (dt * if is_party { 2.4 } else { 1.3 }).clamp(0.01, 0.34);
            anim.smoothed_ambient[0] += (avg.r as f32 - anim.smoothed_ambient[0]) * alpha;
            anim.smoothed_ambient[1] += (avg.g as f32 - anim.smoothed_ambient[1]) * alpha;
            anim.smoothed_ambient[2] += (avg.b as f32 - anim.smoothed_ambient[2]) * alpha;
        }
    }

    pub fn smoothed_ambient_color(&self, device_id: &str, fallback: RgbColor) -> RgbColor {
        self.states
            .get(device_id)
            .filter(|s| s.initialized)
            .map(|s| {
                RgbColor::new(
                    s.smoothed_ambient[0].round().clamp(0.0, 255.0) as u8,
                    s.smoothed_ambient[1].round().clamp(0.0, 255.0) as u8,
                    s.smoothed_ambient[2].round().clamp(0.0, 255.0) as u8,
                )
            })
            .unwrap_or(fallback)
    }

    pub fn average_color(pixels: &[RgbColor]) -> RgbColor {
        if pixels.is_empty() {
            return RgbColor::BLACK;
        }
        let mut r = 0u32;
        let mut g = 0u32;
        let mut b = 0u32;
        for p in pixels {
            r += p.r as u32;
            g += p.g as u32;
            b += p.b as u32;
        }
        let n = pixels.len() as u32;
        RgbColor::new((r / n) as u8, (g / n) as u8, (b / n) as u8)
    }
}
