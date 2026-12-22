use crate::state::{AppState, SongPhase};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use tracing::{debug, info, warn};

pub const LUMA_SCHEMA_VERSION: u32 = 1;
pub const PROFILE_STORE_FILENAME: &str = "track_profiles.json";
pub const DURATION_TOLERANCE_MS: u64 = 2000;
pub const MIN_TRACK_DURATION_MS: u64 = 60_000; // 60 s
pub const MAX_TRACK_DURATION_MS: u64 = 15 * 60_000; // 15 min
pub const MIN_COVERAGE_RATIO: f32 = 0.60; // >= 60% of track length must be observed
pub const DROP_LOOKAHEAD_MS: u64 = 400; // 300–500 ms look-ahead before Drop boundary

pub const DEFAULT_NATIVE_SOURCES: &[&str] = &[
    "Spotify.exe",
    "Tidal.exe",
    "AppleMusic.exe",
    "foobar2000.exe",
    "vlc.exe",
];

pub const DEFAULT_BROWSER_SOURCES: &[&str] = &[
    "chrome.exe",
    "msedge.exe",
    "brave.exe",
    "firefox.exe",
];

pub fn generator_string() -> String {
    format!("LumaFlow {}", env!("CARGO_PKG_VERSION"))
}

/// Clean track metadata stored inside `.luma` files (no personal data, no audio).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TrackMeta {
    pub artist: String,
    pub title: String,
    pub duration_ms: u64,
}

/// Single predicted musical phase segment in a `.luma` track profile.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProfileSegment {
    pub start_ms: u64,
    pub end_ms: u64,
    pub phase: SongPhase,
    pub avg_energy: f32,
}

/// Shareable `.luma` file root schema (UTF-8 JSON, `schema_version: 1`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TrackProfile {
    pub schema_version: u32,
    pub generator: String,
    pub track: TrackMeta,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_hint: Option<String>,
    pub segments: Vec<ProfileSegment>,
}

/// Multi-track `.luma` export bundle (also accepted transparently on import).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TrackProfileBundle {
    pub schema_version: u32,
    pub generator: String,
    pub profiles: Vec<TrackProfile>,
}

/// Compact summary returned to the frontend Profiles manager.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrackProfileSummary {
    pub key: String,
    pub artist: String,
    pub title: String,
    pub duration_ms: u64,
    pub segment_count: usize,
    pub source_hint: Option<String>,
}

/// SMTC source whitelist & opt-in learning configuration persisted in `config.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileSettings {
    /// Opt-in automatic learning of new `.luma` track profiles (default FALSE).
    /// Existing/imported `.luma` profiles still play back in `PROFILE` mode when disabled.
    #[serde(default)]
    pub auto_learn_enabled: bool,
    #[serde(default = "default_native_sources")]
    pub enabled_native_sources: Vec<String>,
    /// Opt-in browser recording/playback (disabled by default to avoid noise from notifications/videos).
    #[serde(default)]
    pub allow_browsers: bool,
    #[serde(default = "default_browser_sources")]
    pub enabled_browser_sources: Vec<String>,
}

fn default_native_sources() -> Vec<String> {
    DEFAULT_NATIVE_SOURCES.iter().map(|s| (*s).to_string()).collect()
}

fn default_browser_sources() -> Vec<String> {
    DEFAULT_BROWSER_SOURCES.iter().map(|s| (*s).to_string()).collect()
}

impl Default for ProfileSettings {
    fn default() -> Self {
        Self {
            auto_learn_enabled: false,
            enabled_native_sources: default_native_sources(),
            allow_browsers: false,
            enabled_browser_sources: default_browser_sources(),
        }
    }
}

/// Produces a stable normalized key for a track (`"artist::title"`, trimmed & lowercase).
pub fn profile_key(artist: &str, title: &str) -> String {
    let norm = |s: &str| {
        s.trim()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    format!("{}::{}", norm(artist), norm(title))
}

/// Maps Windows SMTC `SourceAppUserModelId` (both Win32 `.exe` and UWP AUMIDs) to a canonical
/// source hint (e.g. `"Spotify.exe"`, `"chrome.exe"`).
pub fn canonicalize_smtc_source(app_id: &str) -> Option<&'static str> {
    let low = app_id.trim().to_lowercase();
    if low.is_empty() {
        return None;
    }

    // Native music players (Win32 exe or UWP Store AUMID)
    if low.contains("spotify") {
        return Some("Spotify.exe");
    }
    if low.contains("tidal") {
        return Some("Tidal.exe");
    }
    if low.contains("applemusic") || low.contains("apple.music") || low.contains("appleinc.applemusic") {
        return Some("AppleMusic.exe");
    }
    if low.contains("foobar2000") {
        return Some("foobar2000.exe");
    }
    if low == "vlc" || low.contains("vlc.exe") || low.contains("videolan.vlc") {
        return Some("vlc.exe");
    }

    // Web browsers (only allowed when opt-in `allow_browsers` is enabled)
    if low.contains("chrome") && !low.contains("chromium_internal_unused") {
        return Some("chrome.exe");
    }
    if low.contains("msedge") || low.contains("microsoftedge") {
        return Some("msedge.exe");
    }
    if low.contains("brave") {
        return Some("brave.exe");
    }
    if low.contains("firefox") || low.contains("mozilla") {
        return Some("firefox.exe");
    }

    None
}

/// Checks whether a given Windows SMTC `SourceAppUserModelId` is permitted for `.luma` learning
/// and playback according to `ProfileSettings`.
pub fn is_smtc_source_allowed(app_id: &str, settings: &ProfileSettings) -> bool {
    let Some(canonical) = canonicalize_smtc_source(app_id) else {
        return false;
    };

    if DEFAULT_NATIVE_SOURCES.contains(&canonical) {
        return settings
            .enabled_native_sources
            .iter()
            .any(|s| s.eq_ignore_ascii_case(canonical));
    }

    if DEFAULT_BROWSER_SOURCES.contains(&canonical) {
        return settings.allow_browsers
            && settings
                .enabled_browser_sources
                .iter()
                .any(|s| s.eq_ignore_ascii_case(canonical));
    }

    false
}

