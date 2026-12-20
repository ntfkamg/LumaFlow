use crate::color::{enrich_palette_smart, palette_avg_saturation, palette_hue_spread};
use crate::state::{
    AiModelStatus, AppState, AudioTelemetry, EffectStyle, MoodKind, MoodState, RgbColor, SongPhase,
    DEFAULT_AI_MODEL_URL,
};
use std::collections::VecDeque;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tokio::io::AsyncWriteExt;
use tracing::{info, warn};

/// Fast AI Light Director tick (~250ms) for low-latency SongPhase (Drop / BuildUp / Breakdown) detection.
const DIRECTOR_TICK_INTERVAL: Duration = Duration::from_millis(250);
/// Full mood classification runs every 5 director ticks (~1.25s) with hysteresis.
const MOOD_CLASSIFY_EVERY_TICKS: u8 = 5;
const BEAT_WINDOW: Duration = Duration::from_secs(8);
const HYSTERESIS_REQUIRED_TICKS: u8 = 2;

/// 8-dimensional normalized acoustic feature vector compatible with both the
/// deterministic heuristic classifier and an optional ONNX mood classification model.
#[derive(Debug, Clone, Copy)]
pub struct AcousticFeatureVector {
    pub bpm_norm: f32,
    pub centroid_norm: f32,
    pub sub_bass_mean: f32,
    pub bass_dynamics: f32,
    pub mid_mean: f32,
    pub high_ratio: f32,
    pub rms_mean: f32,
    pub beat_density: f32,
}

impl AcousticFeatureVector {
    #[cfg_attr(not(feature = "onnx"), allow(dead_code))]
    pub fn as_slice(&self) -> [f32; 8] {
        [
            self.bpm_norm,
            self.centroid_norm,
            self.sub_bass_mean,
            self.bass_dynamics,
            self.mid_mean,
            self.high_ratio,
            self.rms_mean,
            self.beat_density,
        ]
    }
}

pub struct MoodClassifier {
    #[cfg(feature = "onnx")]
    onnx_env: Option<ort::environment::Environment>,
    #[cfg(feature = "onnx")]
    onnx_session: Option<ort::session::Session>,
    model_loaded_path: Option<String>,
}

impl MoodClassifier {
    pub fn new() -> Self {
        Self {
            #[cfg(feature = "onnx")]
            onnx_env: None,
            #[cfg(feature = "onnx")]
            onnx_session: None,
            model_loaded_path: None,
        }
    }

    pub fn unload(&mut self) {
        #[cfg(feature = "onnx")]
        {
            self.onnx_session = None;
            self.onnx_env = None;
        }
        self.model_loaded_path = None;
    }

    pub fn is_onnx_active(&self) -> bool {
        #[cfg(feature = "onnx")]
        {
            self.onnx_session.is_some()
        }
        #[cfg(not(feature = "onnx"))]
        {
            false
        }
    }

    pub fn try_load_onnx(&mut self, path: &Path) -> Result<(), String> {
        #[cfg(feature = "onnx")]
        {
            if !path.exists() {
                self.onnx_session = None;
                self.model_loaded_path = None;
                return Err(format!("ONNX model not found at {}", path.display()));
            }
            let env = match self.onnx_env.clone() {
                Some(e) => e,
                None => {
                    let built = ort::init()
                        .build()
                        .map_err(|e| format!("ONNX environment init error: {e}"))?;
                    self.onnx_env = Some(built.clone());
                    built
                }
            };
            let session = ort::session::Session::builder(&env)
                .map_err(|e| format!("ONNX builder error: {e}"))?
                .commit_from_file(path)
                .map_err(|e| format!("ONNX load error: {e}"))?;
            self.onnx_session = Some(session);
            self.model_loaded_path = Some(path.display().to_string());
            info!("Loaded local ONNX mood model from {}", path.display());
            Ok(())
        }
        #[cfg(not(feature = "onnx"))]
        {
            let _ = path;
            self.model_loaded_path = None;
            Err(
                "ONNX soubor připraven — pro nativní inference zkompilujte s `--features onnx`; aktivní je rychlá vestavěná heuristika."
                    .to_string(),
            )
        }
    }

    pub fn classify(&mut self, features: AcousticFeatureVector) -> (MoodKind, f32, &'static str) {
        #[cfg(feature = "onnx")]
        if let Some(session) = self.onnx_session.as_mut() {
            if let Ok(result) = Self::infer_onnx(session, features) {
                return (result.0, result.1, "onnx");
            }
        }
        let (mood, confidence) = Self::classify_heuristic(features);
        (mood, confidence, "heuristic")
    }

