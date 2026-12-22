use crate::color::{enrich_palette_smart, palette_avg_saturation, palette_hue_spread};
use crate::reccobeats;
use crate::state::{
    AiModelStatus, AppState, AudioTelemetry, EffectStyle, MoodKind, MoodState, ReccoBeatsStatus,
    RgbColor, SongPhase, TrackMoodHint, DEFAULT_AI_MODEL_URL,
};
use crate::track_profile::{self, LearningRecorder, LearningSample, TrackProfile};
use std::collections::VecDeque;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tokio::io::AsyncWriteExt;
use tracing::{debug, info, warn};

/// Fast AI Light Director tick (250ms) for low-latency SongPhase (Drop / BuildUp / Breakdown) detection.
const DIRECTOR_TICK_INTERVAL: Duration = Duration::from_millis(250);
/// Mood inference (ONNX / heuristic) runs every 4 director ticks = exact 1.0 s interval.
const MOOD_CLASSIFY_EVERY_TICKS: u8 = 4;
/// Sliding audio feature window (~3.5 s) fed into each 1.0 s inference call.
const SLIDING_FEATURE_WINDOW: Duration = Duration::from_millis(3500);
const BEAT_WINDOW: Duration = Duration::from_secs(8);
/// Require 2 consecutive matching 1.0 s predictions (~2 s) before switching active mood mid-track.
const HYSTERESIS_REQUIRED_TICKS: u8 = 2;

/// Structured output from a single mood inference pass (ONNX or heuristic fallback).
#[derive(Debug, Clone)]
pub struct ClassificationOutput {
    pub mood: MoodKind,
    pub confidence: f32,
    pub source: &'static str,
    pub elapsed: Duration,
    pub class_probs: Vec<(MoodKind, f32)>,
}