/// Validates a `.luma` profile before importing or saving.
pub fn validate_track_profile(profile: &TrackProfile) -> Result<(), String> {
    if profile.schema_version != LUMA_SCHEMA_VERSION {
        return Err(format!(
            "Nepodporovaná verze .luma schématu: {} (očekáváno {})",
            profile.schema_version, LUMA_SCHEMA_VERSION
        ));
    }
    if profile.track.artist.trim().is_empty() || profile.track.title.trim().is_empty() {
        return Err("Neplatný .luma profil: chybí interpret nebo název skladby.".to_string());
    }
    if profile.track.duration_ms == 0 {
        return Err("Neplatný .luma profil: délka skladby musí být > 0 ms.".to_string());
    }
    if profile.segments.is_empty() {
        return Err("Neplatný .luma profil: neobsahuje žádné segmenty.".to_string());
    }

    let max_end = profile.track.duration_ms.saturating_add(DURATION_TOLERANCE_MS);
    let mut prev_end = 0u64;
    for (idx, seg) in profile.segments.iter().enumerate() {
        if seg.start_ms >= seg.end_ms {
            return Err(format!(
                "Neplatný segment #{idx}: start_ms ({}) >= end_ms ({}).",
                seg.start_ms, seg.end_ms
            ));
        }
        if seg.start_ms < prev_end {
            return Err(format!(
                "Segmenty se překrývají na indexu #{idx} (start_ms {} < předchozí end_ms {}).",
                seg.start_ms, prev_end
            ));
        }
        if seg.end_ms > max_end {
            return Err(format!(
                "Segment #{idx} přesahuje délku skladby ({} ms > {} ms).",
                seg.end_ms, max_end
            ));
        }
        if !seg.avg_energy.is_finite() {
            return Err(format!("Neplatná hodnota avg_energy v segmentu #{idx}."));
        }
        prev_end = seg.end_ms;
    }

    Ok(())
}

/// Look-ahead playback query on a saved `TrackProfile` returning `(phase, energy, lookahead_ms)`.
/// Triggers `SongPhase::Drop` up to `DROP_LOOKAHEAD_MS` (~400 ms) early so lights strike the
/// very first kick millisecond cleanly while live WASAPI audio drives beats & brightness.
pub fn lookup_phase_with_lookahead_info(
    profile: &TrackProfile,
    position_ms: u64,
) -> Option<(SongPhase, f32, u64)> {
    if profile.segments.is_empty() {
        return None;
    }

    // Look ahead specifically for imminent `Drop` boundaries (300–500 ms lead time)
    for seg in &profile.segments {
        if seg.phase == SongPhase::Drop
            && seg.start_ms > position_ms
            && seg.start_ms - position_ms <= DROP_LOOKAHEAD_MS
        {
            let lead_ms = seg.start_ms - position_ms;
            return Some((SongPhase::Drop, seg.avg_energy.clamp(0.85, 1.0), lead_ms));
        }
    }

    // Active segment covering current `position_ms`
    for seg in &profile.segments {
        if position_ms >= seg.start_ms && position_ms < seg.end_ms {
            return Some((seg.phase, seg.avg_energy.clamp(0.15, 1.0), 0));
        }
    }

    // If slightly past end_ms (e.g. end-of-track jitter), return final segment
    profile
        .segments
        .last()
        .map(|s| (s.phase, s.avg_energy.clamp(0.15, 1.0), 0))
}

/// Convenience wrapper returning `(phase, energy)` without look-ahead diagnostics.
#[allow(dead_code)]
pub fn lookup_phase_with_lookahead(profile: &TrackProfile, position_ms: u64) -> Option<(SongPhase, f32)> {
    lookup_phase_with_lookahead_info(profile, position_ms).map(|(p, e, _)| (p, e))
}

/// Single unified on-disk JSON store (`%APPDATA%/LumaFlow/track_profiles.json`) backed by
/// an in-memory `RwLock<HashMap<String, TrackProfile>>`.
#[derive(Debug, Default, Serialize, Deserialize)]
struct DiskProfileStore {
    #[serde(default = "default_schema_v1")]
    schema_version: u32,
    #[serde(default)]
    profiles: HashMap<String, TrackProfile>,
}

fn default_schema_v1() -> u32 {
    LUMA_SCHEMA_VERSION
}

pub struct TrackProfileStore {
    path: PathBuf,
    profiles: RwLock<HashMap<String, TrackProfile>>,
}

impl TrackProfileStore {
    pub fn load_default() -> Self {
        let path = AppState::resolve_app_data_dir().join(PROFILE_STORE_FILENAME);
        Self::load_from_path(path)
    }

    pub fn load_from_path(path: PathBuf) -> Self {
        let map = std::fs::read_to_string(&path)
            .ok()
            .and_then(|raw| serde_json::from_str::<DiskProfileStore>(&raw).ok())
            .map(|store| store.profiles)
            .unwrap_or_default();

        if !map.is_empty() {
            info!(
                "Loaded {} saved .luma track profiles from {}",
                map.len(),
                path.display()
            );
        }

        Self {
            path,
            profiles: RwLock::new(map),
        }
    }

    fn persist_locked(&self, map: &HashMap<String, TrackProfile>) -> Result<(), String> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Nelze vytvořit složku pro profily: {e}"))?;
        }
        let disk = DiskProfileStore {
            schema_version: LUMA_SCHEMA_VERSION,
            profiles: map.clone(),
        };
        let json = serde_json::to_string_pretty(&disk)
            .map_err(|e| format!("Chyba serializace track_profiles.json: {e}"))?;
        std::fs::write(&self.path, json)
            .map_err(|e| format!("Chyba zápisu track_profiles.json: {e}"))?;
        Ok(())
    }

    /// Finds a matching profile by normalized `artist + title` and `duration_ms` tolerance (±2000 ms).
    pub fn find_matching(
        &self,
        artist: &str,
        title: &str,
        duration_ms: u64,
    ) -> Option<TrackProfile> {
        let key = profile_key(artist, title);
        let guard = self.profiles.read();
        let prof = guard.get(&key)?;
        if duration_ms == 0 || prof.track.duration_ms.abs_diff(duration_ms) <= DURATION_TOLERANCE_MS
        {
            Some(prof.clone())
        } else {
            None
        }
    }

    pub fn get_by_key(&self, key: &str) -> Option<TrackProfile> {
        self.profiles.read().get(key).cloned()
    }

    pub fn upsert(&self, mut profile: TrackProfile) -> Result<String, String> {
        for seg in &mut profile.segments {
            seg.avg_energy = seg.avg_energy.clamp(0.0, 1.0);
        }
        validate_track_profile(&profile)?;
        let key = profile_key(&profile.track.artist, &profile.track.title);
        let mut guard = self.profiles.write();
        guard.insert(key.clone(), profile);
        self.persist_locked(&guard)?;
        Ok(key)
    }

    pub fn delete(&self, key: &str) -> Result<bool, String> {
        let mut guard = self.profiles.write();
        let removed = guard.remove(key).is_some();
        if removed {
            self.persist_locked(&guard)?;
        }
        Ok(removed)
    }

    pub fn clear(&self) -> Result<usize, String> {
        let mut guard = self.profiles.write();
        let count = guard.len();
        guard.clear();
        self.persist_locked(&guard)?;
        Ok(count)
    }

    pub fn list_summaries(&self) -> Vec<TrackProfileSummary> {
        let guard = self.profiles.read();
        let mut out: Vec<TrackProfileSummary> = guard
            .iter()
            .map(|(k, p)| TrackProfileSummary {
                key: k.clone(),
                artist: p.track.artist.clone(),
                title: p.track.title.clone(),
                duration_ms: p.track.duration_ms,
                segment_count: p.segments.len(),
                source_hint: p.source_hint.clone(),
            })
            .collect();
        out.sort_by(|a, b| {
            a.artist
                .to_lowercase()
                .cmp(&b.artist.to_lowercase())
                .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
        });
        out
    }

    pub fn all_profiles(&self) -> Vec<TrackProfile> {
        let guard = self.profiles.read();
        let mut list: Vec<TrackProfile> = guard.values().cloned().collect();
        list.sort_by(|a, b| {
            a.track
                .artist
                .to_lowercase()
                .cmp(&b.track.artist.to_lowercase())
                .then_with(|| a.track.title.to_lowercase().cmp(&b.track.title.to_lowercase()))
        });
        list
    }
}