    #[cfg(feature = "onnx")]
    fn infer_onnx(
        session: &mut ort::session::Session,
        features: AcousticFeatureVector,
    ) -> Result<(MoodKind, f32), String> {
        let input = features.as_slice();
        let tensor = ort::value::Value::from_array(([1usize, 8usize], input.to_vec()))
            .map_err(|e| format!("ONNX tensor error: {e}"))?;
        let outputs = session
            .run(ort::inputs![tensor])
            .map_err(|e| format!("ONNX inference error: {e}"))?;
        let (_shape, logits) = outputs[0]
            .try_extract_tensor::<f32>()
            .map_err(|e| format!("ONNX output extract error: {e}"))?;
        if logits.len() < 5 {
            return Err("Expected at least 5 mood logits".to_string());
        }
        let n_classes = logits.len().min(8);
        let max_v = logits
            .iter()
            .take(n_classes)
            .copied()
            .fold(f32::NEG_INFINITY, f32::max);
        let exps: Vec<f32> = logits
            .iter()
            .take(n_classes)
            .map(|v| (v - max_v).exp())
            .collect();
        let sum: f32 = exps.iter().sum::<f32>().max(1e-6);
        let probs: Vec<f32> = exps.iter().map(|e| e / sum).collect();

        let (best_idx, &best_prob) = probs
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .unwrap_or((0, &0.5));
        let mood = match best_idx {
            0 => MoodKind::Chill,
            1 => MoodKind::Wild,
            2 => MoodKind::Party,
            3 => MoodKind::Euphoric,
            4 => MoodKind::Dark,
            5 => MoodKind::Energetic,
            6 => MoodKind::Aggressive,
            _ => MoodKind::Focus,
        };
        Ok((mood, best_prob.clamp(0.0, 1.0)))
    }

    /// Enhanced deterministic acoustic classifier spanning Chill, Focus, Dark,
    /// Euphoric, Energetic, Wild, and Aggressive.
    pub fn classify_heuristic(f: AcousticFeatureVector) -> (MoodKind, f32) {
        if f.rms_mean < 0.025 {
            return (MoodKind::Focus, 0.86);
        }

        let score_aggressive = (0.36 * f.bass_dynamics
            + 0.28 * f.sub_bass_mean
            + 0.20 * f.bpm_norm
            + 0.16 * f.rms_mean)
            * if f.centroid_norm < 0.56 { 1.14 } else { 0.88 };

        let score_wild = 0.30 * f.beat_density
            + 0.28 * f.bass_dynamics
            + 0.24 * f.bpm_norm
            + 0.18 * f.high_ratio;

        let score_energetic = 0.34 * f.bpm_norm
            + 0.24 * f.beat_density
            + 0.24 * f.rms_mean
            + 0.18 * f.centroid_norm;

        let score_euphoric = 0.36 * f.centroid_norm
            + 0.30 * f.high_ratio
            + 0.20 * f.mid_mean
            + 0.14 * f.bpm_norm;

        let score_dark = 0.38 * (1.0 - f.centroid_norm)
            + 0.32 * f.sub_bass_mean
            + 0.18 * (1.0 - f.high_ratio)
            + 0.12 * (1.0 - f.bpm_norm);

        let score_chill = 0.34 * (1.0 - f.bass_dynamics)
            + 0.28 * (1.0 - f.bpm_norm)
            + 0.22 * (1.0 - f.beat_density)
            + 0.16 * f.mid_mean;

        let score_focus = 0.38 * (1.0 - f.beat_density)
            + 0.30 * (1.0 - f.bass_dynamics)
            + 0.20 * (1.0 - f.rms_mean)
            + 0.12 * (1.0 - f.sub_bass_mean);

        let candidates = [
            (MoodKind::Chill, score_chill),
            (MoodKind::Wild, score_wild),
            (MoodKind::Euphoric, score_euphoric),
            (MoodKind::Dark, score_dark),
            (MoodKind::Energetic, score_energetic),
            (MoodKind::Aggressive, score_aggressive),
            (MoodKind::Focus, score_focus),
        ];

        let mut sorted = candidates;
        sorted.sort_by(|a, b| b.1.total_cmp(&a.1));

        let best = sorted[0];
        let runner_up = sorted[1];
        let margin = (best.1 - runner_up.1).clamp(0.0, 0.5);
        let confidence = (0.56 + margin * 0.85).clamp(0.54, 0.98);
        (best.0, confidence)
    }
}

struct WindowAccumulator {
    samples: usize,
    sub_bass_sum: f32,
    bass_values: Vec<f32>,
    mid_sum: f32,
    high_sum: f32,
    rms_sum: f32,
    centroid_sum: f32,
    beat_times: VecDeque<Instant>,
}

impl WindowAccumulator {
    fn new() -> Self {
        Self {
            samples: 0,
            sub_bass_sum: 0.0,
            bass_values: Vec::with_capacity(128),
            mid_sum: 0.0,
            high_sum: 0.0,
            rms_sum: 0.0,
            centroid_sum: 0.0,
            beat_times: VecDeque::with_capacity(64),
        }
    }