impl ClassificationOutput {
    /// Formats top raw class probabilities compactly for structured logging.
    pub fn format_top_probs(&self, limit: usize) -> String {
        let mut sorted = self.class_probs.clone();
        sorted.sort_by(|a, b| b.1.total_cmp(&a.1));
        sorted
            .into_iter()
            .take(limit)
            .map(|(m, p)| format!("{m:?}:{:.2}", p))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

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

    pub fn classify(&mut self, features: AcousticFeatureVector) -> ClassificationOutput {
        let started = Instant::now();
        #[cfg(feature = "onnx")]
        if let Some(session) = self.onnx_session.as_mut() {
            match Self::infer_onnx(session, features) {
                Ok((mood, confidence, class_probs)) => {
                    return ClassificationOutput {
                        mood,
                        confidence,
                        source: "onnx",
                        elapsed: started.elapsed(),
                        class_probs,
                    };
                }
                Err(err) => {
                    debug!("ONNX inference step fallback to heuristic: {err}");
                }
            }
        }
        let (mood, confidence, class_probs) = Self::classify_heuristic(features);
        ClassificationOutput {
            mood,
            confidence,
            source: "heuristic",
            elapsed: started.elapsed(),
            class_probs,
        }
    }

    #[cfg(feature = "onnx")]
    fn infer_onnx(
        session: &mut ort::session::Session,
        features: AcousticFeatureVector,
    ) -> Result<(MoodKind, f32, Vec<(MoodKind, f32)>), String> {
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

        let idx_to_mood = |idx: usize| match idx {
            0 => MoodKind::Chill,
            1 => MoodKind::Wild,
            2 => MoodKind::Party,
            3 => MoodKind::Euphoric,
            4 => MoodKind::Dark,
            5 => MoodKind::Energetic,
            6 => MoodKind::Aggressive,
            _ => MoodKind::Focus,
        };

        let class_probs: Vec<(MoodKind, f32)> = probs
            .iter()
            .enumerate()
            .map(|(i, &p)| (idx_to_mood(i), p.clamp(0.0, 1.0)))
            .collect();

        let (best_idx, &best_prob) = probs
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .unwrap_or((0, &0.5));
        Ok((idx_to_mood(best_idx), best_prob.clamp(0.0, 1.0), class_probs))
    }

    /// Enhanced deterministic acoustic classifier spanning Chill, Focus, Dark,
    /// Euphoric, Energetic, Wild, and Aggressive.
    pub fn classify_heuristic(f: AcousticFeatureVector) -> (MoodKind, f32, Vec<(MoodKind, f32)>) {
        if f.rms_mean < 0.025 {
            return (
                MoodKind::Focus,
                0.86,
                vec![(MoodKind::Focus, 0.86), (MoodKind::Chill, 0.14)],
            );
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

        let max_s = candidates
            .iter()
            .map(|(_, s)| *s)
            .fold(f32::NEG_INFINITY, f32::max);
        let exps: Vec<(MoodKind, f32)> = candidates
            .iter()
            .map(|&(m, s)| (m, ((s - max_s) * 4.0).exp()))
            .collect();
        let sum_e: f32 = exps.iter().map(|(_, e)| *e).sum::<f32>().max(1e-6);
        let class_probs: Vec<(MoodKind, f32)> =
            exps.into_iter().map(|(m, e)| (m, e / sum_e)).collect();

        let mut sorted = candidates;
        sorted.sort_by(|a, b| b.1.total_cmp(&a.1));

        let best = sorted[0];
        let runner_up = sorted[1];
        let margin = (best.1 - runner_up.1).clamp(0.0, 0.5);
        let confidence = (0.56 + margin * 0.85).clamp(0.54, 0.98);
        (best.0, confidence, class_probs)
    }
}

#[derive(Debug, Clone, Copy)]
struct FeatureSample {
    at: Instant,
    sub_bass: f32,
    bass: f32,
    mid: f32,
    high: f32,
    rms: f32,
    centroid_hz: f32,
}

/// Sliding-window acoustic feature buffer (~3.5 s) sampled every 1.0 s for snappy,
/// non-choppy ONNX / heuristic mood inference.
struct WindowAccumulator {
    samples: VecDeque<FeatureSample>,
    beat_times: VecDeque<Instant>,
}

impl WindowAccumulator {
    fn new() -> Self {
        Self {
            samples: VecDeque::with_capacity(256),
            beat_times: VecDeque::with_capacity(64),
        }
    }

    /// Flushes all buffered audio samples & beat timestamps (called on SMTC track change).
    fn reset(&mut self) {
        self.samples.clear();
        self.beat_times.clear();
    }

    fn evict_stale(&mut self, now: Instant) {
        while let Some(front) = self.samples.front() {
            if now.duration_since(front.at) > SLIDING_FEATURE_WINDOW {
                self.samples.pop_front();
            } else {
                break;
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

    fn push(&mut self, frame: &AudioTelemetry, now: Instant) {
        self.samples.push_back(FeatureSample {
            at: now,
            sub_bass: frame.bands[0],
            bass: (frame.bands[0] + frame.bands[1]) * 0.5,
            mid: frame.bands[2],
            high: frame.bands[3],
            rms: frame.rms,
            centroid_hz: frame.spectral_centroid_hz,
        });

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

        self.evict_stale(now);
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

    /// Computes features over the active ~3.5 s sliding window WITHOUT discarding recent context.
    fn extract_sliding(&mut self, now: Instant) -> (AcousticFeatureVector, f32, f32, f32) {
        self.evict_stale(now);
        let n = self.samples.len().max(1) as f32;

        let mut sub_bass_sum = 0.0f32;
        let mut bass_sum = 0.0f32;
        let mut mid_sum = 0.0f32;
        let mut high_sum = 0.0f32;
        let mut rms_sum = 0.0f32;
        let mut centroid_sum = 0.0f32;

        for s in &self.samples {
            sub_bass_sum += s.sub_bass;
            bass_sum += s.bass;
            mid_sum += s.mid;
            high_sum += s.high;
            rms_sum += s.rms;
            centroid_sum += s.centroid_hz;
        }

        let sub_bass_mean = (sub_bass_sum / n).clamp(0.0, 1.0);
        let mid_mean = (mid_sum / n).clamp(0.0, 1.0);
        let high_mean = (high_sum / n).clamp(0.0, 1.0);
        let rms_mean = (rms_sum / n).clamp(0.0, 1.0);
        let centroid_hz = centroid_sum / n;

        let bass_mean = if self.samples.is_empty() {
            0.0
        } else {
            bass_sum / n
        };
        let bass_var = if self.samples.is_empty() {
            0.0
        } else {
            self.samples
                .iter()
                .map(|s| (s.bass - bass_mean).powi(2))
                .sum::<f32>()
                / n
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

/// Lightweight mood hysteresis controller:
/// - Mid-track: requires `HYSTERESIS_REQUIRED_TICKS` (2 consecutive 1.0 s predictions = ~2 s)
///   before switching active mood, filtering out one-off noise spikes.
/// - On track change (`reset_for_track`): clears pending history & cooldown so the very first
///   evaluation of the new song activates immediately.
struct MoodStabilizer {
    active_mood: MoodKind,
    pending_mood: Option<MoodKind>,
    pending_streak: u8,
    awaiting_first_eval: bool,
}

impl MoodStabilizer {
    fn new(initial: MoodKind) -> Self {
        Self {
            active_mood: initial,
            pending_mood: None,
            pending_streak: 0,
            awaiting_first_eval: true,
        }
    }

    fn reset_for_track(&mut self) {
        self.pending_mood = None;
        self.pending_streak = 0;
        self.awaiting_first_eval = true;
    }

    fn update(&mut self, raw_mood: MoodKind) -> (MoodKind, bool) {
        let prev = self.active_mood;
        if self.awaiting_first_eval {
            self.active_mood = raw_mood;
            self.pending_mood = None;
            self.pending_streak = 0;
            self.awaiting_first_eval = false;
            return (self.active_mood, self.active_mood != prev);
        }

        if raw_mood == self.active_mood {
            self.pending_mood = None;
            self.pending_streak = 0;
        } else if self.pending_mood == Some(raw_mood) {
            self.pending_streak += 1;
            if self.pending_streak >= HYSTERESIS_REQUIRED_TICKS {
                self.active_mood = raw_mood;
                self.pending_mood = None;
                self.pending_streak = 0;
            }
        } else {
            self.pending_mood = Some(raw_mood);
            self.pending_streak = 1;
        }

        (self.active_mood, self.active_mood != prev)
    }
}

/// Calibrated multi-window song structure state machine (`SongPhaseDirector`):
/// - Short EMA window (`SHORT_WINDOW_TAU = 0.75 s`): instant musical energy, sub-bass/bass (20–150 Hz),
///   mid/high (200 Hz–8 kHz), spectral brightness (centroid), and positive spectral flux.
/// - Medium pre-drop EMA window (`PRE_DROP_WINDOW_TAU = 3.0 s`): 2–4 s reference window for catching
///   bass/sub-bass impact jumps even on loudness-war compressed tracks.
/// - Long context EMA window (`LONG_WINDOW_TAU = 12.5 s`): track-level baseline for relative ratios.
/// - Beat/onset density windows: recent `2.5 s` vs. baseline `6.5 s` (beats/sec) for Drop impact & BuildUp tightening.
/// - SMTC timeline anchor (`position` / `duration`): `Intro` only at track start (`< 15%` or `< 20 s`, never re-entered),
///   `Outro` only at track end (`> 85%`) with falling/low energy.
/// - Cooldown `MIN_PHASE_DWELL_SECS = 4.5 s` with immediate `Drop` interrupt from `BuildUp`/`Breakdown`,
///   plus `Breakdown` ↔ `Verse` deadband (RMS `< 0.68x` / `> 0.80x` and bass dropout `< 0.58x` / `> 0.76x`).
const SHORT_WINDOW_TAU: f32 = 0.75;
const PRE_DROP_WINDOW_TAU: f32 = 3.0;
const LONG_WINDOW_TAU: f32 = 12.5;
const SLOPE_WINDOW_SECS: f32 = 2.8;
const BEAT_DENSITY_SHORT_SECS: f32 = 2.5;
const BEAT_DENSITY_LONG_SECS: f32 = 6.5;
const MIN_PHASE_DWELL_SECS: f32 = 4.5;

/// Log-spaced spectrum bin bounds for 200 Hz–8 kHz inside AudioTelemetry::spectrum (64 bins, 24 Hz..16 kHz).
const MID_HIGH_BIN_START: usize = 21;
const MID_HIGH_BIN_END: usize = 57;

struct SongPhaseDirector {
    // Short-window (~0.75 s) moving averages
    short_rms: f32,
    short_sub_bass: f32,
    short_bass: f32,
    short_mid_high: f32,
    short_flux: f32,
    short_centroid: f32,

    // Medium pre-drop (~3.0 s) moving average for 2–4 s impact jump detection
    mid_bass: f32,
    mid_sub_bass: f32,

    // Long-window (~12.5 s) moving averages (track-level context)
    long_rms: f32,
    long_sub_bass: f32,
    long_bass: f32,
    long_mid_high: f32,
    long_flux: f32,
    long_centroid: f32,

    // Previous frame spectrum/band snapshot for positive spectral flux
    prev_mid_high_bins: Vec<f32>,
    prev_mid_high_scalar: f32,
    last_ingest_at: Option<Instant>,
    windows_seeded: bool,
    active_audio_secs: f32,

    // Recent beat/onset timestamps (last ~6.5 s) for rhythmic density & BuildUp tightening
    beat_times: VecDeque<Instant>,

    // Rolling ~2.8 s histories for linear slope estimation (BuildUp & Outro trend)
    mid_high_history: VecDeque<(Instant, f32)>,
    centroid_history: VecDeque<(Instant, f32)>,
    rms_history: VecDeque<(Instant, f32)>,

    // State machine & hysteresis/cooldown tracking
    current_phase: SongPhase,
    pending_phase: Option<SongPhase>,
    pending_ticks: u8,
    phase_entered_at: Instant,
    track_started_at: Instant,
    last_track_sig: String,
    left_intro: bool,
}

impl SongPhaseDirector {
    fn new() -> Self {
        let now = Instant::now();
        Self {
            short_rms: 0.0,
            short_sub_bass: 0.0,
            short_bass: 0.0,
            short_mid_high: 0.0,
            short_flux: 0.0,
            short_centroid: 0.0,
            mid_bass: 0.0,
            mid_sub_bass: 0.0,
            long_rms: 0.0,
            long_sub_bass: 0.0,
            long_bass: 0.0,
            long_mid_high: 0.0,
            long_flux: 0.0,
            long_centroid: 0.0,
            prev_mid_high_bins: Vec::new(),
            prev_mid_high_scalar: 0.0,
            last_ingest_at: None,
            windows_seeded: false,
            active_audio_secs: 0.0,
            beat_times: VecDeque::with_capacity(64),
            mid_high_history: VecDeque::with_capacity(24),
            centroid_history: VecDeque::with_capacity(24),
            rms_history: VecDeque::with_capacity(24),
            current_phase: SongPhase::Verse,
            pending_phase: None,
            pending_ticks: 0,
            phase_entered_at: now,
            track_started_at: now,
            last_track_sig: String::new(),
            left_intro: false,
        }
    }

    fn reset_for_new_track(&mut self, track_sig: &str, now: Instant, allow_intro: bool) {
        self.short_rms = 0.0;
        self.short_sub_bass = 0.0;
        self.short_bass = 0.0;
        self.short_mid_high = 0.0;
        self.short_flux = 0.0;
        self.short_centroid = 0.0;
        self.mid_bass = 0.0;
        self.mid_sub_bass = 0.0;
        self.long_rms = 0.0;
        self.long_sub_bass = 0.0;
        self.long_bass = 0.0;
        self.long_mid_high = 0.0;
        self.long_flux = 0.0;
        self.long_centroid = 0.0;
        self.prev_mid_high_bins.clear();
        self.prev_mid_high_scalar = 0.0;
        self.last_ingest_at = None;
        self.windows_seeded = false;
        self.active_audio_secs = 0.0;
        self.beat_times.clear();
        self.mid_high_history.clear();
        self.centroid_history.clear();
        self.rms_history.clear();
        self.last_track_sig = track_sig.to_string();
        self.track_started_at = now;
        self.phase_entered_at = now;
        self.pending_phase = None;
        self.pending_ticks = 0;
        self.left_intro = !allow_intro;
        self.current_phase = if allow_intro {
            SongPhase::Intro
        } else {
            SongPhase::Verse
        };
    }

    fn ingest(&mut self, frame: &AudioTelemetry, now: Instant) {
        let dt = self
            .last_ingest_at
            .map(|prev| now.duration_since(prev).as_secs_f32().clamp(0.004, 0.15))
            .unwrap_or(1.0 / 60.0);
        self.last_ingest_at = Some(now);

        // Sub-bass (20–60 Hz) & combined sub-bass + bass (20–150 Hz)
        let inst_sub_bass = frame.bands[0].clamp(0.0, 1.0);
        let inst_bass = (frame.bands[0] * 0.56 + frame.bands[1] * 0.44).clamp(0.0, 1.0);
        let inst_rms = frame.rms.clamp(0.0, 1.0);
        let inst_centroid = frame.spectral_centroid_hz.clamp(0.0, 16_000.0);

        // Mid/High (200 Hz–8 kHz) energy + positive frame-to-frame spectral flux
        let (inst_mid_high, inst_flux) = if frame.spectrum.len() > MID_HIGH_BIN_END {
            let slice = &frame.spectrum[MID_HIGH_BIN_START..=MID_HIGH_BIN_END];
            let mean = slice.iter().sum::<f32>() / slice.len() as f32;
            let flux = if self.prev_mid_high_bins.len() == slice.len() {
                let pos_diff: f32 = slice
                    .iter()
                    .zip(self.prev_mid_high_bins.iter())
                    .map(|(&curr, &prev)| (curr - prev).max(0.0))
                    .sum();
                pos_diff / slice.len() as f32
            } else {
                0.0
            };
            self.prev_mid_high_bins.clear();
            self.prev_mid_high_bins.extend_from_slice(slice);
            (mean.clamp(0.0, 1.0), flux)
        } else {
            let mh = (frame.bands[2] * 0.62 + frame.bands[3] * 0.38).clamp(0.0, 1.0);
            let flux = (mh - self.prev_mid_high_scalar).max(0.0);
            self.prev_mid_high_scalar = mh;
            (mh, flux)
        };

        // Record beat/onset timestamps (min 140ms spacing to support double-time / snare roll builds)
        let is_active_audio = !frame.is_silent && frame.raw_rms >= 0.0045;
        if is_active_audio && frame.beat {
            let can_record = self
                .beat_times
                .back()
                .map(|last| now.duration_since(*last) >= Duration::from_millis(140))
                .unwrap_or(true);
            if can_record {
                self.beat_times.push_back(now);
            }
        }
        let max_beat_age = Duration::from_secs_f32(BEAT_DENSITY_LONG_SECS);
        while let Some(&front) = self.beat_times.front() {
            if now.duration_since(front) > max_beat_age {
                self.beat_times.pop_front();
            } else {
                break;
            }
        }

        if is_active_audio {
            self.active_audio_secs = (self.active_audio_secs + dt).min(3600.0);
        }

        // Seed all windows cleanly on first active audio frame after track reset
        if !self.windows_seeded {
            if is_active_audio {
                self.short_rms = inst_rms;
                self.short_sub_bass = inst_sub_bass;
                self.short_bass = inst_bass;
                self.short_mid_high = inst_mid_high;
                self.short_flux = inst_flux;
                self.short_centroid = inst_centroid;
                self.mid_bass = inst_bass;
                self.mid_sub_bass = inst_sub_bass;
                self.long_rms = inst_rms;
                self.long_sub_bass = inst_sub_bass;
                self.long_bass = inst_bass;
                self.long_mid_high = inst_mid_high;
                self.long_flux = inst_flux.max(0.003);
                self.long_centroid = inst_centroid.max(200.0);
                self.windows_seeded = true;
            }
            return;
        }

        let short_alpha = (1.0 - (-dt / SHORT_WINDOW_TAU).exp()).clamp(0.005, 0.45);
        let mid_tau = self.active_audio_secs.clamp(1.0, PRE_DROP_WINDOW_TAU);
        let mid_alpha = (1.0 - (-dt / mid_tau).exp()).clamp(0.002, 0.25);
        let effective_long_tau = self.active_audio_secs.clamp(1.5, LONG_WINDOW_TAU);
        let long_alpha = (1.0 - (-dt / effective_long_tau).exp()).clamp(0.0005, 0.20);

        self.short_rms += (inst_rms - self.short_rms) * short_alpha;
        self.short_sub_bass += (inst_sub_bass - self.short_sub_bass) * short_alpha;
        self.short_bass += (inst_bass - self.short_bass) * short_alpha;
        self.short_mid_high += (inst_mid_high - self.short_mid_high) * short_alpha;
        self.short_flux += (inst_flux - self.short_flux) * short_alpha;
        self.short_centroid += (inst_centroid - self.short_centroid) * short_alpha;

        if is_active_audio {
            self.mid_bass += (inst_bass - self.mid_bass) * mid_alpha;
            self.mid_sub_bass += (inst_sub_bass - self.mid_sub_bass) * mid_alpha;

            self.long_rms += (inst_rms - self.long_rms) * long_alpha;
            self.long_sub_bass += (inst_sub_bass - self.long_sub_bass) * long_alpha;
            self.long_bass += (inst_bass - self.long_bass) * long_alpha;
            self.long_mid_high += (inst_mid_high - self.long_mid_high) * long_alpha;
            self.long_flux += (inst_flux - self.long_flux) * long_alpha;
            self.long_centroid += (inst_centroid - self.long_centroid) * long_alpha;
        }
    }

    /// Computes recent (`2.5 s`) and baseline (`6.5 s`) beat/onset density in beats per second.
    fn beat_densities(&mut self, now: Instant) -> (f32, f32) {
        let long_win = Duration::from_secs_f32(BEAT_DENSITY_LONG_SECS);
        while let Some(&front) = self.beat_times.front() {
            if now.duration_since(front) > long_win {
                self.beat_times.pop_front();
            } else {
                break;
            }
        }
        let short_win = Duration::from_secs_f32(BEAT_DENSITY_SHORT_SECS);
        let recent_count = self
            .beat_times
            .iter()
            .filter(|&&ts| now.duration_since(ts) <= short_win)
            .count();
        let short_density = recent_count as f32 / BEAT_DENSITY_SHORT_SECS;
        let long_span = self.active_audio_secs.clamp(BEAT_DENSITY_SHORT_SECS, BEAT_DENSITY_LONG_SECS);
        let long_density = self.beat_times.len() as f32 / long_span;
        (short_density, long_density)
    }

    /// Computes ordinary least-squares linear slope (units per second) over a rolling history.
    fn compute_slope(history: &VecDeque<(Instant, f32)>) -> f32 {
        if history.len() < 4 {
            return 0.0;
        }
        let t0 = history.front().unwrap().0;
        let span = history
            .back()
            .unwrap()
            .0
            .duration_since(t0)
            .as_secs_f32();
        if span < 0.9 {
            return 0.0;
        }

        let n = history.len() as f32;
        let mut sum_x = 0.0f32;
        let mut sum_y = 0.0f32;
        for &(ts, val) in history {
            sum_x += ts.duration_since(t0).as_secs_f32();
            sum_y += val;
        }
        let mean_x = sum_x / n;
        let mean_y = sum_y / n;

        let mut num = 0.0f32;
        let mut den = 0.0f32;
        for &(ts, val) in history {
            let dx = ts.duration_since(t0).as_secs_f32() - mean_x;
            num += dx * (val - mean_y);
            den += dx * dx;
        }
        if den <= 1e-6 {
            0.0
        } else {
            num / den
        }
    }

    fn format_track_pos(timeline: Option<(f64, f64, f64)>) -> String {
        match timeline {
            Some((pos, dur, progress)) => {
                format!("{pos:.1}s/{dur:.1}s({:.0}%)", progress * 100.0)
            }
            None => "n/a".to_string(),
        }
    }

    /// Evaluates current `SongPhase` every 250ms using calibrated multi-window ratios,
    /// sub-bass/bass impact + beat density, SMTC timeline anchor, and `info!` transition logging.
    #[allow(clippy::too_many_arguments)]
    fn evaluate(
        &mut self,
        latest_audio: &AudioTelemetry,
        track_sig: &str,
        is_playing: bool,
        has_session: bool,
        position_secs: Option<f64>,
        duration_secs: Option<f64>,
        now: Instant,
    ) -> (SongPhase, f32, bool) {
        let prev_phase = self.current_phase;

        let timeline = position_secs
            .zip(duration_secs)
            .filter(|&(_, dur)| dur > 1.0)
            .map(|(pos, dur)| {
                let p = pos.clamp(0.0, dur);
                let progress = (p / dur).clamp(0.0, 1.0);
                (p, dur, progress)
            });

        // Anchor Intro/Outro strictly to SMTC track progress when timeline is available
        let (allow_intro, allow_outro) = match timeline {
            Some((pos, _dur, progress)) => (progress < 0.15 || pos < 20.0, progress > 0.85),
            None => {
                let track_age = now.duration_since(self.track_started_at).as_secs_f64();
                let is_quiet_tail = latest_audio.is_silent
                    || (self.active_audio_secs > 25.0 && self.short_rms < self.long_rms * 0.65);
                (track_age < 20.0, is_quiet_tail)
            }
        };

        // Reset all windows, histories & phase state immediately when Spotify changes track
        if !track_sig.is_empty() && track_sig != "|" && track_sig != self.last_track_sig {
            self.reset_for_new_track(track_sig, now, allow_intro);
            let changed = self.current_phase != prev_phase;
            if changed {
                info!(
                    "phase={:?} -> {:?} | short_e={:.3} long_e={:.3} bass_ratio=1.00 beat_density=0.00 track_pos={} (track reset)",
                    prev_phase,
                    self.current_phase,
                    self.short_rms,
                    self.long_rms,
                    Self::format_track_pos(timeline),
                );
            }
            let intensity = if self.current_phase == SongPhase::Intro {
                0.35
            } else {
                0.55
            };
            return (self.current_phase, intensity, changed);
        }

        // Update 2.8 s rolling histories for linear slope computation
        let slope_window = Duration::from_secs_f32(SLOPE_WINDOW_SECS);
        let push_history = |hist: &mut VecDeque<(Instant, f32)>, val: f32| {
            hist.push_back((now, val));
            while let Some(&(ts, _)) = hist.front() {
                if now.duration_since(ts) > slope_window {
                    hist.pop_front();
                } else {
                    break;
                }
            }
        };
        push_history(&mut self.mid_high_history, self.short_mid_high);
        push_history(&mut self.centroid_history, self.short_centroid);
        push_history(&mut self.rms_history, self.short_rms);

        let mid_high_slope = Self::compute_slope(&self.mid_high_history);
        let centroid_slope = Self::compute_slope(&self.centroid_history);
        let rms_slope = Self::compute_slope(&self.rms_history);
        let (beat_density, long_beat_density) = self.beat_densities(now);

        let is_paused = has_session && !is_playing && latest_audio.raw_rms < 0.014;
        let is_silent = latest_audio.is_silent || latest_audio.raw_rms < 0.0045;

        let base_rms = self.long_rms.max(0.04);
        let base_bass = self.long_bass.max(0.025);
        let base_sub = self.long_sub_bass.max(0.02);
        let base_mid_bass = self.mid_bass.max(0.025);
        let base_flux = self.long_flux.max(0.003);
        let base_centroid = self.long_centroid.max(250.0);

        let rms_ratio = self.short_rms / base_rms;
        let bass_ratio = self.short_bass / base_bass;
        let sub_bass_ratio = self.short_sub_bass / base_sub;
        // Sub-bass/bass surge relative to the preceding ~3.0 s window (catches compressed Drops!)
        let bass_jump_3s = self.short_bass / base_mid_bass;
        let flux_above_avg = self.short_flux > base_flux * 1.04;
        let brightness_ratio = self.short_centroid / base_centroid;

        // Rhythmic tightening: snare rolls / double-time beats accelerating above recent baseline
        let rhythmic_tightening =
            beat_density >= 1.2 && beat_density > long_beat_density * 1.18;

        // 1. DROP: sub-bass/bass (20–150 Hz) surge + beat/onset density vs preceding ~2–4 s
        //    Works both for dynamic music AND loudness-war compressed tracks where RMS barely moves!
        let strong_bass_impact = self.short_bass > 0.16
            && (bass_ratio > 1.28 || (bass_jump_3s > 1.24 && sub_bass_ratio > 1.22));
        let drop_from_compressed_or_dynamic = strong_bass_impact
            && (rms_ratio > 1.03 || beat_density >= 1.2 || bass_jump_3s > 1.28);
        let drop_after_tension = matches!(self.current_phase, SongPhase::BuildUp | SongPhase::Breakdown)
            && self.short_bass > 0.16
            && (bass_ratio > 1.22 || bass_jump_3s > 1.30)
            && (beat_density >= 1.0 || sub_bass_ratio > 1.25);

        let is_drop_condition = !is_silent
            && !is_paused
            && self.windows_seeded
            && self.short_rms > 0.08
            && (drop_from_compressed_or_dynamic || drop_after_tension);

        // 2. BUILD UP: gradual energy / spectral brightness rise + rhythmic tightening or elevated flux,
        //    while bass hasn't exploded yet (<= 1.15x).
        let rising_brightness_or_energy = mid_high_slope > 0.006
            || centroid_slope > 35.0
            || (rms_slope > 0.008 && brightness_ratio > 1.05);
        let buildup_tension = flux_above_avg
            || rhythmic_tightening
            || (self.short_mid_high > self.long_mid_high * 1.08 && brightness_ratio > 1.06);

        let is_buildup_condition = !is_silent
            && !is_paused
            && self.windows_seeded
            && self.short_rms > 0.06
            && bass_ratio <= 1.15
            && rising_brightness_or_energy
            && buildup_tension;

        // 3. OUTRO: strictly anchored to track end (progress > 85%) with falling or subdued energy
        let is_outro_condition = allow_outro
            && (is_silent
                || is_paused
                || rms_slope < -0.004
                || self.short_rms < self.long_rms * 0.96
                || bass_ratio < 0.72);

        // 4. BREAKDOWN: distinct bass/sub-bass dropout (even during loud vocal/synth passages!)
        //    OR overall energy dip, with deadband to prevent Breakdown <-> Verse flicker,
        //    and NEVER falling back into Intro.
        let has_bass_context = self.long_bass > 0.10;
        let is_breakdown_condition = if allow_outro || (allow_intro && !self.left_intro) {
            false
        } else if self.current_phase == SongPhase::Breakdown {
            let rms_still_low = rms_ratio <= 0.80;
            let bass_still_out = has_bass_context && bass_ratio <= 0.76;
            is_silent || is_paused || rms_still_low || bass_still_out
        } else {
            let rms_dip = self.long_rms > 0.08 && rms_ratio < 0.68;
            let bass_dropout = has_bass_context && bass_ratio < 0.58;
            self.windows_seeded && (is_silent || is_paused || rms_dip || bass_dropout)
        };

        // Allow natural progression Intro -> Verse once full groove establishes before 20 s
        let phase_age = now.duration_since(self.phase_entered_at).as_secs_f32();
        let groove_established = self.windows_seeded
            && phase_age >= MIN_PHASE_DWELL_SECS
            && self.short_bass >= 0.20
            && (beat_density >= 1.1 || (rms_ratio >= 0.94 && self.short_rms >= 0.28));

        let stay_in_intro = allow_intro
            && !self.left_intro
            && !groove_established
            && !is_silent
            && !is_paused;

        // Determine target phase candidate strictly respecting SMTC anchor rules
        let candidate = if is_outro_condition {
            SongPhase::Outro
        } else if is_drop_condition {
            SongPhase::Drop
        } else if is_buildup_condition {
            SongPhase::BuildUp
        } else if stay_in_intro {
            SongPhase::Intro
        } else if is_breakdown_condition {
            SongPhase::Breakdown
        } else {
            SongPhase::Verse
        };

        // Single cooldown-bypass exception: explosive Drop after BuildUp or Breakdown
        // Works on compressed tracks via either long-term bass_ratio > 1.35 or 3s bass_jump > 1.38
        let immediate_drop_interrupt = candidate == SongPhase::Drop
            && matches!(self.current_phase, SongPhase::BuildUp | SongPhase::Breakdown)
            && self.short_bass > 0.16
            && (bass_ratio > 1.35 || bass_jump_3s > 1.38);

        // Also allow immediate exit if SMTC seeked out of an anchored-only Intro/Outro zone
        let anchored_zone_invalid = (self.current_phase == SongPhase::Intro && !allow_intro)
            || (self.current_phase == SongPhase::Outro && !allow_outro);

        if candidate == self.current_phase {
            self.pending_phase = None;
            self.pending_ticks = 0;
        } else if immediate_drop_interrupt || anchored_zone_invalid {
            if self.current_phase == SongPhase::Intro && candidate != SongPhase::Intro {
                self.left_intro = true;
            }
            self.current_phase = candidate;
            self.phase_entered_at = now;
            self.pending_phase = None;
            self.pending_ticks = 0;
        } else if phase_age >= MIN_PHASE_DWELL_SECS {
            let required_ticks = match candidate {
                SongPhase::Drop => 1,
                SongPhase::Outro => 2,
                _ => 2,
            };
            if self.pending_phase == Some(candidate) {
                self.pending_ticks += 1;
            } else {
                self.pending_phase = Some(candidate);
                self.pending_ticks = 1;
            }
            if self.pending_ticks >= required_ticks {
                if self.current_phase == SongPhase::Intro && candidate != SongPhase::Intro {
                    self.left_intro = true;
                }
                self.current_phase = candidate;
                self.phase_entered_at = now;
                self.pending_phase = None;
                self.pending_ticks = 0;
            }
        } else {
            // Within 4.5 s cooldown window -> hold current stable phase
            self.pending_phase = None;
            self.pending_ticks = 0;
        }

        let phase_changed = self.current_phase != prev_phase;
        if phase_changed {
            info!(
                "phase={:?} -> {:?} | short_e={:.3} long_e={:.3} bass_ratio={:.2} beat_density={:.2} track_pos={}",
                prev_phase,
                self.current_phase,
                self.short_rms,
                self.long_rms,
                bass_ratio,
                beat_density,
                Self::format_track_pos(timeline),
            );
        }

        let intensity = match self.current_phase {
            SongPhase::Drop => {
                (0.85 + (bass_ratio.max(bass_jump_3s) - 1.25).clamp(0.0, 0.6) * 0.25)
                    .clamp(0.85, 1.0)
            }
            SongPhase::BuildUp => (0.58 + (mid_high_slope * 8.0).clamp(0.0, 0.35)).clamp(0.55, 0.95),
            SongPhase::Verse => (0.45 + self.short_rms * 0.45).clamp(0.40, 0.85),
            SongPhase::Breakdown => 0.30,
            SongPhase::Intro => 0.35,
            SongPhase::Outro => 0.15,
        };

        (self.current_phase, intensity, phase_changed)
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
/// a mood pill, when Spotify switches tracks, or when ReccoBeats resolves a track's mood)
/// without waiting for the next AI window.
pub fn refresh_mood_palette_now(state: &Arc<AppState>, app_handle: &AppHandle) {
    let (mood_override, palette_only) = {
        let cfg = state.config.read();
        (cfg.mood_override, cfg.palette_only)
    };
    let (track_sig, album_palette) = {
        let m = state.media.read();
        (
            format!("{}|{}", m.title, m.artist),
            m.dominant_palette.clone(),
        )
    };
    let matching_hint = state
        .track_mood_hint
        .read()
        .clone()
        .filter(|h| !track_sig.is_empty() && h.track_sig == track_sig);
    let current = state.mood.read().clone();

    let (effective_mood, engine_source, confidence, estimated_bpm) =
        if let Some(override_mood) = mood_override {
            (
                override_mood,
                current.engine_source.clone(),
                1.0,
                current.estimated_bpm,
            )
        } else if let Some(hint) = matching_hint {
            let bpm = if current.estimated_bpm > 0.0 {
                current.estimated_bpm
            } else if hint.features.tempo > 0.0 {
                hint.features.tempo
            } else {
                0.0
            };
            (hint.mood, "reccobeats".to_string(), 0.94, bpm)
        } else {
            (
                current.mood,
                current.engine_source.clone(),
                current.confidence,
                current.estimated_bpm,
            )
        };

    let palette = harmonize_palette(effective_mood, &album_palette, palette_only, estimated_bpm);
    let (transition_speed, effect_style) = mood_profile(effective_mood);
    let directed_effect = direct_effect_for(current.song_phase, effective_mood);

    let updated = MoodState {
        mood: effective_mood,
        directed_effect,
        confidence,
        estimated_bpm,
        palette,
        transition_speed,
        effect_style: effect_style.to_string(),
        engine_source,
        is_override: mood_override.is_some(),
        ..current
    };

    *state.mood.write() = updated.clone();
    let _ = app_handle.emit("lumaflow://mood-update", &updated);
}

fn publish_reccobeats_status(
    state: &Arc<AppState>,
    app_handle: &AppHandle,
    status: ReccoBeatsStatus,
) {
    *state.reccobeats_status.write() = status.clone();
    let _ = app_handle.emit("lumaflow://reccobeats-status", &status);
}

const SMTC_SEEK_THRESHOLD_MS: u64 = 2_000;

/// Stable monotonic track clock driven by `Instant::now()` (advances only while `is_playing`).
/// Uses Windows SMTC `position_ms` strictly as an anchor on:
/// - track start (initial seed),
/// - resume from pause (`!was_playing && is_playing`),
/// - real seeks (`|smtc_pos_ms - clock_pos_ms| > 2000 ms`).
/// During smooth playback, coarse/jittery SMTC position updates NEVER overwrite the clock.
struct TrackClock {
    pos_ms: Option<u64>,
    last_tick_at: Instant,
    was_playing: bool,
}

impl TrackClock {
    fn new(now: Instant) -> Self {
        Self {
            pos_ms: None,
            last_tick_at: now,
            was_playing: false,
        }
    }

    fn reset(&mut self, now: Instant) {
        self.pos_ms = None;
        self.last_tick_at = now;
        self.was_playing = false;
    }

    fn update(
        &mut self,
        smtc_pos_ms: Option<u64>,
        duration_ms: u64,
        is_playing: bool,
        now: Instant,
    ) -> Option<u64> {
        let dt_ms = now.duration_since(self.last_tick_at).as_millis() as u64;
        self.last_tick_at = now;

        let clamp_dur = |v: u64| if duration_ms > 0 { v.min(duration_ms) } else { v };

        let next = match self.pos_ms {
            None => smtc_pos_ms.map(clamp_dur),
            Some(mut cur) => {
                // Advance strictly by monotonic wall-clock delta only when playing
                if self.was_playing && is_playing {
                    cur = cur.saturating_add(dt_ms);
                }

                if let Some(smtc_raw) = smtc_pos_ms {
                    let smtc = clamp_dur(smtc_raw);
                    let resumed_from_pause = !self.was_playing && is_playing;
                    let real_seek = cur.abs_diff(smtc) > SMTC_SEEK_THRESHOLD_MS;
                    if resumed_from_pause || real_seek {
                        cur = smtc;
                    }
                }

                Some(clamp_dur(cur))
            }
        };

        self.pos_ms = next;
        self.was_playing = is_playing;
        next
    }
}

/// Zero-lag raw audio metric bucket collected between 4 Hz (250 ms) `LearningRecorder` ticks
/// so offline Drop boundary snapping sees exact instantaneous sub-bass/bass jumps without EMA lag.
#[derive(Default)]
struct RawLearningBucket {
    count: u32,
    rms_sum: f32,
    sub_bass_max: f32,
    bass_max: f32,
    mid_high_sum: f32,
    centroid_sum: f32,
}

impl RawLearningBucket {
    fn push(&mut self, frame: &AudioTelemetry) {
        self.count += 1;
        self.rms_sum += frame.rms.clamp(0.0, 1.0);
        self.sub_bass_max = self.sub_bass_max.max(frame.bands[0].clamp(0.0, 1.0));
        self.bass_max = self.bass_max.max(frame.bands[1].clamp(0.0, 1.0));
        let mh = if frame.spectrum.len() > MID_HIGH_BIN_END {
            let slice = &frame.spectrum[MID_HIGH_BIN_START..=MID_HIGH_BIN_END];
            slice.iter().sum::<f32>() / slice.len() as f32
        } else {
            frame.bands[2] * 0.62 + frame.bands[3] * 0.38
        };
        self.mid_high_sum += mh.clamp(0.0, 1.0);
        self.centroid_sum += frame.spectral_centroid_hz.clamp(0.0, 16_000.0);
    }

    fn take_sample(&mut self, pos_ms: u64, beat_density: f32, fallback: &AudioTelemetry) -> LearningSample {
        if self.count == 0 {
            return LearningSample {
                pos_ms,
                rms: fallback.rms.clamp(0.0, 1.0),
                sub_bass: fallback.bands[0].clamp(0.0, 1.0),
                bass: fallback.bands[1].clamp(0.0, 1.0),
                beat_density,
                mid_high: (fallback.bands[2] * 0.62 + fallback.bands[3] * 0.38).clamp(0.0, 1.0),
                centroid: fallback.spectral_centroid_hz.clamp(0.0, 16_000.0),
            };
        }
        let n = self.count as f32;
        let sample = LearningSample {
            pos_ms,
            rms: (self.rms_sum / n).clamp(0.0, 1.0),
            sub_bass: self.sub_bass_max,
            bass: self.bass_max,
            beat_density,
            mid_high: (self.mid_high_sum / n).clamp(0.0, 1.0),
            centroid: (self.centroid_sum / n).clamp(0.0, 16_000.0),
        };
        *self = Self::default();
        sample
    }

    fn clear(&mut self) {
        *self = Self::default();
    }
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

        let mut mood_stabilizer = MoodStabilizer::new(MoodKind::Chill);
        let mut last_mood_track_sig = String::new();
        let mut pending_recco_task: Option<tokio::task::JoinHandle<()>> = None;
        let mut director_tick_counter: u8 = 0;

        // Predictive `.luma` TrackProfile playback & retrospective LearningRecorder state
        let mut active_profile: Option<TrackProfile> = None;
        let mut learning_recorder: Option<LearningRecorder> = None;
        let mut profile_initialized_for_track = false;
        let mut last_predicted_phase: Option<SongPhase> = None;
        let mut last_learning_phase: Option<SongPhase> = None;
        let mut last_profile_mode = String::from("live");
        let mut track_clock = TrackClock::new(Instant::now());
        let mut raw_learning_bucket = RawLearningBucket::default();

        loop {
            tokio::select! {
                recv = rx.recv() => {
                    match recv {
                        Ok(frame) => {
                            let now = Instant::now();
                            acc.push(&frame, now);
                            director.ingest(&frame, now);
                            raw_learning_bucket.push(&frame);
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    }
                }
                _ = tick.tick() => {
                    let now = Instant::now();
                    let rev = state.current_model_revision();
                    if rev != last_model_rev {
                        last_model_rev = rev;
                        try_reload_model(&mut classifier, &state);
                    }

                    let latest_audio = state.latest_audio.read().clone();
                    let (
                        track_title,
                        track_artist,
                        track_app_id,
                        track_sig,
                        is_playing,
                        has_session,
                        position_secs,
                        duration_secs,
                        album_palette,
                    ) = {
                        let m = state.media.read();
                        (
                            m.title.clone(),
                            m.artist.clone(),
                            m.app_id.clone(),
                            format!("{}|{}", m.title, m.artist),
                            m.is_playing,
                            m.has_session,
                            m.position_secs,
                            m.duration_secs,
                            m.dominant_palette.clone(),
                        )
                    };

                    // On SMTC track change:
                    // 1) Finalize & persist any eligible completed LearningRecorder from the previous song
                    // 2) Cancel any pending debounced ReccoBeats HTTP lookup from a previous quick skip
                    // 3) Reset sliding feature buffer, mood history, hysteresis & profile playback state
                    // 4) Serve ReccoBeats cache hits instantaneously (0 ms); otherwise debounce 1.5 s
                    let track_changed = !track_sig.is_empty()
                        && track_sig != "|"
                        && track_sig != last_mood_track_sig;
                    if track_changed {
                        if let Some(rec) = learning_recorder.take() {
                            if let Some(learned) = rec.finalize() {
                                let seg_count = learned.segments.len();
                                let t_artist = learned.track.artist.clone();
                                let t_title = learned.track.title.clone();
                                match state.profile_store.upsert(learned) {
                                    Ok(key) => info!(
                                        "Saved learned .luma track profile '{t_artist} - {t_title}' ({seg_count} segments, key={key})"
                                    ),
                                    Err(err) => warn!("Failed saving learned .luma profile: {err}"),
                                }
                            }
                        }
                        active_profile = None;
                        profile_initialized_for_track = false;
                        last_predicted_phase = None;
                        last_learning_phase = None;
                        track_clock.reset(now);
                        raw_learning_bucket.clear();

                        if let Some(prev_task) = pending_recco_task.take() {
                            prev_task.abort();
                        }
                        last_mood_track_sig = track_sig.clone();
                        acc.reset();
                        mood_stabilizer.reset_for_track();
                        director_tick_counter = 0;
                        *state.track_mood_hint.write() = None;
                        debug!("SMTC track changed -> reset sliding mood window ({track_sig})");

                        if !track_title.trim().is_empty() && !track_artist.trim().is_empty() {
                            if let Some(cached_entry) =
                                reccobeats::lookup_cached(&track_artist, &track_title)
                            {
                                if let Some(recco) = cached_entry {
                                    *state.track_mood_hint.write() = Some(TrackMoodHint {
                                        track_sig: track_sig.clone(),
                                        mood: recco.mood,
                                        features: recco.features,
                                        matched_title: recco.matched_title,
                                        matched_artist: recco.matched_artist,
                                    });
                                    publish_reccobeats_status(
                                        &state,
                                        &app_handle,
                                        ReccoBeatsStatus {
                                            state: "cached".to_string(),
                                            retry_after_secs: 0,
                                            message: Some(
                                                "Mood source: ReccoBeats API (cached)".to_string(),
                                            ),
                                        },
                                    );
                                    refresh_mood_palette_now(&state, &app_handle);
                                } else if let Some(limit_st) =
                                    reccobeats::current_rate_limit_status()
                                {
                                    publish_reccobeats_status(&state, &app_handle, limit_st);
                                } else {
                                    publish_reccobeats_status(
                                        &state,
                                        &app_handle,
                                        ReccoBeatsStatus {
                                            state: "unavailable".to_string(),
                                            retry_after_secs: 0,
                                            message: None,
                                        },
                                    );
                                }
                            } else {
                                let state_lookup = Arc::clone(&state);
                                let handle_lookup = app_handle.clone();
                                let expected_sig = track_sig.clone();
                                let artist_q = track_artist.clone();
                                let title_q = track_title.clone();

                                pending_recco_task = Some(tokio::spawn(async move {
                                    // Fair-use debounce: wait ~1.5 s so rapid track skipping never spams API
                                    tokio::time::sleep(reccobeats::TRACK_CHANGE_DEBOUNCE).await;

                                    let still_same = {
                                        let m = state_lookup.media.read();
                                        format!("{}|{}", m.title, m.artist) == expected_sig
                                    };
                                    if !still_same {
                                        return;
                                    }

                                    let outcome = reccobeats::fetch_track_mood_with_status(
                                        &artist_q, &title_q,
                                    )
                                    .await;
                                    let (maybe_recco, status) = outcome.into_parts();

                                    // Always propagate transparent rate-limit / 429 cooldown notices
                                    if status.state == "rate_limited"
                                        || status.state == "cooldown_429"
                                    {
                                        publish_reccobeats_status(
                                            &state_lookup,
                                            &handle_lookup,
                                            status,
                                        );
                                        return;
                                    }

                                    // Guard against stale async responses if user already skipped track
                                    let current_sig = {
                                        let m = state_lookup.media.read();
                                        format!("{}|{}", m.title, m.artist)
                                    };
                                    if current_sig == expected_sig {
                                        publish_reccobeats_status(
                                            &state_lookup,
                                            &handle_lookup,
                                            status,
                                        );
                                        if let Some(recco) = maybe_recco {
                                            *state_lookup.track_mood_hint.write() =
                                                Some(TrackMoodHint {
                                                    track_sig: expected_sig,
                                                    mood: recco.mood,
                                                    features: recco.features,
                                                    matched_title: recco.matched_title,
                                                    matched_artist: recco.matched_artist,
                                                });
                                            refresh_mood_palette_now(&state_lookup, &handle_lookup);
                                        }
                                    } else {
                                        debug!("Discarding stale ReccoBeats response for '{artist_q} - {title_q}'");
                                    }
                                }));
                            }
                        }
                    }

                    // Initialize `.luma` profile lookup or LearningRecorder once SMTC reports track duration
                    // (strictly gated by SMTC source whitelist; disallowed sources stay in pure LIVE mode).
                    let duration_ms = duration_secs
                        .filter(|&d| d > 1.0)
                        .map(|d| (d * 1000.0).round() as u64)
                        .unwrap_or(0);
                    let (source_allowed, auto_learn_enabled) = {
                        let ps = &state.config.read().profile_settings;
                        (
                            track_profile::is_smtc_source_allowed(&track_app_id, ps),
                            ps.auto_learn_enabled,
                        )
                    };

                    if !auto_learn_enabled && learning_recorder.is_some() {
                        // User disabled opt-in learning -> immediately discard active recorder
                        learning_recorder = None;
                    }

                    if !source_allowed {
                        // Source disabled in whitelist -> never load or record `.luma` profiles
                        if active_profile.is_some() || learning_recorder.is_some() {
                            active_profile = None;
                            learning_recorder = None;
                            last_predicted_phase = None;
                        }
                    } else if !profile_initialized_for_track
                        && !track_title.trim().is_empty()
                        && !track_artist.trim().is_empty()
                        && duration_ms > 0
                    {
                        profile_initialized_for_track = true;
                        if let Some(found) = state.profile_store.find_matching(
                            &track_artist,
                            &track_title,
                            duration_ms,
                        ) {
                            info!(
                                "Predictive .luma profile active for '{} - {}' ({} segments)",
                                found.track.artist,
                                found.track.title,
                                found.segments.len()
                            );
                            active_profile = Some(found);
                        } else if auto_learn_enabled {
                            let hint = track_profile::canonicalize_smtc_source(&track_app_id)
                                .map(str::to_string);
                            let rec = LearningRecorder::start(
                                track_artist.clone(),
                                track_title.clone(),
                                duration_ms,
                                hint,
                            );
                            if rec.is_active() {
                                debug!(
                                    "Started silent .luma learning for '{} - {}' ({} ms)",
                                    track_artist, track_title, duration_ms
                                );
                                learning_recorder = Some(rec);
                            }
                        }
                    } else if profile_initialized_for_track
                        && auto_learn_enabled
                        && active_profile.is_none()
                        && learning_recorder.is_none()
                        && !track_title.trim().is_empty()
                        && !track_artist.trim().is_empty()
                        && duration_ms > 0
                    {
                        // User enabled auto-learn while a track is playing -> start learning cleanly if near start
                        let pos_ms_now = position_secs.map(|p| (p.max(0.0) * 1000.0) as u64).unwrap_or(0);
                        if pos_ms_now < 15_000 {
                            let hint = track_profile::canonicalize_smtc_source(&track_app_id)
                                .map(str::to_string);
                            let rec = LearningRecorder::start(
                                track_artist.clone(),
                                track_title.clone(),
                                duration_ms,
                                hint,
                            );
                            if rec.is_active() {
                                learning_recorder = Some(rec);
                            }
                        }
                    }

                    // Stable Instant-based track clock (SMTC position used only as anchor on
                    // track start, resume from pause, or real seek > 2000 ms).
                    let smtc_pos_ms: Option<u64> =
                        position_secs.map(|p| (p.max(0.0) * 1000.0).round() as u64);
                    let clock_pos_ms: Option<u64> =
                        track_clock.update(smtc_pos_ms, duration_ms, is_playing, now);
                    let clock_pos_secs: Option<f64> =
                        clock_pos_ms.map(|ms| ms as f64 / 1000.0).or(position_secs);

                    // Real-time SongPhase evaluation (always runs to keep live metrics & fallback hot)
                    let (live_song_phase, live_phase_intensity, live_phase_changed) = director.evaluate(
                        &latest_audio,
                        &track_sig,
                        is_playing,
                        has_session,
                        clock_pos_secs,
                        duration_secs,
                        now,
                    );

                    // Predictive `.luma` playback with ~400 ms Drop look-ahead OR 4 Hz silent learning
                    let (song_phase, phase_intensity, phase_changed) =
                        if let (Some(prof), Some(clock_ms)) = (&active_profile, clock_pos_ms) {
                            raw_learning_bucket.clear();
                            if let Some((pred_phase, pred_intensity, lookahead_ms)) =
                                track_profile::lookup_phase_with_lookahead_info(prof, clock_ms)
                            {
                                let changed = last_predicted_phase != Some(pred_phase);
                                if changed {
                                    let smtc_ms_val = smtc_pos_ms.unwrap_or(clock_ms);
                                    let drift_ms = smtc_ms_val as i64 - clock_ms as i64;
                                    if let Some(prev_p) = last_predicted_phase {
                                        info!(
                                            "profile_phase={:?} -> {:?} | smtc_pos_ms={} clock_pos_ms={} drift_ms={} lookahead_ms={}",
                                            prev_p,
                                            pred_phase,
                                            smtc_ms_val,
                                            clock_ms,
                                            drift_ms,
                                            lookahead_ms
                                        );
                                    } else {
                                        debug!(
                                            "profile_phase=None -> {:?} | smtc_pos_ms={} clock_pos_ms={} drift_ms={} lookahead_ms={}",
                                            pred_phase,
                                            smtc_ms_val,
                                            clock_ms,
                                            drift_ms,
                                            lookahead_ms
                                        );
                                    }
                                    last_predicted_phase = Some(pred_phase);
                                }
                                (pred_phase, pred_intensity, changed)
                            } else {
                                (live_song_phase, live_phase_intensity, live_phase_changed)
                            }
                        } else {
                            if let (Some(rec), Some(clock_ms)) = (&mut learning_recorder, clock_pos_ms)
                            {
                                let smtc_ms_val = smtc_pos_ms.unwrap_or(clock_ms);
                                let drift_ms = smtc_ms_val as i64 - clock_ms as i64;
                                if last_learning_phase != Some(live_song_phase) {
                                    if let Some(prev_p) = last_learning_phase {
                                        info!(
                                            "profile_phase={:?} -> {:?} | smtc_pos_ms={} clock_pos_ms={} drift_ms={} lookahead_ms=0",
                                            prev_p,
                                            live_song_phase,
                                            smtc_ms_val,
                                            clock_ms,
                                            drift_ms
                                        );
                                    }
                                    last_learning_phase = Some(live_song_phase);
                                }

                                if is_playing && !latest_audio.is_silent {
                                    let (bd, _) = director.beat_densities(now);
                                    let sample =
                                        raw_learning_bucket.take_sample(clock_ms, bd, &latest_audio);
                                    rec.record_sample(sample);
                                } else {
                                    raw_learning_bucket.clear();
                                }

                                // Finalize immediately if track reaches final 2 seconds cleanly
                                if duration_ms > 0 && clock_ms + 1800 >= duration_ms {
                                    if let Some(finished_rec) = learning_recorder.take() {
                                        if let Some(learned) = finished_rec.finalize() {
                                            let seg_count = learned.segments.len();
                                            let t_artist = learned.track.artist.clone();
                                            let t_title = learned.track.title.clone();
                                            match state.profile_store.upsert(learned.clone()) {
                                                Ok(key) => {
                                                    info!(
                                                        "Saved learned .luma track profile at track end '{t_artist} - {t_title}' ({seg_count} segments, key={key})"
                                                    );
                                                    active_profile = Some(learned);
                                                }
                                                Err(err) => {
                                                    warn!("Failed saving learned .luma profile: {err}");
                                                }
                                            }
                                        }
                                    }
                                }
                            } else {
                                raw_learning_bucket.clear();
                            }
                            (live_song_phase, live_phase_intensity, live_phase_changed)
                        };

                    let profile_mode = if active_profile.is_some() {
                        "profile"
                    } else if learning_recorder.as_ref().is_some_and(|r| r.is_active()) {
                        "learning"
                    } else {
                        "live"
                    };
                    let profile_mode_changed = profile_mode != last_profile_mode;
                    if profile_mode_changed {
                        last_profile_mode = profile_mode.to_string();
                    }

                    director_tick_counter = director_tick_counter.wrapping_add(1);
                    let run_full_mood = director_tick_counter % MOOD_CLASSIFY_EVERY_TICKS == 0;

                    if run_full_mood {
                        // Tick live retry-after countdown for UI while rate-limited / 429 cooldown is active
                        let prev_recco_state = state.reccobeats_status.read().state.clone();
                        if prev_recco_state == "rate_limited" || prev_recco_state == "cooldown_429"
                        {
                            let refreshed = reccobeats::current_rate_limit_status()
                                .unwrap_or_else(ReccoBeatsStatus::default);
                            publish_reccobeats_status(&state, &app_handle, refreshed);
                        }

                        let (features, local_bpm, centroid_hz, bass_dynamics) =
                            acc.extract_sliding(now);

                        // Check if ReccoBeats resolved a primary mood for the active track
                        let active_recco_hint = state
                            .track_mood_hint
                            .read()
                            .clone()
                            .filter(|h| !track_sig.is_empty() && h.track_sig == track_sig);

                        let (active_ai_mood, confidence, engine_source, effective_bpm) =
                            if let Some(hint) = active_recco_hint {
                                // Primary mood & palette held from ReccoBeats; local audio drives
                                // SongPhase, beat dynamics, intensity, drops, and breakdowns.
                                let bpm = if local_bpm > 0.0 {
                                    local_bpm
                                } else {
                                    hint.features.tempo.max(0.0)
                                };
                                (hint.mood, 0.94, "reccobeats".to_string(), bpm)
                            } else {
                                // Automatic fallback to local 1.0 s ONNX / heuristic classifier + MoodStabilizer
                                let result = classifier.classify(features);
                                let (stabilized, mood_switched) =
                                    mood_stabilizer.update(result.mood);

                                let probs_summary = result.format_top_probs(4);
                                if mood_switched || !latest_audio.is_silent {
                                    info!(
                                        "AI mood [{}] {:.2}ms | probs=[{}] -> active={:?}",
                                        result.source,
                                        result.elapsed.as_secs_f64() * 1000.0,
                                        probs_summary,
                                        stabilized
                                    );
                                } else {
                                    debug!(
                                        "AI mood [{}] {:.2}ms (silent) | probs=[{}] -> active={:?}",
                                        result.source,
                                        result.elapsed.as_secs_f64() * 1000.0,
                                        probs_summary,
                                        stabilized
                                    );
                                }

                                let src = if classifier.is_onnx_active() {
                                    "onnx".to_string()
                                } else {
                                    result.source.to_string()
                                };
                                (stabilized, result.confidence, src, local_bpm)
                            };

                        let (mood_override, palette_only) = {
                            let cfg = state.config.read();
                            (cfg.mood_override, cfg.palette_only)
                        };
                        let effective_mood = mood_override.unwrap_or(active_ai_mood);
                        let palette = harmonize_palette(
                            effective_mood,
                            &album_palette,
                            palette_only,
                            effective_bpm,
                        );
                        let (transition_speed, effect_style) = mood_profile(effective_mood);
                        let directed_effect = direct_effect_for(song_phase, effective_mood);

                        let next_mood = MoodState {
                            mood: effective_mood,
                            song_phase,
                            phase_intensity,
                            directed_effect,
                            confidence: if mood_override.is_some() { 1.0 } else { confidence },
                            estimated_bpm: effective_bpm,
                            spectral_centroid_hz: centroid_hz,
                            bass_dynamics,
                            palette,
                            transition_speed,
                            effect_style: effect_style.to_string(),
                            engine_source,
                            profile_mode: profile_mode.to_string(),
                            is_override: mood_override.is_some(),
                        };

                        *state.mood.write() = next_mood.clone();
                        let _ = app_handle.emit("lumaflow://mood-update", &next_mood);
                    } else if phase_changed || profile_mode_changed {
                        let current = state.mood.read().clone();
                        let directed_effect = direct_effect_for(song_phase, current.mood);
                        let updated = MoodState {
                            song_phase,
                            phase_intensity,
                            directed_effect,
                            profile_mode: profile_mode.to_string(),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn make_frame(rms: f32, bass: f32, mid_high: f32, flux_bump: f32) -> AudioTelemetry {
        let mut spectrum = vec![0.1; 64];
        for b in MID_HIGH_BIN_START..=MID_HIGH_BIN_END {
            spectrum[b] = (mid_high + flux_bump).clamp(0.0, 1.0);
        }
        AudioTelemetry {
            bands: [bass, bass, mid_high, mid_high],
            spectrum,
            rms,
            raw_rms: rms * 0.25,
            peak: rms,
            beat: false,
            beat_intensity: 0.0,
            is_silent: rms < 0.01,
            spectral_centroid_hz: 1200.0,
            sample_rate: 48_000,
            device_name: "Test".to_string(),
            capture_mode: "system".to_string(),
            status_note: None,
            active: true,
        }
    }

    #[test]
    fn smtc_anchor_blocks_intro_and_outro_mid_track() {
        let mut d = SongPhaseDirector::new();
        let t0 = Instant::now();
        // Start mid-track (progress = 0.50, pos = 100s / 200s) -> must NOT enter Intro or Outro
        let f_mid = make_frame(0.35, 0.30, 0.30, 0.0);
        let (phase, _, _) = d.evaluate(&f_mid, "SongA|ArtistA", true, true, Some(100.0), Some(200.0), t0);
        assert_eq!(phase, SongPhase::Verse);

        // Even with quiet drop mid-track after cooldown, must enter Breakdown (not Outro!)
        let t1 = t0 + Duration::from_secs(6);
        d.windows_seeded = true;
        d.long_rms = 0.50;
        d.short_rms = 0.20; // 0.40x < 0.65x
        d.long_bass = 0.40;
        d.short_bass = 0.20;
        let f_quiet = make_frame(0.20, 0.20, 0.15, 0.0);
        let _ = d.evaluate(&f_quiet, "SongA|ArtistA", true, true, Some(106.0), Some(200.0), t1);
        let (phase_bd, _, _) = d.evaluate(
            &f_quiet,
            "SongA|ArtistA",
            true,
            true,
            Some(106.25),
            Some(200.0),
            t1 + Duration::from_millis(250),
        );
        assert_eq!(phase_bd, SongPhase::Breakdown);

        // Deadband check: at 0.72x long_rms (between 0.65 and 0.80), MUST stay in Breakdown!
        let t2 = t1 + Duration::from_secs(6);
        d.short_rms = 0.36; // 0.72x
        let f_mid_quiet = make_frame(0.36, 0.30, 0.25, 0.0);
        let (phase_still_bd, _, _) =
            d.evaluate(&f_mid_quiet, "SongA|ArtistA", true, true, Some(112.0), Some(200.0), t2);
        assert_eq!(phase_still_bd, SongPhase::Breakdown);

        // Immediate Drop interrupt from Breakdown (> 1.40x bass & > 1.05x rms) bypasses cooldown!
        let t3 = t2 + Duration::from_secs(1); // inside 4.5s cooldown
        d.short_bass = 0.62; // 1.55x > 1.40x
        d.short_rms = 0.58; // 1.16x > 1.05x
        let f_drop = make_frame(0.58, 0.62, 0.45, 0.0);
        let (phase_drop, _, _) =
            d.evaluate(&f_drop, "SongA|ArtistA", true, true, Some(113.0), Some(200.0), t3);
        assert_eq!(phase_drop, SongPhase::Drop);

        // Outro allowed only when progress > 0.85 & energy below long_rms
        let t4 = t3 + Duration::from_secs(6);
        d.short_rms = 0.30; // < long_rms (0.50)
        d.short_bass = 0.25;
        let f_outro = make_frame(0.30, 0.25, 0.20, 0.0);
        let _ = d.evaluate(&f_outro, "SongA|ArtistA", true, true, Some(180.0), Some(200.0), t4);
        let (phase_outro, _, _) = d.evaluate(
            &f_outro,
            "SongA|ArtistA",
            true,
            true,
            Some(180.25),
            Some(200.0),
            t4 + Duration::from_millis(250),
        );
        assert_eq!(phase_outro, SongPhase::Outro);
    }

    #[test]
    fn buildup_detects_rising_mid_high_and_flux() {
        let mut d = SongPhaseDirector::new();
        let t0 = Instant::now();
        let init_f = make_frame(0.35, 0.35, 0.20, 0.0);
        let _ = d.evaluate(&init_f, "SongB|ArtistB", true, true, Some(60.0), Some(200.0), t0);

        d.windows_seeded = true;
        d.long_rms = 0.35;
        d.long_bass = 0.35;
        d.long_flux = 0.01;
        d.short_rms = 0.35;
        d.short_bass = 0.34; // <= 1.15x long_bass
        d.short_flux = 0.025; // above average

        // Populate 2.4s rising mid_high history
        for step in 0..10 {
            let ts = t0 + Duration::from_secs(5) + Duration::from_millis(step * 250);
            d.short_mid_high = 0.20 + step as f32 * 0.025;
            let f = make_frame(0.35, 0.34, d.short_mid_high, 0.0);
            let _ = d.evaluate(&f, "SongB|ArtistB", true, true, Some(65.0 + step as f64 * 0.25), Some(200.0), ts);
        }
        assert_eq!(d.current_phase, SongPhase::BuildUp);
    }

    #[test]
    fn onnx_feature_is_enabled_by_default() {
        assert!(cfg!(feature = "onnx"));
    }

    #[test]
    fn sliding_window_retains_recent_and_evicts_stale() {
        let mut acc = WindowAccumulator::new();
        let t0 = Instant::now();
        acc.push(&make_frame(0.20, 0.20, 0.20, 0.0), t0);
        acc.push(
            &make_frame(0.80, 0.80, 0.80, 0.0),
            t0 + Duration::from_secs(2),
        );

        // At t0 + 3.0s both samples are within 3.5s sliding window -> average RMS ~0.50
        let (f1, _, _, _) = acc.extract_sliding(t0 + Duration::from_secs(3));
        assert!((f1.rms_mean - 0.50).abs() < 0.02);
        // Sliding extraction must NOT wipe buffered samples
        assert_eq!(acc.samples.len(), 2);

        // At t0 + 4.0s the sample at t0 is > 3.5s old and evicted -> only 0.80 remains
        let (f2, _, _, _) = acc.extract_sliding(t0 + Duration::from_secs(4));
        assert!((f2.rms_mean - 0.80).abs() < 0.02);
        assert_eq!(acc.samples.len(), 1);

        // Reset clears everything on track change
        acc.reset();
        assert!(acc.samples.is_empty());
    }

    #[test]
    fn mood_stabilizer_hysteresis_and_instant_track_reset() {
        let mut stab = MoodStabilizer::new(MoodKind::Chill);

        // First evaluation of track applies immediately
        let (m0, switched0) = stab.update(MoodKind::Energetic);
        assert_eq!(m0, MoodKind::Energetic);
        assert!(switched0);

        // Single noisy tick does NOT switch mood
        let (m1, switched1) = stab.update(MoodKind::Dark);
        assert_eq!(m1, MoodKind::Energetic);
        assert!(!switched1);

        // Second consecutive identical tick (~2s) activates new mood
        let (m2, switched2) = stab.update(MoodKind::Dark);
        assert_eq!(m2, MoodKind::Dark);
        assert!(switched2);

        // Track change resets hysteresis -> first evaluation applies immediately
        stab.reset_for_track();
        let (m3, switched3) = stab.update(MoodKind::Euphoric);
        assert_eq!(m3, MoodKind::Euphoric);
        assert!(switched3);
    }

    fn make_detailed_frame(
        rms: f32,
        sub_bass: f32,
        bass: f32,
        mid_high: f32,
        centroid_hz: f32,
        beat: bool,
    ) -> AudioTelemetry {
        let mut spectrum = vec![0.1; 64];
        for b in MID_HIGH_BIN_START..=MID_HIGH_BIN_END {
            spectrum[b] = mid_high.clamp(0.0, 1.0);
        }
        AudioTelemetry {
            bands: [sub_bass, bass, mid_high, mid_high],
            spectrum,
            rms,
            raw_rms: rms * 0.25,
            peak: rms,
            beat,
            beat_intensity: if beat { 0.8 } else { 0.0 },
            is_silent: rms < 0.01,
            spectral_centroid_hz: centroid_hz,
            sample_rate: 48_000,
            device_name: "Test".to_string(),
            capture_mode: "system".to_string(),
            status_note: None,
            active: true,
        }
    }

    fn simulate_segment(
        d: &mut SongPhaseDirector,
        track_sig: &str,
        duration_secs: f64,
        t_start: Instant,
        pos_start: f64,
        secs: usize,
        mut frame_fn: impl FnMut(f32, bool) -> AudioTelemetry,
        beat_every_ticks: usize,
    ) -> Vec<SongPhase> {
        // Simulate 20 Hz ingest (50 ms step) + 4 Hz evaluate (250 ms tick)
        let mut phases = Vec::new();
        let total_steps = secs * 20;
        for step in 0..total_steps {
            let elapsed_s = step as f32 * 0.05;
            let now = t_start + Duration::from_millis((step as u64) * 50);
            let beat = beat_every_ticks > 0 && (step % beat_every_ticks == 0);
            let frame = frame_fn(elapsed_s, beat);
            d.ingest(&frame, now);
            if step % 5 == 0 {
                let pos = pos_start + elapsed_s as f64;
                let (ph, _, _) =
                    d.evaluate(&frame, track_sig, true, true, Some(pos), Some(duration_secs), now);
                phases.push(ph);
            }
        }
        phases
    }

    #[test]
    fn realistic_full_song_lifecycle_intro_to_outro() {
        let mut d = SongPhaseDirector::new();
        let t0 = Instant::now();
        let dur = 200.0;
        let sig = "Full Lifecycle|Luma Artist";

        // 1. INTRO (0..10s): gentle pads, low bass, sparse beats
        let intro_phases = simulate_segment(
            &mut d,
            sig,
            dur,
            t0,
            0.0,
            10,
            |_, beat| make_detailed_frame(0.24, 0.12, 0.14, 0.22, 900.0, beat),
            0,
        );
        assert_eq!(*intro_phases.first().unwrap(), SongPhase::Intro);
        assert_eq!(d.current_phase, SongPhase::Intro);

        // 2. VERSE (10..32s): steady mid groove & bass at ~120 BPM (beat every 10 steps = 500ms)
        let t_verse = t0 + Duration::from_secs(10);
        let _ = simulate_segment(
            &mut d,
            sig,
            dur,
            t_verse,
            10.0,
            22,
            |_, beat| make_detailed_frame(0.42, 0.34, 0.36, 0.36, 1300.0, beat),
            10,
        );
        assert_eq!(d.current_phase, SongPhase::Verse);

        // 3. BUILD UP (32..42s): rising spectral brightness & mid-high + tightening snare roll (4 beats/sec), bass held low
        let t_build = t0 + Duration::from_secs(32);
        let _ = simulate_segment(
            &mut d,
            sig,
            dur,
            t_build,
            32.0,
            10,
            |s, beat| {
                let ramp = (s / 10.0).clamp(0.0, 1.0);
                // Oscillating ripple adds positive spectral flux like a riser/snare roll
                let ripple = if beat { 0.06 } else { 0.0 };
                make_detailed_frame(
                    0.44 + ramp * 0.12,
                    0.22,
                    0.26,
                    0.34 + ramp * 0.34 + ripple,
                    1400.0 + ramp * 2200.0,
                    beat,
                )
            },
            5, // tightening rhythm (4 beats/sec)
        );
        assert_eq!(d.current_phase, SongPhase::BuildUp);

        // 4. DROP (42..50s): explosive sub-bass/bass slam + heavy 120 BPM kicks (interrupts immediately!)
        let t_drop = t0 + Duration::from_secs(42);
        let drop_phases = simulate_segment(
            &mut d,
            sig,
            dur,
            t_drop,
            42.0,
            8,
            |_, beat| make_detailed_frame(0.68, 0.80, 0.76, 0.56, 1800.0, beat),
            10,
        );
        assert!(drop_phases.contains(&SongPhase::Drop));
        assert_eq!(d.current_phase, SongPhase::Drop);

        // 5. BREAKDOWN (50..62s): kick/bass drops out while vocals/synths stay present (never falls back to Intro)
        let t_bd = t0 + Duration::from_secs(50);
        let bd_phases = simulate_segment(
            &mut d,
            sig,
            dur,
            t_bd,
            50.0,
            12,
            |_, _| make_detailed_frame(0.30, 0.08, 0.12, 0.44, 1500.0, false),
            0,
        );
        assert!(!bd_phases.contains(&SongPhase::Intro));
        assert_eq!(d.current_phase, SongPhase::Breakdown);

        // 6. OUTRO (176..190s, > 85% progress): energy fades gently
        let t_outro = t0 + Duration::from_secs(62);
        let _ = simulate_segment(
            &mut d,
            sig,
            dur,
            t_outro,
            176.0,
            14,
            |s, _| {
                let fade = (1.0 - s / 14.0).clamp(0.08, 1.0);
                make_detailed_frame(0.32 * fade, 0.15 * fade, 0.15 * fade, 0.25 * fade, 900.0, false)
            },
            0,
        );
        assert_eq!(d.current_phase, SongPhase::Outro);
    }

    #[test]
    fn compressed_music_detects_vocal_breakdown_and_bass_drop_with_flat_rms() {
        let mut d = SongPhaseDirector::new();
        let t0 = Instant::now();
        let dur = 210.0;
        let sig = "Loudness War Anthem|EDM Producer";

        // Establish steady compressed Verse mid-track (pos = 40..56s, flat RMS ~0.60, strong bass ~0.50)
        let _ = simulate_segment(
            &mut d,
            sig,
            dur,
            t0,
            40.0,
            16,
            |_, beat| make_detailed_frame(0.60, 0.50, 0.50, 0.48, 1600.0, beat),
            10,
        );
        assert_eq!(d.current_phase, SongPhase::Verse);

        // Loud vocal/synth Breakdown (pos = 56..68s):
        // Master limiter keeps overall RMS almost unchanged (~0.56 vs 0.60!),
        // ONLY sub-bass/bass drops out (0.12 vs 0.50)! Must detect Breakdown and NEVER fall into Intro.
        let t_bd = t0 + Duration::from_secs(16);
        let bd_phases = simulate_segment(
            &mut d,
            sig,
            dur,
            t_bd,
            56.0,
            12,
            |_, _| make_detailed_frame(0.56, 0.10, 0.14, 0.66, 2200.0, false),
            0,
        );
        assert!(!bd_phases.contains(&SongPhase::Intro));
        assert_eq!(d.current_phase, SongPhase::Breakdown);

        // Compressed Drop (pos = 68..74s):
        // Overall RMS barely moves (0.61 vs 0.58 -> rms_ratio ~1.05 or even 1.02!),
        // but sub-bass/bass slams back to 0.80 with steady kicks -> must jump straight into Drop!
        let t_drop = t0 + Duration::from_secs(28);
        let drop_phases = simulate_segment(
            &mut d,
            sig,
            dur,
            t_drop,
            68.0,
            6,
            |_, beat| make_detailed_frame(0.61, 0.82, 0.78, 0.52, 1750.0, beat),
            10,
        );
        assert!(drop_phases.contains(&SongPhase::Drop));
        assert_eq!(d.current_phase, SongPhase::Drop);
    }

    #[test]
    fn track_change_resets_short_long_windows_and_phase_immediately() {
        let mut d = SongPhaseDirector::new();
        let t0 = Instant::now();
        let _ = simulate_segment(
            &mut d,
            "Track One|Artist One",
            200.0,
            t0,
            60.0,
            8,
            |_, beat| make_detailed_frame(0.70, 0.75, 0.72, 0.55, 1900.0, beat),
            10,
        );
        assert!(d.windows_seeded);
        assert!(d.long_rms > 0.4);
        assert!(!d.beat_times.is_empty());

        // Switch immediately to Track Two at pos = 0.0s -> all windows & phase reset cleanly
        let t_next = t0 + Duration::from_secs(9);
        let f_new = make_detailed_frame(0.20, 0.10, 0.10, 0.18, 800.0, false);
        let (phase, _, changed) = d.evaluate(
            &f_new,
            "Track Two|Artist Two",
            true,
            true,
            Some(0.0),
            Some(195.0),
            t_next,
        );
        assert_eq!(phase, SongPhase::Intro);
        assert!(changed);
        assert!(!d.windows_seeded);
        assert_eq!(d.short_rms, 0.0);
        assert_eq!(d.long_rms, 0.0);
        assert_eq!(d.short_bass, 0.0);
        assert_eq!(d.long_bass, 0.0);
        assert!(d.beat_times.is_empty());
    }

    #[test]
    fn track_clock_ignores_coarse_smtc_jitter_but_anchors_on_resume_and_seek() {
        let t0 = Instant::now();
        let mut clock = TrackClock::new(t0);

        // 1. Track start anchors at SMTC position
        assert_eq!(clock.update(Some(1_000), 200_000, true, t0), Some(1_000));

        // 2. Smooth playback: +250ms elapsed, SMTC is stale (still 1000ms) -> clock advances cleanly
        let t1 = t0 + Duration::from_millis(250);
        assert_eq!(clock.update(Some(1_000), 200_000, true, t1), Some(1_250));

        // 3. SMTC jumps coarsely by +1200ms (within 2000ms threshold) -> MUST NOT overwrite clock
        let t2 = t1 + Duration::from_millis(250);
        assert_eq!(clock.update(Some(2_700), 200_000, true, t2), Some(1_500));

        // 4. Pause freezes clock
        let t3 = t2 + Duration::from_millis(500);
        assert_eq!(clock.update(Some(1_500), 200_000, false, t3), Some(1_500));
        let t4 = t3 + Duration::from_millis(2_000);
        assert_eq!(clock.update(Some(1_500), 200_000, false, t4), Some(1_500));

        // 5. Resume from pause re-anchors cleanly to SMTC
        let t5 = t4 + Duration::from_millis(250);
        assert_eq!(clock.update(Some(1_850), 200_000, true, t5), Some(1_850));

        // 6. Real seek (> 2000ms deviation) re-anchors immediately
        let t6 = t5 + Duration::from_millis(250);
        assert_eq!(clock.update(Some(45_000), 200_000, true, t6), Some(45_000));
    }
}