/// Raw ~4 Hz acoustic metric sample recorded silently during a track's first playthrough.
#[derive(Debug, Clone, Copy)]
pub struct LearningSample {
    pub pos_ms: u64,
    pub rms: f32,
    pub sub_bass: f32,
    pub bass: f32,
    pub beat_density: f32,
    pub mid_high: f32,
    pub centroid: f32,
}

/// Silently records ~4 Hz raw acoustic metrics during first playthrough, enforces strict
/// integrity guards (duration 60s..15min, no seek jumps, >= 60% track coverage), and runs
/// offline global-normalized retrospective segmentation when the track finishes.
pub struct LearningRecorder {
    artist: String,
    title: String,
    duration_ms: u64,
    source_hint: Option<String>,
    samples: Vec<LearningSample>,
    covered_seconds: HashSet<u64>,
    last_pos_ms: Option<u64>,
    tainted_by_seek: bool,
    eligible_duration: bool,
}

impl LearningRecorder {
    pub fn start(
        artist: String,
        title: String,
        duration_ms: u64,
        source_hint: Option<String>,
    ) -> Self {
        let eligible_duration =
            (MIN_TRACK_DURATION_MS..=MAX_TRACK_DURATION_MS).contains(&duration_ms);
        Self {
            artist,
            title,
            duration_ms,
            source_hint,
            samples: Vec::with_capacity(1200),
            covered_seconds: HashSet::with_capacity(240),
            last_pos_ms: None,
            tainted_by_seek: false,
            eligible_duration,
        }
    }

    pub fn is_active(&self) -> bool {
        self.eligible_duration && !self.tainted_by_seek
    }

    #[cfg(test)]
    pub fn is_tainted_by_seek(&self) -> bool {
        self.tainted_by_seek
    }

    pub fn coverage_ratio(&self) -> f32 {
        let total_secs = (self.duration_ms / 1000).max(1) as f32;
        (self.covered_seconds.len() as f32 / total_secs).clamp(0.0, 1.0)
    }

    /// Pushes one ~4 Hz sample. Automatically detects backward/forward seeks (`> 1.5 s` back
    /// or `> 3.5 s` forward jump) and marks the recording ineligible so corrupted profiles are
    /// never saved.
    pub fn record_sample(&mut self, sample: LearningSample) {
        if !self.eligible_duration || self.tainted_by_seek {
            return;
        }
        if sample.pos_ms > self.duration_ms + DURATION_TOLERANCE_MS {
            return;
        }

        if let Some(prev) = self.last_pos_ms {
            if sample.pos_ms + 1500 < prev {
                debug!(
                    "LearningRecorder: backward seek detected ({}ms -> {}ms), aborting profile save for '{} - {}'",
                    prev, sample.pos_ms, self.artist, self.title
                );
                self.tainted_by_seek = true;
                return;
            }
            if sample.pos_ms > prev + 3500 {
                debug!(
                    "LearningRecorder: forward seek detected ({}ms -> {}ms), aborting profile save for '{} - {}'",
                    prev, sample.pos_ms, self.artist, self.title
                );
                self.tainted_by_seek = true;
                return;
            }
        }

        self.last_pos_ms = Some(sample.pos_ms);
        self.covered_seconds.insert(sample.pos_ms / 1000);
        self.samples.push(sample);
    }

    /// Runs offline global normalization & zero-phase retrospective segmentation across the
    /// complete recording. Returns `None` if guards fail (seeked, < 60% coverage, or duration
    /// outside 60 s – 15 min).
    pub fn finalize(self) -> Option<TrackProfile> {
        if !self.eligible_duration || self.tainted_by_seek {
            return None;
        }
        let cov = self.coverage_ratio();
        if cov < MIN_COVERAGE_RATIO || self.samples.len() < 40 {
            debug!(
                "LearningRecorder: skipping '{} - {}' (coverage {:.0}% < {:.0}%)",
                self.artist,
                self.title,
                cov * 100.0,
                MIN_COVERAGE_RATIO * 100.0
            );
            return None;
        }

        let segments = segment_recorded_track(&self.samples, self.duration_ms);
        if segments.is_empty() {
            return None;
        }

        let profile = TrackProfile {
            schema_version: LUMA_SCHEMA_VERSION,
            generator: generator_string(),
            track: TrackMeta {
                artist: self.artist,
                title: self.title,
                duration_ms: self.duration_ms,
            },
            source_hint: self.source_hint,
            segments,
        };

        match validate_track_profile(&profile) {
            Ok(()) => Some(profile),
            Err(e) => {
                warn!("Generated track profile failed validation: {e}");
                None
            }
        }
    }
}

fn percentile(sorted: &[f32], p: f32) -> f32 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() - 1) as f32 * p.clamp(0.0, 1.0)).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

fn smooth_centered(data: &[f32], radius: usize) -> Vec<f32> {
    let n = data.len();
    let mut out = vec![0.0; n];
    for i in 0..n {
        let lo = i.saturating_sub(radius);
        let hi = (i + radius).min(n - 1);
        let sum: f32 = data[lo..=hi].iter().sum();
        out[i] = sum / (hi - lo + 1) as f32;
    }
    out
}