    fn push(&mut self, frame: &AudioTelemetry, now: Instant) {
        self.samples += 1;
        self.sub_bass_sum += frame.bands[0];
        self.bass_values
            .push((frame.bands[0] + frame.bands[1]) * 0.5);
        self.mid_sum += frame.bands[2];
        self.high_sum += frame.bands[3];
        self.rms_sum += frame.rms;
        self.centroid_sum += frame.spectral_centroid_hz;

        if frame.beat {
            let can_record = self
                .beat_times
                .back()
                .map(|last| now.duration_since(*last) >= Duration::from_millis(240))
                .unwrap_or(true);
            if can_record {
                self.beat_times.push_back(now);
            }
        }
        while let Some(&front) = self.beat_times.front() {
            if now.duration_since(front) > BEAT_WINDOW {
                self.beat_times.pop_front();
            } else {
                break;
            }
        }
    }

    fn estimate_bpm(&self) -> f32 {
        if self.beat_times.len() < 3 {
            return 0.0;
        }
        let mut intervals_ms: Vec<f32> = self
            .beat_times
            .iter()
            .zip(self.beat_times.iter().skip(1))
            .map(|(a, b)| b.duration_since(*a).as_secs_f32() * 1000.0)
            .filter(|&ms| (280.0..=1200.0).contains(&ms))
            .collect();
        if intervals_ms.is_empty() {
            return 0.0;
        }
        intervals_ms.sort_by(|a, b| a.total_cmp(b));
        let median_ms = intervals_ms[intervals_ms.len() / 2];
        let mut bpm = 60_000.0 / median_ms;
        while bpm < 70.0 {
            bpm *= 2.0;
        }
        while bpm > 175.0 {
            bpm *= 0.5;
        }
        bpm
    }

    fn extract_and_reset(&mut self) -> (AcousticFeatureVector, f32, f32, f32) {
        let n = self.samples.max(1) as f32;
        let sub_bass_mean = (self.sub_bass_sum / n).clamp(0.0, 1.0);
        let mid_mean = (self.mid_sum / n).clamp(0.0, 1.0);
        let high_mean = (self.high_sum / n).clamp(0.0, 1.0);
        let rms_mean = (self.rms_sum / n).clamp(0.0, 1.0);
        let centroid_hz = self.centroid_sum / n;

        let bass_mean = if self.bass_values.is_empty() {
            0.0
        } else {
            self.bass_values.iter().sum::<f32>() / self.bass_values.len() as f32
        };
        let bass_var = if self.bass_values.is_empty() {
            0.0
        } else {
            self.bass_values
                .iter()
                .map(|v| (v - bass_mean).powi(2))
                .sum::<f32>()
                / self.bass_values.len() as f32
        };
        let bass_dynamics = (bass_var.sqrt() * 2.8).clamp(0.0, 1.0);

        let bpm = self.estimate_bpm();
        let bpm_norm = if bpm <= 0.0 {
            0.25
        } else {
            ((bpm - 65.0) / 105.0).clamp(0.0, 1.0)
        };
        let centroid_norm = ((centroid_hz - 250.0) / 3500.0).clamp(0.0, 1.0);
        let energy_total = (sub_bass_mean + mid_mean + high_mean).max(0.001);
        let high_ratio = (high_mean / energy_total).clamp(0.0, 1.0);
        let beat_density = (self.beat_times.len() as f32 / 16.0).clamp(0.0, 1.0);

        self.samples = 0;
        self.sub_bass_sum = 0.0;
        self.bass_values.clear();
        self.mid_sum = 0.0;
        self.high_sum = 0.0;
        self.rms_sum = 0.0;
        self.centroid_sum = 0.0;

        let features = AcousticFeatureVector {
            bpm_norm,
            centroid_norm,
            sub_bass_mean,
            bass_dynamics,
            mid_mean,
            high_ratio,
            rms_mean,
            beat_density,
        };
        (features, bpm, centroid_hz, bass_dynamics)
    }
}

/// Real-time song structure tracker comparing short-term (~0.45s) vs medium-term (~3.2s)
/// acoustic energy, high-frequency tension, beat density, and SMTC/raw RMS silence state.
struct SongPhaseDirector {
    short_rms: f32,
    long_rms: f32,
    prev_short_rms: f32,
    short_high: f32,
    long_high: f32,
    current_phase: SongPhase,
    pending_phase: Option<SongPhase>,
    pending_ticks: u8,
    phase_entered_at: Instant,
    track_started_at: Instant,
    last_track_sig: String,
    outro_fall_ticks: u8,
    buildup_rise_ticks: u8,
    was_silent: bool,
    recent_beats: u32,
}

impl SongPhaseDirector {
    fn new() -> Self {
        let now = Instant::now();
        Self {
            short_rms: 0.0,
            long_rms: 0.0,
            prev_short_rms: 0.0,
            short_high: 0.0,
            long_high: 0.0,
            current_phase: SongPhase::Verse,
            pending_phase: None,
            pending_ticks: 0,
            phase_entered_at: now,
            track_started_at: now,
            last_track_sig: String::new(),
            outro_fall_ticks: 0,
            buildup_rise_ticks: 0,
            was_silent: true,
            recent_beats: 0,
        }
    }

    fn ingest(&mut self, frame: &AudioTelemetry) {
        // 60 Hz exponential moving averages: short (~0.45s), long (~3.2s)
        self.short_rms += (frame.rms - self.short_rms) * 0.065;
        self.long_rms += (frame.rms - self.long_rms) * 0.0085;
        self.short_high += (frame.bands[3] - self.short_high) * 0.065;
        self.long_high += (frame.bands[3] - self.long_high) * 0.009;
        if frame.beat {
            self.recent_beats = self.recent_beats.saturating_add(1);
        }
    }

    /// Evaluates current SongPhase every ~250ms with hysteresis so Drops trigger immediately
    /// while Verse / BuildUp / Breakdown / Outro transitions never chatter.
    fn evaluate(
        &mut self,
        latest_audio: &AudioTelemetry,
        track_sig: &str,
        is_playing: bool,
        has_session: bool,
        now: Instant,
    ) -> (SongPhase, f32, bool) {
        let prev_phase = self.current_phase;

        // Track change resets Intro clock cleanly
        if !track_sig.is_empty() && track_sig != self.last_track_sig {
            self.last_track_sig = track_sig.to_string();
            self.track_started_at = now;
            self.outro_fall_ticks = 0;
            self.buildup_rise_ticks = 0;
            self.current_phase = SongPhase::Intro;
            self.phase_entered_at = now;
            self.pending_phase = None;
            self.pending_ticks = 0;
            self.recent_beats = 0;
            return (SongPhase::Intro, 0.35, prev_phase != SongPhase::Intro);
        }

        let is_paused = has_session && !is_playing && latest_audio.raw_rms < 0.014;
        let is_silent = latest_audio.is_silent || latest_audio.raw_rms < 0.0045;
        let rms_delta = self.short_rms - self.prev_short_rms;
        self.prev_short_rms = self.short_rms;
        let beats_window = self.recent_beats;
        self.recent_beats = 0;

        if is_silent || is_paused {
            self.was_silent = true;
            self.buildup_rise_ticks = 0;
            self.outro_fall_ticks = self.outro_fall_ticks.saturating_add(1);
        } else {
            if self.was_silent {
                // Sound emerged after silence -> clean Intro phase
                self.was_silent = false;
                self.track_started_at = now;
                self.outro_fall_ticks = 0;
                self.current_phase = SongPhase::Intro;
                self.phase_entered_at = now;
                return (SongPhase::Intro, 0.38, prev_phase != SongPhase::Intro);
            }
            if rms_delta > 0.012 && self.short_high >= self.long_high * 0.95 {
                self.buildup_rise_ticks = self.buildup_rise_ticks.saturating_add(1);
            } else if rms_delta < -0.015 {
                self.buildup_rise_ticks = 0;
            }

            if latest_audio.raw_rms < 0.024 && rms_delta <= 0.003 {
                self.outro_fall_ticks = self.outro_fall_ticks.saturating_add(1);
            } else {
                self.outro_fall_ticks = 0;
            }
        }

        let phase_age = now.duration_since(self.phase_entered_at).as_secs_f32();
        let track_age = now.duration_since(self.track_started_at).as_secs_f32();
        let energy_ratio = self.short_rms / self.long_rms.max(0.05);

        // Priority 1: Outro (silence / pause / trailing fade-out)
        let candidate = if is_silent || is_paused || self.outro_fall_ticks >= 4 {
            SongPhase::Outro
        }
        // Priority 2: Drop (sudden energy surge or strong kick explosion after BuildUp/Breakdown)
        else if (energy_ratio >= 1.36 && self.short_rms >= 0.34 && (beats_window >= 1 || latest_audio.bands[0] > 0.45))
            || (matches!(self.current_phase, SongPhase::BuildUp | SongPhase::Breakdown)
                && energy_ratio >= 1.24
                && self.short_rms >= 0.30
                && latest_audio.bands[0] > 0.42)
        {
            SongPhase::Drop
        }
        // Hold active Drop for at least 2.4s while energy remains elevated
        else if self.current_phase == SongPhase::Drop && phase_age < 2.6 && self.short_rms > 0.24 {
            SongPhase::Drop
        }
        // Priority 3: Intro (first ~3.5s of track while energy is still settling)
        else if track_age < 3.5 && self.short_rms < 0.55 {
            SongPhase::Intro
        }
        // Priority 4: BuildUp (sustained rising energy & high-frequency tension)
        else if self.buildup_rise_ticks >= 3
            || (energy_ratio >= 1.12 && self.short_high > self.long_high * 1.16 && self.short_rms > 0.18)
        {
            SongPhase::BuildUp
        }
        // Priority 5: Breakdown (distinct quiet dramatic dip mid-track)
        else if energy_ratio <= 0.66 && self.long_rms >= 0.22 && self.short_rms >= 0.04 {
            SongPhase::Breakdown
        } else {
            SongPhase::Verse
        };

        // Drops & Outros transition with minimal latency; Verse/BuildUp/Breakdown require hysteresis
        let required_ticks = match candidate {
            SongPhase::Drop => 1,
            SongPhase::Outro => 2,
            _ => 3,
        };

        if candidate == self.current_phase {
            self.pending_phase = None;
            self.pending_ticks = 0;
        } else if self.pending_phase == Some(candidate) {
            self.pending_ticks += 1;
            if self.pending_ticks >= required_ticks {
                self.current_phase = candidate;
                self.phase_entered_at = now;
                self.pending_phase = None;
                self.pending_ticks = 0;
            }
        } else if required_ticks == 1 {
            self.current_phase = candidate;
            self.phase_entered_at = now;
            self.pending_phase = None;
            self.pending_ticks = 0;
        } else {
            self.pending_phase = Some(candidate);
            self.pending_ticks = 1;
        }

        let intensity = match self.current_phase {
            SongPhase::Drop => (0.85 + self.short_rms * 0.15).clamp(0.85, 1.0),
            SongPhase::BuildUp => (0.55 + self.buildup_rise_ticks as f32 * 0.08).clamp(0.55, 0.95),
            SongPhase::Verse => (0.45 + self.short_rms * 0.45).clamp(0.40, 0.85),
            SongPhase::Breakdown => 0.30,
            SongPhase::Intro => 0.35,
            SongPhase::Outro => 0.15,
        };

        (self.current_phase, intensity, self.current_phase != prev_phase)
    }
}