/// Offline global-normalized segmentation over the full track curve (1-second uniform grid).
fn segment_recorded_track(samples: &[LearningSample], duration_ms: u64) -> Vec<ProfileSegment> {
    let total_secs = ((duration_ms as f64 / 1000.0).ceil() as usize).max(1);
    let mut rms_grid = vec![0.0f32; total_secs];
    let mut bass_grid = vec![0.0f32; total_secs];
    let mut sub_grid = vec![0.0f32; total_secs];
    let mut mid_high_grid = vec![0.0f32; total_secs];
    let mut centroid_grid = vec![0.0f32; total_secs];
    let mut beat_grid = vec![0.0f32; total_secs];
    let mut counts = vec![0u32; total_secs];

    for s in samples {
        let sec = ((s.pos_ms / 1000) as usize).min(total_secs - 1);
        rms_grid[sec] += s.rms;
        bass_grid[sec] += s.bass;
        sub_grid[sec] += s.sub_bass;
        mid_high_grid[sec] += s.mid_high;
        centroid_grid[sec] += s.centroid;
        beat_grid[sec] += s.beat_density;
        counts[sec] += 1;
    }

    for i in 0..total_secs {
        if counts[i] > 0 {
            let c = counts[i] as f32;
            rms_grid[i] /= c;
            bass_grid[i] /= c;
            sub_grid[i] /= c;
            mid_high_grid[i] /= c;
            centroid_grid[i] /= c;
            beat_grid[i] /= c;
        }
    }

    // Fill any unrecorded 1s gaps by nearest neighbor interpolation
    let mut last_valid: Option<usize> = None;
    for i in 0..total_secs {
        if counts[i] > 0 {
            if let Some(prev) = last_valid {
                for g in (prev + 1)..i {
                    let t = (g - prev) as f32 / (i - prev) as f32;
                    rms_grid[g] = rms_grid[prev] + (rms_grid[i] - rms_grid[prev]) * t;
                    bass_grid[g] = bass_grid[prev] + (bass_grid[i] - bass_grid[prev]) * t;
                    sub_grid[g] = sub_grid[prev] + (sub_grid[i] - sub_grid[prev]) * t;
                    mid_high_grid[g] =
                        mid_high_grid[prev] + (mid_high_grid[i] - mid_high_grid[prev]) * t;
                    centroid_grid[g] =
                        centroid_grid[prev] + (centroid_grid[i] - centroid_grid[prev]) * t;
                    beat_grid[g] = beat_grid[prev] + (beat_grid[i] - beat_grid[prev]) * t;
                }
            } else {
                for g in 0..i {
                    rms_grid[g] = rms_grid[i];
                    bass_grid[g] = bass_grid[i];
                    sub_grid[g] = sub_grid[i];
                    mid_high_grid[g] = mid_high_grid[i];
                    centroid_grid[g] = centroid_grid[i];
                    beat_grid[g] = beat_grid[i];
                }
            }
            last_valid = Some(i);
        }
    }
    if let Some(last) = last_valid {
        for g in (last + 1)..total_secs {
            rms_grid[g] = rms_grid[last];
            bass_grid[g] = bass_grid[last];
            sub_grid[g] = sub_grid[last];
            mid_high_grid[g] = mid_high_grid[last];
            centroid_grid[g] = centroid_grid[last];
            beat_grid[g] = beat_grid[last];
        }
    }

    // Zero-phase centered smoothing (~3 s window) for clean retrospective structure
    let rms_s = smooth_centered(&rms_grid, 1);
    let bass_s = smooth_centered(&bass_grid, 1);
    let sub_s = smooth_centered(&sub_grid, 1);
    let mh_s = smooth_centered(&mid_high_grid, 1);
    let cent_s = smooth_centered(&centroid_grid, 1);
    let beat_s = smooth_centered(&beat_grid, 1);

    // Global percentile normalization across the ENTIRE track
    let mut rms_sorted = rms_s.clone();
    rms_sorted.sort_by(|a, b| a.total_cmp(b));
    let rms_p10 = percentile(&rms_sorted, 0.10);
    let rms_p50 = percentile(&rms_sorted, 0.50);
    let rms_p90 = percentile(&rms_sorted, 0.90);
    let rms_span = (rms_p90 - rms_p10).max(0.08);

    let mut bass_sorted = bass_s.clone();
    bass_sorted.sort_by(|a, b| a.total_cmp(b));
    let bass_p10 = percentile(&bass_sorted, 0.10);
    let bass_p50 = percentile(&bass_sorted, 0.50);
    let bass_p75 = percentile(&bass_sorted, 0.75);
    let bass_p90 = percentile(&bass_sorted, 0.90);
    let bass_span = (bass_p90 - bass_p10).max(0.08);

    let mut mh_sorted = mh_s.clone();
    mh_sorted.sort_by(|a, b| a.total_cmp(b));
    let mh_p50 = percentile(&mh_sorted, 0.50);

    // Pass 1: initial per-second phase classification using global percentiles
    let mut labels = vec![SongPhase::Verse; total_secs];
    let mut left_intro = false;

    for i in 0..total_secs {
        let progress = i as f32 / total_secs as f32;
        let rms_norm = ((rms_s[i] - rms_p10) / rms_span).clamp(0.0, 1.0);
        let bass_norm = ((bass_s[i] - bass_p10) / bass_span).clamp(0.0, 1.0);
        let bass_strong = bass_s[i] > 0.18
            && (bass_norm >= 0.78 || (bass_s[i] >= bass_p75 * 1.12 && sub_s[i] >= bass_p50 * 1.15));
        let bass_drop_out = bass_p75 > 0.15 && bass_s[i] < bass_p50 * 0.62;
        let rms_drop_out = rms_p50 > 0.10 && rms_s[i] < rms_p50 * 0.68;

        let prev_rms = rms_s[i.saturating_sub(3)];
        let is_falling = rms_s[i] < prev_rms * 0.95 || rms_s[i] < rms_p50 * 0.92;

        if progress > 0.85 && (is_falling || bass_drop_out) {
            left_intro = true;
            labels[i] = SongPhase::Outro;
        } else if bass_strong && (rms_norm >= 0.55 || beat_s[i] >= 1.1) {
            left_intro = true;
            labels[i] = SongPhase::Drop;
        } else if !left_intro && (progress < 0.15 || i < 20) && (bass_norm < 0.45 || i < 6) {
            labels[i] = SongPhase::Intro;
        } else {
            left_intro = true;
            if bass_drop_out || rms_drop_out {
                labels[i] = SongPhase::Breakdown;
            } else {
                labels[i] = SongPhase::Verse;
            }
        }
    }

    // Pass 2: retrospective BuildUp labeling (rising brightness/mid-high or tightening rhythm
    // in the 4–12 s leading directly into a Drop, OR clear mid-high ramp with restrained bass).
    for i in 0..total_secs {
        if matches!(labels[i], SongPhase::Drop | SongPhase::Intro | SongPhase::Outro) {
            continue;
        }
        let drop_ahead = (1..=10)
            .any(|k| i + k < total_secs && labels[i + k] == SongPhase::Drop);
        let look_back = i.saturating_sub(4);
        let mh_rising = mh_s[i] > mh_s[look_back] + 0.05;
        let cent_rising = cent_s[i] > cent_s[look_back] + 180.0;
        let beat_tightening = beat_s[i] >= 1.8 && beat_s[i] > beat_s[look_back] * 1.15;
        let bass_restrained = bass_s[i] <= bass_p75 * 1.05;

        if bass_restrained
            && ((drop_ahead && (mh_rising || cent_rising || beat_tightening || mh_s[i] > mh_p50 * 1.08))
                || (mh_rising && (cent_rising || beat_tightening)))
        {
            labels[i] = SongPhase::BuildUp;
        }
    }

    // Pass 3: collapse into contiguous segments and absorb tiny noise islands (< 4 s, Drop < 3 s)
    let mut raw_segs: Vec<(usize, usize, SongPhase)> = Vec::new();
    let mut seg_start = 0usize;
    for i in 1..=total_secs {
        if i == total_secs || labels[i] != labels[seg_start] {
            raw_segs.push((seg_start, i, labels[seg_start]));
            seg_start = i;
        }
    }

    // Absorb tiny flicker segments into their left (or right) neighbor
    let mut cleaned: Vec<(usize, usize, SongPhase)> = Vec::new();
    for seg in raw_segs {
        let len = seg.1 - seg.0;
        let min_len = if seg.2 == SongPhase::Drop { 3 } else { 4 };
        if len < min_len {
            if let Some(prev) = cleaned.last_mut() {
                prev.1 = seg.1;
                continue;
            }
        }
        if let Some(prev) = cleaned.last_mut() {
            if prev.2 == seg.2 {
                prev.1 = seg.1;
                continue;
            }
        }
        cleaned.push(seg);
    }

    // Convert to millisecond-accurate `ProfileSegment`s with mean energy
    let seg_count = cleaned.len();
    let mut segments: Vec<ProfileSegment> = cleaned
        .into_iter()
        .enumerate()
        .map(|(idx, (s, e, phase))| {
            let start_ms = (s as u64) * 1000;
            let end_ms = if idx + 1 == seg_count || (e as u64) * 1000 >= duration_ms {
                duration_ms
            } else {
                (e as u64) * 1000
            };
            let slice = &rms_grid[s..e.min(total_secs)];
            let avg_energy = if slice.is_empty() {
                0.4
            } else {
                (slice.iter().sum::<f32>() / slice.len() as f32).clamp(0.0, 1.0)
            };
            ProfileSegment {
                start_ms,
                end_ms: end_ms.max(start_ms + 1),
                phase,
                avg_energy,
            }
        })
        .collect();

    // Pass 4: Snap every Drop transition boundary to the exact raw (unsmoothed) sample inside
    // `[-3000 ms, +1000 ms]` where `sub_bass + bass` (or `beat_density`) jumps sharply.
    snap_drop_boundaries_to_raw_samples(&mut segments, samples, duration_ms);

    segments
}