/// Dynamic AI Light Director choreography mapping: selects the ideal effect inside a song
/// based on both the current `SongPhase` and `MoodKind` when user has `EffectStyle::Auto`.
pub fn direct_effect_for(phase: SongPhase, mood: MoodKind) -> EffectStyle {
    if mood == MoodKind::Focus {
        return EffectStyle::Energy;
    }
    match phase {
        SongPhase::Intro | SongPhase::Outro => EffectStyle::KineticWave,
        SongPhase::Breakdown => match mood {
            MoodKind::Dark => EffectStyle::Magnitude,
            _ => EffectStyle::KineticWave,
        },
        SongPhase::BuildUp => EffectStyle::Energy,
        SongPhase::Drop => match mood {
            MoodKind::Party | MoodKind::Wild | MoodKind::Aggressive => EffectStyle::BeatPulse,
            _ => EffectStyle::Magnitude,
        },
        SongPhase::Verse => match mood {
            MoodKind::Chill | MoodKind::Dark => EffectStyle::KineticWave,
            MoodKind::Euphoric => EffectStyle::Wavelength,
            MoodKind::Energetic | MoodKind::Party => EffectStyle::FrequencyBands,
            MoodKind::Wild => EffectStyle::Magnitude,
            MoodKind::Aggressive => EffectStyle::BeatPulse,
            MoodKind::Focus => EffectStyle::Energy,
        },
    }
}

/// Semantic color decision engine:
/// - For energetic/electronic/high-BPM tracks with faded, brownish, or narrow album palettes,
///   automatically enriches contrast & saturation in HSV (or blends vivid club tones when !palette_only).
/// - For calm/acoustic tracks, faithfully preserves warm natural tones from the album art.
pub fn harmonize_palette(
    mood: MoodKind,
    album_palette: &[RgbColor],
    palette_only: bool,
    estimated_bpm: f32,
) -> Vec<RgbColor> {
    let is_party = matches!(mood, MoodKind::Party);
    let is_electronic_energy = is_party
        || estimated_bpm >= 118.0
        || matches!(mood, MoodKind::Wild | MoodKind::Energetic | MoodKind::Aggressive);

    if album_palette.is_empty() {
        return mood.default_palette();
    }

    let spread = palette_hue_spread(album_palette);
    let avg_sat = palette_avg_saturation(album_palette);
    let album_is_dull_or_narrow = spread < 45.0 || avg_sat < 0.44;

    if palette_only {
        // Respect album art's own hue anchor while enriching narrow/dull covers for lively LEDs
        let target_sat = if is_party {
            0.88
        } else if is_electronic_energy {
            0.78
        } else {
            0.64
        };
        if album_is_dull_or_narrow || is_party {
            return enrich_palette_smart(album_palette, target_sat, is_electronic_energy);
        }
        return album_palette.to_vec();
    }

    // Semantic AI mode (!palette_only):
    // Calm/acoustic music -> stay faithful to warm organic album art tones
    if matches!(mood, MoodKind::Chill | MoodKind::Focus) && !album_is_dull_or_narrow {
        return album_palette.to_vec();
    }

    // Energetic / electronic / PAAAARTY on dull/brownish album covers -> inject vivid club contrast!
    let mood_palette = mood.default_palette();
    if is_electronic_energy && album_is_dull_or_narrow {
        let enriched = enrich_palette_smart(album_palette, if is_party { 0.90 } else { 0.82 }, true);
        return (0..4)
            .map(|i| {
                let a = enriched[i % enriched.len()];
                let m = mood_palette[i % mood_palette.len()];
                a.lerp(m, if is_party { 0.48 } else { 0.32 })
                    .boost_vivid(if is_party { 0.88 } else { 0.78 }, 0.65)
            })
            .collect();
    }

    if is_party {
        let mut out = mood_palette;
        if let Some(&a0) = album_palette.first() {
            out[0] = a0.boost_vivid(0.92, 0.90).lerp(out[0], 0.35);
        }
        if let Some(&a1) = album_palette.get(1) {
            out[2] = a1.boost_vivid(0.92, 0.90).lerp(out[2], 0.35);
        }
        return out;
    }

    let blend_weight = match mood {
        MoodKind::Aggressive => 0.44,
        MoodKind::Dark => 0.40,
        MoodKind::Wild => 0.34,
        MoodKind::Energetic => 0.28,
        MoodKind::Euphoric => 0.24,
        MoodKind::Chill => 0.20,
        MoodKind::Focus => 0.26,
        MoodKind::Party => 0.48,
    };

    let min_sat = match mood {
        MoodKind::Focus => 0.44,
        MoodKind::Chill => 0.54,
        MoodKind::Dark => 0.65,
        _ => 0.74,
    };

    let count = album_palette.len().clamp(3, 5);
    (0..count)
        .map(|i| {
            let album_c = album_palette[i % album_palette.len()];
            let mood_c = mood_palette[i % mood_palette.len()];
            album_c.lerp(mood_c, blend_weight).boost_vivid(min_sat, 0.48)
        })
        .collect()
}

pub fn mood_profile(mood: MoodKind) -> (f32, &'static str) {
    match mood {
        MoodKind::Chill => (0.28, "Liquid Aurora"),
        MoodKind::Wild => (0.86, "Wild Contrast"),
        MoodKind::Party => (1.00, "Club Show"),
        MoodKind::Euphoric => (0.64, "Prism Wave"),
        MoodKind::Dark => (0.34, "Midnight Pulse"),
        MoodKind::Energetic => (0.76, "Kinetic Rhythm"),
        MoodKind::Aggressive => (0.92, "Crimson Impact"),
        MoodKind::Focus => (0.14, "Harmonic Aura"),
    }
}

/// Immediately updates the active MoodState palette & override flag (used when user clicks
/// a mood pill or when Spotify switches tracks) without waiting for the next AI window.
pub fn refresh_mood_palette_now(state: &Arc<AppState>, app_handle: &AppHandle) {
    let (mood_override, palette_only) = {
        let cfg = state.config.read();
        (cfg.mood_override, cfg.palette_only)
    };
    let album_palette = state.media.read().dominant_palette.clone();
    let current = state.mood.read().clone();

    let effective_mood = mood_override.unwrap_or(current.mood);
    let palette = harmonize_palette(
        effective_mood,
        &album_palette,
        palette_only,
        current.estimated_bpm,
    );
    let (transition_speed, effect_style) = mood_profile(effective_mood);
    let directed_effect = direct_effect_for(current.song_phase, effective_mood);

    let updated = MoodState {
        mood: effective_mood,
        directed_effect,
        confidence: if mood_override.is_some() {
            1.0
        } else {
            current.confidence
        },
        palette,
        transition_speed,
        effect_style: effect_style.to_string(),
        is_override: mood_override.is_some(),
        ..current
    };

    *state.mood.write() = updated.clone();
    let _ = app_handle.emit("lumaflow://mood-update", &updated);
}