/// Refines `Drop` segment `start_ms` against raw unsmoothed ~4 Hz samples inside
/// `[approx_start - 3000 ms, approx_start + 1000 ms]`, eliminating smoothing lag while strictly
/// preserving non-overlapping, positive-duration segment boundaries.
fn snap_drop_boundaries_to_raw_samples(
    segments: &mut [ProfileSegment],
    samples: &[LearningSample],
    duration_ms: u64,
) {
    if segments.len() < 2 || samples.is_empty() {
        return;
    }

    let mut ordered: Vec<LearningSample> = samples.to_vec();
    ordered.sort_by_key(|s| s.pos_ms);

    let median_metric = |slice: &[&LearningSample], f: fn(&LearningSample) -> f32| -> f32 {
        if slice.is_empty() {
            return 0.0;
        }
        let mut vals: Vec<f32> = slice.iter().map(|s| f(s)).collect();
        vals.sort_by(|a, b| a.total_cmp(b));
        percentile(&vals, 0.50)
    };
    let raw_bass = |s: &LearningSample| s.sub_bass + s.bass;
    let raw_beat = |s: &LearningSample| s.beat_density;

    for idx in 1..segments.len() {
        if segments[idx].phase != SongPhase::Drop {
            continue;
        }

        let approx_start = segments[idx].start_ms;
        let prev_start = segments[idx - 1].start_ms;
        let drop_end = segments[idx].end_ms;

        let win_start = approx_start.saturating_sub(3000).max(prev_start);
        let win_end = approx_start
            .saturating_add(1000)
            .min(drop_end)
            .min(duration_ms);
        if win_start >= win_end {
            continue;
        }

        let window: Vec<&LearningSample> = ordered
            .iter()
            .filter(|s| s.pos_ms >= win_start && s.pos_ms <= win_end)
            .collect();
        if window.len() < 2 {
            continue;
        }

        // Pre-drop reference reliably before the search window (or earliest samples in window)
        let pre_lo = win_start.saturating_sub(2500).max(prev_start);
        let mut pre_samples: Vec<&LearningSample> = ordered
            .iter()
            .filter(|s| s.pos_ms >= pre_lo && s.pos_ms < win_start)
            .collect();
        if pre_samples.is_empty() {
            let take_n = (window.len() / 4).max(1);
            pre_samples.extend_from_slice(&window[..take_n]);
        }

        // Post-drop reference reliably inside the Drop segment after the search window
        let post_hi = win_end.saturating_add(3000).min(drop_end);
        let mut post_samples: Vec<&LearningSample> = ordered
            .iter()
            .filter(|s| s.pos_ms > win_end && s.pos_ms <= post_hi)
            .collect();
        if post_samples.is_empty() {
            post_samples = ordered
                .iter()
                .filter(|s| s.pos_ms >= approx_start.saturating_add(500) && s.pos_ms <= drop_end)
                .collect();
        }
        if post_samples.is_empty() {
            let from = (window.len() * 3) / 4;
            post_samples.extend_from_slice(&window[from..]);
        }

        let pre_bass = median_metric(&pre_samples, raw_bass);
        let post_bass = median_metric(&post_samples, raw_bass);
        let bass_delta = post_bass - pre_bass;

        let pre_beat = median_metric(&pre_samples, raw_beat);
        let post_beat = median_metric(&post_samples, raw_beat);
        let beat_delta = post_beat - pre_beat;

        let mut snapped_ms: Option<u64> = None;

        // Primary trigger: first raw sample in [-3000 ms, +1000 ms] with sharp `sub_bass + bass` jump
        if bass_delta > 0.16 {
            let jump_thresh = pre_bass + bass_delta * 0.45;
            let confirm_thresh = pre_bass + bass_delta * 0.30;
            for w_idx in 0..window.len() {
                let curr_b = raw_bass(window[w_idx]);
                if curr_b >= jump_thresh {
                    let sustained = w_idx + 1 >= window.len()
                        || raw_bass(window[w_idx + 1]) >= confirm_thresh;
                    if sustained {
                        snapped_ms = Some(window[w_idx].pos_ms);
                        break;
                    }
                }
            }
        }

        // Secondary trigger: sharp `beat_density` jump when bass contrast is flatter
        if snapped_ms.is_none() && beat_delta > 0.55 {
            let beat_thresh = pre_beat + beat_delta * 0.45;
            let confirm_thresh = pre_beat + beat_delta * 0.30;
            for w_idx in 0..window.len() {
                let curr_bd = raw_beat(window[w_idx]);
                if curr_bd >= beat_thresh {
                    let sustained = w_idx + 1 >= window.len()
                        || raw_beat(window[w_idx + 1]) >= confirm_thresh;
                    if sustained {
                        snapped_ms = Some(window[w_idx].pos_ms);
                        break;
                    }
                }
            }
        }

        if let Some(candidate_ms) = snapped_ms {
            // Strictly guarantee no overlaps and positive duration for both neighboring segments
            let min_allowed = prev_start.saturating_add(500);
            let max_allowed = drop_end.saturating_sub(1000);
            if min_allowed <= max_allowed {
                let final_ms = candidate_ms.clamp(min_allowed, max_allowed);
                if final_ms != approx_start {
                    debug!(
                        "Snapped Drop start_ms: {} ms -> {} ms (delta={} ms, pre_bass={:.2}, post_bass={:.2})",
                        approx_start,
                        final_ms,
                        final_ms as i64 - approx_start as i64,
                        pre_bass,
                        post_bass
                    );
                    segments[idx - 1].end_ms = final_ms;
                    segments[idx].start_ms = final_ms;

                    // Recompute avg_energy for both adjusted segments from raw samples
                    for adj_idx in [idx - 1, idx] {
                        let s_ms = segments[adj_idx].start_ms;
                        let e_ms = segments[adj_idx].end_ms;
                        let mut sum = 0.0f32;
                        let mut cnt = 0u32;
                        for smp in &ordered {
                            if smp.pos_ms >= s_ms && smp.pos_ms < e_ms {
                                sum += smp.rms;
                                cnt += 1;
                            }
                        }
                        if cnt > 0 {
                            segments[adj_idx].avg_energy = (sum / cnt as f32).clamp(0.0, 1.0);
                        }
                    }
                }
            }
        }
    }
}

/// Sanitizes a filename for `.luma` export (e.g. `"Darude - Sandstorm.luma"`).
pub fn suggested_luma_filename(artist: &str, title: &str) -> String {
    let clean = |s: &str| {
        s.trim()
            .chars()
            .map(|c| match c {
                '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
                c if c.is_control() => '_',
                other => other,
            })
            .collect::<String>()
    };
    let base = format!("{} - {}", clean(artist), clean(title));
    let trimmed = base.trim().trim_matches('.');
    if trimmed.is_empty() {
        "track_profile.luma".to_string()
    } else {
        format!("{trimmed}.luma")
    }
}

/// Parses either a single `TrackProfile` `.luma` JSON or a multi-track `TrackProfileBundle`.
pub fn parse_luma_json(raw: &str) -> Result<Vec<TrackProfile>, String> {
    if let Ok(single) = serde_json::from_str::<TrackProfile>(raw) {
        validate_track_profile(&single)?;
        return Ok(vec![single]);
    }
    if let Ok(bundle) = serde_json::from_str::<TrackProfileBundle>(raw) {
        if bundle.schema_version != LUMA_SCHEMA_VERSION {
            return Err(format!(
                "Nepodporovaná verze .luma balíčku: {} (očekáváno {})",
                bundle.schema_version, LUMA_SCHEMA_VERSION
            ));
        }
        if bundle.profiles.is_empty() {
            return Err("Vybraný .luma balíček neobsahuje žádné profily.".to_string());
        }
        for prof in &bundle.profiles {
            validate_track_profile(prof)?;
        }
        return Ok(bundle.profiles);
    }
    Err("Soubor není platný .luma UTF-8 JSON profil (schema_version: 1).".to_string())
}

/// Writes a single `.luma` profile to disk as pretty UTF-8 JSON.
pub fn write_single_luma_file(path: &Path, profile: &TrackProfile) -> Result<(), String> {
    validate_track_profile(profile)?;
    let json = serde_json::to_string_pretty(profile)
        .map_err(|e| format!("Chyba serializace .luma: {e}"))?;
    std::fs::write(path, json).map_err(|e| format!("Nelze uložit soubor {}: {e}", path.display()))
}

/// Writes a multi-track `.luma` bundle to disk as pretty UTF-8 JSON.
pub fn write_bundle_luma_file(path: &Path, profiles: Vec<TrackProfile>) -> Result<(), String> {
    let bundle = TrackProfileBundle {
        schema_version: LUMA_SCHEMA_VERSION,
        generator: generator_string(),
        profiles,
    };
    let json = serde_json::to_string_pretty(&bundle)
        .map_err(|e| format!("Chyba serializace .luma balíčku: {e}"))?;
    std::fs::write(path, json).map_err(|e| format!("Nelze uložit soubor {}: {e}", path.display()))
}

/// Native Windows Save File Dialog filtered to `*.luma` (UTF-8 JSON).
#[cfg(target_os = "windows")]
pub fn native_save_luma_dialog(default_filename: &str) -> Option<PathBuf> {
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::UI::Controls::Dialogs::{
        GetSaveFileNameW, OFN_EXPLORER, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST,
        OPENFILENAMEW,
    };

    let filter: Vec<u16> = "LumaFlow Profile (*.luma)\0*.luma\0All Files (*.*)\0*.*\0\0"
        .encode_utf16()
        .collect();
    let def_ext: Vec<u16> = "luma\0".encode_utf16().collect();
    let title: Vec<u16> = "Exportovat profil (.luma)\0".encode_utf16().collect();

    let mut file_buf = vec![0u16; 1024];
    let default_utf16: Vec<u16> = default_filename.encode_utf16().collect();
    let copy_len = default_utf16.len().min(file_buf.len() - 1);
    file_buf[..copy_len].copy_from_slice(&default_utf16[..copy_len]);

    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(file_buf.as_mut_ptr()),
        nMaxFile: file_buf.len() as u32,
        lpstrTitle: PCWSTR(title.as_ptr()),
        lpstrDefExt: PCWSTR(def_ext.as_ptr()),
        Flags: OFN_EXPLORER | OFN_PATHMUSTEXIST | OFN_OVERWRITEPROMPT | OFN_NOCHANGEDIR,
        ..Default::default()
    };

    let ok = unsafe { GetSaveFileNameW(&mut ofn).as_bool() };
    if !ok {
        return None;
    }
    let nul_pos = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
    let chosen = String::from_utf16_lossy(&file_buf[..nul_pos]);
    if chosen.trim().is_empty() {
        None
    } else {
        Some(PathBuf::from(chosen))
    }
}

/// Native Windows Open File Dialog filtered to `*.luma`.
#[cfg(target_os = "windows")]
pub fn native_open_luma_dialog() -> Option<PathBuf> {
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST,
        OPENFILENAMEW,
    };

    let filter: Vec<u16> = "LumaFlow Profile (*.luma)\0*.luma\0All Files (*.*)\0*.*\0\0"
        .encode_utf16()
        .collect();
    let title: Vec<u16> = "Importovat profil (.luma)\0".encode_utf16().collect();

    let mut file_buf = vec![0u16; 1024];
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(file_buf.as_mut_ptr()),
        nMaxFile: file_buf.len() as u32,
        lpstrTitle: PCWSTR(title.as_ptr()),
        Flags: OFN_EXPLORER | OFN_PATHMUSTEXIST | OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };

    let ok = unsafe { GetOpenFileNameW(&mut ofn).as_bool() };
    if !ok {
        return None;
    }
    let nul_pos = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
    let chosen = String::from_utf16_lossy(&file_buf[..nul_pos]);
    if chosen.trim().is_empty() {
        None
    } else {
        Some(PathBuf::from(chosen))
    }
}

#[cfg(not(target_os = "windows"))]
pub fn native_save_luma_dialog(_default_filename: &str) -> Option<PathBuf> {
    None
}