pub fn spawn_ai_engine(state: Arc<AppState>, app_handle: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut rx = state.audio_tx.subscribe();
        let mut classifier = MoodClassifier::new();

        let try_reload_model = |classifier: &mut MoodClassifier, state: &Arc<AppState>| {
            let custom_path = state.config.read().onnx_model_path.clone();
            let target_path = custom_path
                .filter(|p| !p.trim().is_empty())
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| state.default_model_path());

            if target_path.exists() {
                match classifier.try_load_onnx(&target_path) {
                    Ok(()) => {
                        let mut st = state.ai_model_status.write();
                        st.active_engine = "onnx".to_string();
                        st.state = "ready".to_string();
                        st.error = None;
                    }
                    Err(msg) => {
                        info!("ONNX fallback: {msg}");
                        let mut st = state.ai_model_status.write();
                        st.active_engine = "heuristic".to_string();
                    }
                }
            } else {
                classifier.unload();
                let mut st = state.ai_model_status.write();
                st.active_engine = "heuristic".to_string();
                if st.state != "downloading" {
                    st.state = "not_downloaded".to_string();
                }
            }
        };

        try_reload_model(&mut classifier, &state);
        let mut last_model_rev = state.current_model_revision();

        let mut acc = WindowAccumulator::new();
        let mut director = SongPhaseDirector::new();
        let mut tick = tokio::time::interval(DIRECTOR_TICK_INTERVAL);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        let mut active_ai_mood = MoodKind::Chill;
        let mut pending_mood: Option<MoodKind> = None;
        let mut pending_streak: u8 = 0;
        let mut director_tick_counter: u8 = 0;

        loop {
            tokio::select! {
                recv = rx.recv() => {
                    match recv {
                        Ok(frame) => {
                            acc.push(&frame, Instant::now());
                            director.ingest(&frame);
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    }
                }
                _ = tick.tick() => {
                    let rev = state.current_model_revision();
                    if rev != last_model_rev {
                        last_model_rev = rev;
                        try_reload_model(&mut classifier, &state);
                    }

                    let latest_audio = state.latest_audio.read().clone();
                    let (track_sig, is_playing, has_session, album_palette) = {
                        let m = state.media.read();
                        (
                            format!("{}|{}", m.title, m.artist),
                            m.is_playing,
                            m.has_session,
                            m.dominant_palette.clone(),
                        )
                    };

                    // Fast 250ms SongPhase evaluation (catches Drops & BuildUps immediately!)
                    let (song_phase, phase_intensity, phase_changed) =
                        director.evaluate(&latest_audio, &track_sig, is_playing, has_session, Instant::now());

                    director_tick_counter = director_tick_counter.wrapping_add(1);
                    let run_full_mood = director_tick_counter % MOOD_CLASSIFY_EVERY_TICKS == 0;

                    if run_full_mood {
                        let (features, bpm, centroid_hz, bass_dynamics) = acc.extract_and_reset();
                        let (raw_mood, confidence, source) = classifier.classify(features);

                        if raw_mood == active_ai_mood {
                            pending_mood = None;
                            pending_streak = 0;
                        } else if pending_mood == Some(raw_mood) {
                            pending_streak += 1;
                            if pending_streak >= HYSTERESIS_REQUIRED_TICKS {
                                active_ai_mood = raw_mood;
                                pending_mood = None;
                                pending_streak = 0;
                            }
                        } else {
                            pending_mood = Some(raw_mood);
                            pending_streak = 1;
                        }

                        let (mood_override, palette_only) = {
                            let cfg = state.config.read();
                            (cfg.mood_override, cfg.palette_only)
                        };
                        let effective_mood = mood_override.unwrap_or(active_ai_mood);
                        let palette = harmonize_palette(effective_mood, &album_palette, palette_only, bpm);
                        let (transition_speed, effect_style) = mood_profile(effective_mood);
                        let directed_effect = direct_effect_for(song_phase, effective_mood);

                        let next_mood = MoodState {
                            mood: effective_mood,
                            song_phase,
                            phase_intensity,
                            directed_effect,
                            confidence: if mood_override.is_some() { 1.0 } else { confidence },
                            estimated_bpm: bpm,
                            spectral_centroid_hz: centroid_hz,
                            bass_dynamics,
                            palette,
                            transition_speed,
                            effect_style: effect_style.to_string(),
                            engine_source: if classifier.is_onnx_active() {
                                "onnx".to_string()
                            } else {
                                source.to_string()
                            },
                            is_override: mood_override.is_some(),
                        };

                        *state.mood.write() = next_mood.clone();
                        let _ = app_handle.emit("lumaflow://mood-update", &next_mood);
                    } else if phase_changed {
                        let current = state.mood.read().clone();
                        let directed_effect = direct_effect_for(song_phase, current.mood);
                        let updated = MoodState {
                            song_phase,
                            phase_intensity,
                            directed_effect,
                            ..current
                        };
                        *state.mood.write() = updated.clone();
                        let _ = app_handle.emit("lumaflow://mood-update", &updated);
                    }
                }
            }
        }
    });
}