#[cfg(not(target_os = "windows"))]
pub fn native_open_luma_dialog() -> Option<PathBuf> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn luma_json_serialization_and_validation_roundtrip() {
        let profile = TrackProfile {
            schema_version: LUMA_SCHEMA_VERSION,
            generator: "LumaFlow 0.5.0".to_string(),
            track: TrackMeta {
                artist: "Darude".to_string(),
                title: "Sandstorm".to_string(),
                duration_ms: 225_000,
            },
            source_hint: Some("Spotify.exe".to_string()),
            segments: vec![
                ProfileSegment {
                    start_ms: 0,
                    end_ms: 18_000,
                    phase: SongPhase::Intro,
                    avg_energy: 0.32,
                },
                ProfileSegment {
                    start_ms: 18_000,
                    end_ms: 48_000,
                    phase: SongPhase::BuildUp,
                    avg_energy: 0.61,
                },
                ProfileSegment {
                    start_ms: 48_000,
                    end_ms: 140_000,
                    phase: SongPhase::Drop,
                    avg_energy: 0.92,
                },
                ProfileSegment {
                    start_ms: 140_000,
                    end_ms: 225_000,
                    phase: SongPhase::Outro,
                    avg_energy: 0.28,
                },
            ],
        };

        let json = serde_json::to_string_pretty(&profile).unwrap();
        let parsed = parse_luma_json(&json).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0], profile);

        // Look-ahead triggers Drop ~400ms before 48_000 ms
        let (phase_early, _) = lookup_phase_with_lookahead(&profile, 47_650).unwrap();
        assert_eq!(phase_early, SongPhase::Drop);

        // Invalid schema_version rejected
        let bad_schema = json.replace("\"schema_version\": 1", "\"schema_version\": 99");
        assert!(parse_luma_json(&bad_schema).is_err());
    }

    #[test]
    fn offline_global_normalization_segments_full_track_accurately() {
        let duration_ms = 180_000u64; // 3:00
        let mut rec = LearningRecorder::start(
            "Test Artist".to_string(),
            "Full Track".to_string(),
            duration_ms,
            Some("Spotify.exe".to_string()),
        );

        // Simulate 4 Hz sampling over 180 seconds:
        // 0..15s Intro, 15..50s Verse, 50..62s BuildUp, 62..105s Drop, 105..135s Breakdown,
        // 135..156s Verse, 156..180s Outro
        for tick in 0..(180 * 4) {
            let pos_ms = tick * 250;
            let s = pos_ms / 1000;
            let sample = if s < 15 {
                LearningSample {
                    pos_ms,
                    rms: 0.22,
                    sub_bass: 0.12,
                    bass: 0.14,
                    beat_density: 0.4,
                    mid_high: 0.24,
                    centroid: 900.0,
                }
            } else if s < 50 {
                LearningSample {
                    pos_ms,
                    rms: 0.46,
                    sub_bass: 0.40,
                    bass: 0.42,
                    beat_density: 1.8,
                    mid_high: 0.40,
                    centroid: 1400.0,
                }
            } else if s < 62 {
                let ramp = (s - 50) as f32 / 12.0;
                LearningSample {
                    pos_ms,
                    rms: 0.48 + ramp * 0.14,
                    sub_bass: 0.28,
                    bass: 0.30,
                    beat_density: 2.0 + ramp * 1.8,
                    mid_high: 0.42 + ramp * 0.38,
                    centroid: 1500.0 + ramp * 2400.0,
                }
            } else if s < 105 {
                LearningSample {
                    pos_ms,
                    rms: 0.78,
                    sub_bass: 0.85,
                    bass: 0.82,
                    beat_density: 2.1,
                    mid_high: 0.60,
                    centroid: 1900.0,
                }
            } else if s < 135 {
                LearningSample {
                    pos_ms,
                    rms: 0.54, // Loud vocals/synths, bass dropped out
                    sub_bass: 0.08,
                    bass: 0.12,
                    beat_density: 0.2,
                    mid_high: 0.62,
                    centroid: 2000.0,
                }
            } else if s < 156 {
                LearningSample {
                    pos_ms,
                    rms: 0.48,
                    sub_bass: 0.42,
                    bass: 0.44,
                    beat_density: 1.8,
                    mid_high: 0.42,
                    centroid: 1450.0,
                }
            } else {
                let fade = 1.0 - ((s - 156) as f32 / 24.0);
                LearningSample {
                    pos_ms,
                    rms: 0.35 * fade.max(0.05),
                    sub_bass: 0.15 * fade.max(0.05),
                    bass: 0.16 * fade.max(0.05),
                    beat_density: 0.0,
                    mid_high: 0.24 * fade.max(0.05),
                    centroid: 850.0,
                }
            };
            rec.record_sample(sample);
        }

        let profile = rec.finalize().expect("valid full recording should produce profile");
        let phases: Vec<SongPhase> = profile.segments.iter().map(|s| s.phase).collect();
        assert!(phases.contains(&SongPhase::Intro), "missing Intro in {phases:?}");
        assert!(phases.contains(&SongPhase::Verse), "missing Verse in {phases:?}");
        assert!(phases.contains(&SongPhase::BuildUp), "missing BuildUp in {phases:?}");
        assert!(phases.contains(&SongPhase::Drop), "missing Drop in {phases:?}");
        assert!(
            phases.contains(&SongPhase::Breakdown),
            "missing Breakdown in {phases:?}"
        );
        assert!(phases.contains(&SongPhase::Outro), "missing Outro in {phases:?}");
        assert_eq!(profile.segments.first().unwrap().start_ms, 0);
        assert_eq!(profile.segments.last().unwrap().end_ms, duration_ms);
    }

    #[test]
    fn guards_reject_seek_short_coverage_and_invalid_durations() {
        // 1. Seek guard: jumping forward by 12s taints recorder
        let mut seek_rec = LearningRecorder::start(
            "A".to_string(),
            "B".to_string(),
            180_000,
            Some("Spotify.exe".to_string()),
        );
        for tick in 0..40 {
            seek_rec.record_sample(LearningSample {
                pos_ms: tick * 250,
                rms: 0.5,
                sub_bass: 0.4,
                bass: 0.4,
                beat_density: 1.5,
                mid_high: 0.4,
                centroid: 1200.0,
            });
        }
        // Jump from ~10s to 25s
        seek_rec.record_sample(LearningSample {
            pos_ms: 25_000,
            rms: 0.5,
            sub_bass: 0.4,
            bass: 0.4,
            beat_density: 1.5,
            mid_high: 0.4,
            centroid: 1200.0,
        });
        assert!(seek_rec.is_tainted_by_seek());
        assert!(seek_rec.finalize().is_none());

        // 2. Coverage guard: only 30% of track recorded -> must NOT save
        let mut short_cov = LearningRecorder::start(
            "A".to_string(),
            "Partial".to_string(),
            200_000,
            Some("Spotify.exe".to_string()),
        );
        for tick in 0..(60 * 4) {
            short_cov.record_sample(LearningSample {
                pos_ms: tick * 250,
                rms: 0.5,
                sub_bass: 0.4,
                bass: 0.4,
                beat_density: 1.5,
                mid_high: 0.4,
                centroid: 1200.0,
            });
        }
        assert!(short_cov.coverage_ratio() < MIN_COVERAGE_RATIO);
        assert!(short_cov.finalize().is_none());

        // 3. Duration guards: < 60s and > 15 min rejected immediately
        let too_short = LearningRecorder::start("A".to_string(), "Short".to_string(), 45_000, None);
        assert!(!too_short.is_active());
        assert!(too_short.finalize().is_none());

        let too_long =
            LearningRecorder::start("A".to_string(), "Mix".to_string(), 20 * 60_000, None);
        assert!(!too_long.is_active());
        assert!(too_long.finalize().is_none());
    }

    #[test]
    fn smtc_source_whitelist_filters_native_vs_opt_in_browsers() {
        let mut settings = ProfileSettings::default();

        // Auto-learning is strictly opt-in (disabled by default)
        assert!(!settings.auto_learn_enabled);

        // Native players (Win32 exe & UWP AUMID) allowed by default
        assert!(is_smtc_source_allowed("Spotify.exe", &settings));
        assert!(is_smtc_source_allowed("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", &settings));
        assert!(is_smtc_source_allowed("Tidal.exe", &settings));
        assert!(is_smtc_source_allowed("AppleInc.AppleMusicWin_nzyj5cx40ttqa!App", &settings));
        assert!(is_smtc_source_allowed("foobar2000.exe", &settings));
        assert!(is_smtc_source_allowed("vlc.exe", &settings));

        // Browsers BLOCKED by default (opt-in = false)
        assert!(!settings.allow_browsers);
        assert!(!is_smtc_source_allowed("chrome.exe", &settings));
        assert!(!is_smtc_source_allowed("msedge.exe", &settings));
        assert!(!is_smtc_source_allowed("brave.exe", &settings));
        assert!(!is_smtc_source_allowed("firefox.exe", &settings));

        // Unknown random apps always blocked
        assert!(!is_smtc_source_allowed("Discord.exe", &settings));

        // Enable opt-in browser switch -> browsers become allowed
        settings.allow_browsers = true;
        assert!(is_smtc_source_allowed("chrome.exe", &settings));
        assert!(is_smtc_source_allowed("msedge.exe", &settings));
        assert!(is_smtc_source_allowed("brave.exe", &settings));
        assert!(is_smtc_source_allowed("firefox.exe", &settings));

        // Removing Spotify from native whitelist disables it cleanly
        settings
            .enabled_native_sources
            .retain(|s| !s.eq_ignore_ascii_case("Spotify.exe"));
        assert!(!is_smtc_source_allowed("Spotify.exe", &settings));
    }

    #[test]
    fn drop_boundary_snaps_within_300ms_of_sharp_bass_jump_after_gradual_buildup() {
        let duration_ms = 120_000u64; // 2:00 track
        let true_drop_ms = 52_750u64; // Sharp drop at an off-second boundary (52.75 s)

        let mut rec = LearningRecorder::start(
            "Precision Test".to_string(),
            "Gradual Buildup Sharp Drop".to_string(),
            duration_ms,
            Some("Spotify.exe".to_string()),
        );

        // 4 Hz raw sampling (every 250 ms):
        //   0.00 s .. 12.00 s : Intro (quiet)
        //  12.00 s .. 40.00 s : Verse (steady groove)
        //  40.00 s .. 52.75 s : Gradual BuildUp (rising mid_high, centroid & slight bass ramp, still restrained)
        //  52.75 s .. 92.00 s : Sharp Drop (immediate explosion in sub_bass + bass & rms)
        //  92.00 s .. 106.0 s : Breakdown (bass drops out)
        // 106.00 s .. 120.0 s : Outro (fade out)
        for tick in 0..(120 * 4) {
            let pos_ms = tick * 250;
            let sample = if pos_ms < 12_000 {
                LearningSample {
                    pos_ms,
                    rms: 0.20,
                    sub_bass: 0.10,
                    bass: 0.12,
                    beat_density: 0.3,
                    mid_high: 0.22,
                    centroid: 850.0,
                }
            } else if pos_ms < 40_000 {
                LearningSample {
                    pos_ms,
                    rms: 0.45,
                    sub_bass: 0.36,
                    bass: 0.38,
                    beat_density: 1.6,
                    mid_high: 0.38,
                    centroid: 1300.0,
                }
            } else if pos_ms < true_drop_ms {
                let ramp = (pos_ms - 40_000) as f32 / (true_drop_ms - 40_000) as f32;
                LearningSample {
                    pos_ms,
                    rms: 0.46 + ramp * 0.16,
                    sub_bass: 0.22 + ramp * 0.12,
                    bass: 0.24 + ramp * 0.14,
                    beat_density: 1.8 + ramp * 1.6,
                    mid_high: 0.42 + ramp * 0.40,
                    centroid: 1450.0 + ramp * 2500.0,
                }
            } else if pos_ms < 92_000 {
                LearningSample {
                    pos_ms,
                    rms: 0.84,
                    sub_bass: 0.90,
                    bass: 0.86,
                    beat_density: 2.2,
                    mid_high: 0.62,
                    centroid: 2000.0,
                }
            } else if pos_ms < 106_000 {
                LearningSample {
                    pos_ms,
                    rms: 0.48,
                    sub_bass: 0.08,
                    bass: 0.10,
                    beat_density: 0.2,
                    mid_high: 0.56,
                    centroid: 1850.0,
                }
            } else {
                let fade = 1.0 - (pos_ms - 106_000) as f32 / 14_000.0;
                LearningSample {
                    pos_ms,
                    rms: (0.34 * fade).max(0.04),
                    sub_bass: (0.14 * fade).max(0.03),
                    bass: (0.14 * fade).max(0.03),
                    beat_density: 0.0,
                    mid_high: (0.22 * fade).max(0.03),
                    centroid: 820.0,
                }
            };
            rec.record_sample(sample);
        }

        let profile = rec.finalize().expect("valid buildup+drop recording must produce profile");
        validate_track_profile(&profile).expect("snapped segments must remain valid without overlaps");

        // Ensure all segments are strictly contiguous with positive lengths
        for pair in profile.segments.windows(2) {
            assert_eq!(pair[0].end_ms, pair[1].start_ms, "segments must be contiguous");
            assert!(pair[0].start_ms < pair[0].end_ms);
            assert!(pair[1].start_ms < pair[1].end_ms);
        }

        let drop_seg = profile
            .segments
            .iter()
            .find(|s| s.phase == SongPhase::Drop)
            .expect("profile must contain a Drop segment");

        let error_ms = drop_seg.start_ms.abs_diff(true_drop_ms);
        assert!(
            error_ms <= 300,
            "Drop start_ms ({} ms) deviated by {} ms from true bass jump ({} ms); expected <= 300 ms",
            drop_seg.start_ms,
            error_ms,
            true_drop_ms
        );
    }
}