/// Streams the local ONNX mood classifier model to `%APPDATA%/LumaFlow/models/mood_classifier.onnx`
/// asynchronously without blocking UI or audio threads, emitting live progress events.
pub async fn download_ai_model(
    state: Arc<AppState>,
    app_handle: AppHandle,
    custom_url: Option<String>,
) -> Result<AiModelStatus, String> {
    {
        let st = state.ai_model_status.read();
        if st.state == "downloading" {
            return Err("Stahování modelu již probíhá.".to_string());
        }
    }

    let url = custom_url
        .map(|u| u.trim().to_string())
        .filter(|u| !u.is_empty())
        .unwrap_or_else(|| DEFAULT_AI_MODEL_URL.to_string());

    let models_dir = state.models_dir();
    let final_path = state.default_model_path();
    let tmp_path = models_dir.join("mood_classifier.onnx.part");

    std::fs::create_dir_all(&models_dir)
        .map_err(|e| format!("Nepodařilo se vytvořit složku models: {e}"))?;

    {
        let mut st = state.ai_model_status.write();
        st.state = "downloading".to_string();
        st.downloaded_bytes = 0;
        st.total_bytes = 0;
        st.progress_percent = 0.0;
        st.error = None;
        st.model_url = url.clone();
        let _ = app_handle.emit("lumaflow://ai-model-progress", &*st);
    }

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(600))
        .user_agent("LumaFlow/0.1 (Windows)")
        .build()
        .map_err(|e| format!("Chyba HTTP klienta: {e}"))?;

    let mut resp = match client.get(&url).send().await {
        Ok(r) if r.status().is_success() => r,
        Ok(r) => {
            let msg = format!("Server vrátil HTTP {} při stahování modelu.", r.status());
            mark_download_error(&state, &app_handle, &msg);
            return Err(msg);
        }
        Err(e) => {
            let msg = format!("Nepodařilo se připojit k serveru: {e}");
            mark_download_error(&state, &app_handle, &msg);
            return Err(msg);
        }
    };

    let total_bytes = resp.content_length().unwrap_or(0);
    let mut file = tokio::fs::File::create(&tmp_path)
        .await
        .map_err(|e| format!("Nelze vytvořit dočasný soubor modelu: {e}"))?;

    let mut downloaded: u64 = 0;
    let mut last_emit = Instant::now();

    while let Some(chunk_res) = resp.chunk().await.transpose() {
        let chunk = match chunk_res {
            Ok(c) => c,
            Err(e) => {
                let _ = tokio::fs::remove_file(&tmp_path).await;
                let msg = format!("Chyba během stahování dat: {e}");
                mark_download_error(&state, &app_handle, &msg);
                return Err(msg);
            }
        };

        if let Err(e) = file.write_all(&chunk).await {
            let _ = tokio::fs::remove_file(&tmp_path).await;
            let msg = format!("Chyba zápisu na disk: {e}");
            mark_download_error(&state, &app_handle, &msg);
            return Err(msg);
        }

        downloaded += chunk.len() as u64;
        if last_emit.elapsed() >= Duration::from_millis(120) {
            last_emit = Instant::now();
            let pct = if total_bytes > 0 {
                (downloaded as f32 / total_bytes as f32 * 100.0).clamp(0.0, 99.5)
            } else {
                0.0
            };
            let mut st = state.ai_model_status.write();
            st.downloaded_bytes = downloaded;
            st.total_bytes = total_bytes;
            st.progress_percent = pct;
            let _ = app_handle.emit("lumaflow://ai-model-progress", &*st);
        }
    }

    if let Err(e) = file.flush().await {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        let msg = format!("Chyba dokončení zápisu modelu: {e}");
        mark_download_error(&state, &app_handle, &msg);
        return Err(msg);
    }
    drop(file);

    if downloaded < 1024 {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        let msg = "Stažený soubor je příliš malý nebo neplatný.".to_string();
        mark_download_error(&state, &app_handle, &msg);
        return Err(msg);
    }

    if final_path.exists() {
        let _ = tokio::fs::remove_file(&final_path).await;
    }
    if let Err(e) = tokio::fs::rename(&tmp_path, &final_path).await {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        let msg = format!("Nelze uložit model do cílové složky: {e}");
        mark_download_error(&state, &app_handle, &msg);
        return Err(msg);
    }

    {
        let mut cfg = state.config.write();
        cfg.onnx_model_path = Some(final_path.display().to_string());
    }
    let _ = state.save_config();
    state.bump_model_revision();

    let status = {
        let mut st = state.ai_model_status.write();
        st.state = "ready".to_string();
        st.downloaded_bytes = downloaded;
        st.total_bytes = downloaded;
        st.file_size_bytes = Some(downloaded);
        st.progress_percent = 100.0;
        st.error = None;
        st.clone()
    };
    let _ = app_handle.emit("lumaflow://ai-model-progress", &status);
    info!(
        "Downloaded local AI model ({} bytes) to {}",
        downloaded,
        final_path.display()
    );
    Ok(status)
}

fn mark_download_error(state: &Arc<AppState>, app_handle: &AppHandle, msg: &str) {
    warn!("AI model download failed: {msg}");
    let mut st = state.ai_model_status.write();
    st.state = "error".to_string();
    st.error = Some(msg.to_string());
    let _ = app_handle.emit("lumaflow://ai-model-progress", &*st);
}

pub fn delete_ai_model(state: &Arc<AppState>, app_handle: &AppHandle) -> Result<AiModelStatus, String> {
    let model_path = state.default_model_path();
    if model_path.exists() {
        std::fs::remove_file(&model_path)
            .map_err(|e| format!("Nepodařilo se smazat lokální model: {e}"))?;
    }
    {
        let mut cfg = state.config.write();
        cfg.onnx_model_path = None;
    }
    let _ = state.save_config();
    state.bump_model_revision();

    let fresh = AppState::probe_model_status(&state.models_dir(), &model_path, "heuristic");
    *state.ai_model_status.write() = fresh.clone();
    let _ = app_handle.emit("lumaflow://ai-model-progress", &fresh);
    Ok(fresh)
}

pub fn open_models_folder(state: &Arc<AppState>) -> Result<String, String> {
    let dir = state.models_dir();
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Nepodařilo se vytvořit složku models: {e}"))?;

    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(&dir)
            .spawn()
            .map_err(|e| format!("Nepodařilo se otevřít Průzkumníka: {e}"))?;
    }

    Ok(dir.display().to_string())
}
