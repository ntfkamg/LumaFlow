pub use crate::color::RgbColor;
use crate::reccobeats::ReccoAudioFeatures;
use crate::remote::RemoteSettings;
use crate::track_profile::{ProfileSettings, TrackProfileStore};
use crate::zero_hour::{ZeroHourConfig, ZeroHourDirector, ZeroHourStatus};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use tokio::sync::broadcast;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LightMode {
    #[default]
    Auto,
    BassOnly,
    Static,
    Party,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum EffectStyle {
    #[default]
    Auto,
    Magnitude,
    FrequencyBands,
    Energy,
    BeatPulse,
    Wavelength,
    KineticWave,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum BassStyle {
    #[default]
    Smooth,
    Pulse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MoodKind {
    #[default]
    Chill,
    Wild,
    Party,
    Euphoric,
    Dark,
    Energetic,
    Aggressive,
    Focus,
}

impl MoodKind {
    #[allow(dead_code)]
    pub fn label(&self) -> &'static str {
        match self {
            MoodKind::Chill => "Klidná",
            MoodKind::Wild => "Divoká",
            MoodKind::Party => "PAAAARTY",
            MoodKind::Euphoric => "Euforická",
            MoodKind::Dark => "Temná",
            MoodKind::Energetic => "Energická",
            MoodKind::Aggressive => "Agresivní",
            MoodKind::Focus => "Soustředění",
        }
    }

    pub fn default_palette(&self) -> Vec<RgbColor> {
        match self {
            MoodKind::Chill => vec![
                RgbColor::new(56, 189, 248),  // Sky cyan
                RgbColor::new(129, 140, 248), // Soft indigo
                RgbColor::new(45, 212, 191),  // Teal mist
                RgbColor::new(251, 191, 146), // Warm peach
            ],
            MoodKind::Wild => vec![
                RgbColor::new(255, 45, 117),  // Hot crimson pink
                RgbColor::new(0, 245, 212),   // Electric aqua
                RgbColor::new(255, 190, 11),  // Acid gold
                RgbColor::new(131, 56, 236),  // Vivid violet
            ],
            MoodKind::Party => vec![
                RgbColor::new(255, 0, 128),   // Club magenta
                RgbColor::new(0, 238, 255),   // Laser cyan
                RgbColor::new(160, 255, 0),   // Neon lime
                RgbColor::new(255, 102, 0),   // Solar orange
                RgbColor::new(138, 43, 226),  // Ultraviolet
            ],
            MoodKind::Euphoric => vec![
                RgbColor::new(244, 114, 182), // Rose glow
                RgbColor::new(192, 132, 252), // Radiant orchid
                RgbColor::new(56, 189, 248),  // Azure sky
                RgbColor::new(251, 191, 36),  // Golden sun
            ],
            MoodKind::Dark => vec![
                RgbColor::new(91, 33, 182),   // Deep amethyst
                RgbColor::new(30, 58, 138),   // Midnight cobalt
                RgbColor::new(190, 18, 60),   // Crimson shadow
                RgbColor::new(67, 56, 202),   // Twilight indigo
            ],
            MoodKind::Energetic => vec![
                RgbColor::new(255, 94, 58),   // Tangerine flame
                RgbColor::new(255, 204, 0),   // Bright amber
                RgbColor::new(236, 72, 153),  // Electric rose
                RgbColor::new(14, 165, 233),  // Crisp blue
            ],
            MoodKind::Aggressive => vec![
                RgbColor::new(255, 24, 36),   // Pure crimson
                RgbColor::new(255, 122, 0),   // Burning amber
                RgbColor::new(245, 245, 255), // Sharp white accent
                RgbColor::new(185, 28, 28),   // Deep scarlet
            ],
            MoodKind::Focus => vec![
                RgbColor::new(96, 165, 250),  // Calm sapphire
                RgbColor::new(167, 139, 250), // Gentle lavender
                RgbColor::new(52, 211, 153),  // Soft mint
                RgbColor::new(248, 180, 120), // Warm studio amber
            ],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SongPhase {
    Intro,
    #[default]
    Verse,
    BuildUp,
    Drop,
    Breakdown,
    Outro,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MoodState {
    pub mood: MoodKind,
    pub song_phase: SongPhase,
    pub phase_intensity: f32,
    pub directed_effect: EffectStyle,
    pub confidence: f32,
    pub estimated_bpm: f32,
    pub spectral_centroid_hz: f32,
    pub bass_dynamics: f32,
    pub palette: Vec<RgbColor>,
    pub transition_speed: f32,
    pub effect_style: String,
    pub engine_source: String,
    /// Track profile mode: "profile" (predictive .luma), "learning" (recording), or "live" (real-time)
    #[serde(default = "default_profile_mode")]
    pub profile_mode: String,
    pub is_override: bool,
}

fn default_profile_mode() -> String {
    "live".to_string()
}

impl Default for MoodState {
    fn default() -> Self {
        Self {
            mood: MoodKind::Chill,
            song_phase: SongPhase::Verse,
            phase_intensity: 0.45,
            directed_effect: EffectStyle::KineticWave,
            confidence: 0.78,
            estimated_bpm: 0.0,
            spectral_centroid_hz: 0.0,
            bass_dynamics: 0.0,
            palette: MoodKind::Chill.default_palette(),
            transition_speed: 0.35,
            effect_style: "Liquid Aurora".to_string(),
            engine_source: "heuristic".to_string(),
            profile_mode: "live".to_string(),
            is_override: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiModelStatus {
    /// "not_downloaded" | "downloading" | "ready" | "error"
    pub state: String,
    pub onnx_feature_enabled: bool,
    /// "onnx" when loaded & active, otherwise "heuristic"
    pub active_engine: String,
    pub file_name: String,
    pub model_path: String,
    pub models_dir: String,
    pub expected_size_mb: f32,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub file_size_bytes: Option<u64>,
    pub progress_percent: f32,
    pub error: Option<String>,
    pub model_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioAppSession {
    pub pid: u32,
    pub exe_name: String,
    pub display_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioTelemetry {
    /// [sub_bass (20-60Hz), bass (60-150Hz), mid (150-2500Hz), high (2500-16000Hz)]
    pub bands: [f32; 4],
    /// 64 log-spaced normalized FFT bins (0.0..=1.0) for 60 FPS canvas visualizer
    pub spectrum: Vec<f32>,
    /// AGC-normalized RMS (0.0..=1.0) for lively dynamic visuals
    pub rms: f32,
    /// Un-boosted raw time-domain RMS (0.0..=1.0) for accurate silence & outro detection
    pub raw_rms: f32,
    pub peak: f32,
    pub beat: bool,
    pub beat_intensity: f32,
    pub is_silent: bool,
    pub spectral_centroid_hz: f32,
    pub sample_rate: u32,
    pub device_name: String,
    /// "system" | "process" | "fallback"
    pub capture_mode: String,
    pub status_note: Option<String>,
    pub active: bool,
}

impl Default for AudioTelemetry {
    fn default() -> Self {
        Self {
            bands: [0.0; 4],
            spectrum: vec![0.0; 64],
            rms: 0.0,
            raw_rms: 0.0,
            peak: 0.0,
            beat: false,
            beat_intensity: 0.0,
            is_silent: true,
            spectral_centroid_hz: 0.0,
            sample_rate: 48_000,
            device_name: String::new(),
            capture_mode: "system".to_string(),
            status_note: None,
            active: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct MediaState {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub app_id: String,
    pub is_playing: bool,
    pub has_session: bool,
    pub thumbnail_data_url: Option<String>,
    pub dominant_palette: Vec<RgbColor>,
    /// Current playback position in seconds from Windows SMTC timeline (extrapolated while playing)
    #[serde(default)]
    pub position_secs: Option<f64>,
    /// Total track duration in seconds from Windows SMTC timeline
    #[serde(default)]
    pub duration_secs: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DriverConfig {
    Wled {
        ip: String,
        #[serde(default = "default_ddp_port")]
        port: u16,
        #[serde(default = "default_led_count")]
        led_count: u16,
        #[serde(default = "default_wled_fps")]
        fps: u8,
    },
    Hue {
        bridge_ip: String,
        #[serde(default)]
        username: String,
        #[serde(default)]
        client_key: String,
        #[serde(default)]
        application_id: String,
        #[serde(default)]
        entertainment_area_id: String,
        #[serde(default = "default_hue_channels")]
        channel_count: u8,
    },
    Aqara {
        ha_url: String,
        access_token: String,
        entity_id: String,
        #[serde(default = "default_aqara_interval_ms")]
        min_interval_ms: u64,
        #[serde(default = "default_aqara_transition_secs")]
        transition_secs: f32,
    },
    #[serde(rename = "hyperx")]
    HyperX {
        #[serde(default = "default_hyperx_columns")]
        columns: u16,
        #[serde(default = "default_hyperx_fps")]
        fps: u8,
    },
    #[serde(rename = "trust_gxt160")]
    TrustGxt160 {
        #[serde(default = "default_trust_gxt160_fps")]
        fps: u8,
    },
}

fn default_ddp_port() -> u16 {
    4048
}
fn default_led_count() -> u16 {
    60
}
fn default_wled_fps() -> u8 {
    60
}
fn default_hue_channels() -> u8 {
    4
}
fn default_aqara_interval_ms() -> u64 {
    1800
}
fn default_aqara_transition_secs() -> f32 {
    1.5
}
fn default_hyperx_columns() -> u16 {
    22
}
fn default_hyperx_fps() -> u8 {
    60
}
fn default_trust_gxt160_fps() -> u8 {
    crate::drivers::trust_gxt160::DEFAULT_SAFE_FPS
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceConfig {
    #[serde(default = "new_device_id")]
    pub id: String,
    pub name: String,
    #[serde(default = "default_zone")]
    pub zone: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub mode_override: Option<LightMode>,
    #[serde(default = "default_brightness")]
    pub brightness: f32,
    #[serde(default)]
    pub static_color: RgbColor,
    #[serde(default)]
    pub use_album_color: bool,
    #[serde(default)]
    pub bass_style: BassStyle,
    pub driver: DriverConfig,
}

fn new_device_id() -> String {
    Uuid::new_v4().to_string()
}
fn default_zone() -> String {
    "Main Room".to_string()
}
fn default_true() -> bool {
    true
}
fn default_brightness() -> f32 {
    0.85
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DeviceRuntimeStatus {
    pub id: String,
    pub connected: bool,
    pub status_text: String,
    pub last_error: Option<String>,
    pub fps_actual: f32,
    pub last_color: RgbColor,
    pub packets_sent: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    /// Master switch pausing/resuming live lighting output while keeping spectrum & SMTC active.
    /// Defaults to `false` (Idle / Off) on first launch so lights never activate unexpectedly.
    #[serde(default)]
    pub sync_enabled: bool,
    /// Persisted UI language ("cs" | "en"); `None` triggers first-run system locale detection.
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub global_mode: LightMode,
    /// None = Automatic (AI); Some(mood) = Manual mood override (Chill, Wild, Party, etc.)
    #[serde(default)]
    pub mood_override: Option<MoodKind>,
    /// Auto = mood-selected effect; or manual choice (Magnitude, FrequencyBands, Energy, BeatPulse, Wavelength, KineticWave)
    #[serde(default)]
    pub effect_style: EffectStyle,
    /// When true, strictly uses only extracted album palette colors (no artificial hue-shift or foreign neons)
    #[serde(default = "default_true")]
    pub palette_only: bool,
    /// When true (or automatically in PAAAARTY / Wild), gates WLED LED segments to black on beat & adds Hue contrast dip
    #[serde(default)]
    pub beat_blackout: bool,
    #[serde(default = "default_brightness")]
    pub global_brightness: f32,
    #[serde(default)]
    pub global_static_color: RgbColor,
    #[serde(default = "default_true")]
    pub global_use_album_color: bool,
    #[serde(default)]
    pub global_bass_style: BassStyle,
    #[serde(default = "default_sensitivity")]
    pub audio_sensitivity: f32,
    #[serde(default)]
    pub audio_device_name: Option<String>,
    /// Optional target PID for Windows 11 Process Loopback (None = capture entire system)
    #[serde(default)]
    pub audio_target_pid: Option<u32>,
    /// Optional target executable name (e.g. "Spotify.exe") for display & PID re-matching
    #[serde(default)]
    pub audio_target_app: Option<String>,
    #[serde(default)]
    pub onnx_model_path: Option<String>,
    /// Whitelist of SMTC sources allowed to record & play back predictive `.luma` track profiles
    #[serde(default)]
    pub profile_settings: ProfileSettings,
    /// Optional opt-in LAN remote control settings (defaults to enabled = false)
    #[serde(default)]
    pub remote_settings: RemoteSettings,
    /// Optional scheduled Zero Hour countdown & celebration light override (defaults to enabled = false)
    #[serde(default)]
    pub zero_hour_config: ZeroHourConfig,
    #[serde(default)]
    pub devices: Vec<DeviceConfig>,
}

fn default_sensitivity() -> f32 {
    1.15
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            sync_enabled: false,
            language: None,
            global_mode: LightMode::Auto,
            mood_override: None,
            effect_style: EffectStyle::Auto,
            palette_only: true,
            beat_blackout: false,
            global_brightness: 0.85,
            global_static_color: RgbColor::new(56, 189, 248),
            global_use_album_color: true,
            global_bass_style: BassStyle::Pulse,
            audio_sensitivity: 1.15,
            audio_device_name: None,
            audio_target_pid: None,
            audio_target_app: None,
            onnx_model_path: None,
            profile_settings: ProfileSettings::default(),
            remote_settings: RemoteSettings::default(),
            zero_hour_config: ZeroHourConfig::default(),
            devices: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReccoBeatsStatus {
    /// "idle" | "ok" | "cached" | "rate_limited" | "cooldown_429" | "unavailable"
    pub state: String,
    pub retry_after_secs: u64,
    pub message: Option<String>,
}

impl Default for ReccoBeatsStatus {
    fn default() -> Self {
        Self {
            state: "idle".to_string(),
            retry_after_secs: 0,
            message: None,
        }
    }
}

impl ReccoBeatsStatus {
    pub fn rate_limited(retry_after_secs: u64) -> Self {
        Self {
            state: "rate_limited".to_string(),
            retry_after_secs,
            message: Some(format!(
                "ReccoBeats API: paused to prevent overload (too many skips) — using local AI fallback (retry in {retry_after_secs}s)."
            )),
        }
    }

    pub fn cooldown_429(retry_after_secs: u64) -> Self {
        Self {
            state: "cooldown_429".to_string(),
            retry_after_secs,
            message: Some(format!(
                "ReccoBeats API: rate limit reached (429) — using local AI fallback (retry in {retry_after_secs}s)."
            )),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSnapshot {
    pub config: AppConfig,
    pub media: MediaState,
    pub mood: MoodState,
    pub ai_model_status: AiModelStatus,
    pub reccobeats_status: ReccoBeatsStatus,
    pub zero_hour_status: ZeroHourStatus,
    pub device_statuses: HashMap<String, DeviceRuntimeStatus>,
    pub audio_active: bool,
    pub audio_device: String,
    pub audio_capture_mode: String,
    pub audio_status_note: Option<String>,
}

pub const DEFAULT_AI_MODEL_FILENAME: &str = "mood_classifier.onnx";
pub const DEFAULT_AI_MODEL_URL: &str =
    "https://huggingface.co/Xenova/ast-finetuned-audioset-10-10-0.4593/resolve/main/onnx/model_quantized.onnx";
pub const DEFAULT_AI_MODEL_EXPECTED_MB: f32 = 86.0;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrackMoodHint {
    pub track_sig: String,
    pub mood: MoodKind,
    pub features: ReccoAudioFeatures,
    pub matched_title: String,
    pub matched_artist: String,
}

pub struct AppState {
    pub config: RwLock<AppConfig>,
    pub media: RwLock<MediaState>,
    pub mood: RwLock<MoodState>,
    pub track_mood_hint: RwLock<Option<TrackMoodHint>>,
    pub reccobeats_status: RwLock<ReccoBeatsStatus>,
    pub ai_model_status: RwLock<AiModelStatus>,
    pub profile_store: TrackProfileStore,
    pub zero_hour: ZeroHourDirector,
    pub device_statuses: RwLock<HashMap<String, DeviceRuntimeStatus>>,
    pub latest_audio: RwLock<AudioTelemetry>,
    pub audio_tx: broadcast::Sender<AudioTelemetry>,
    /// Signals connected LAN remote WebSocket clients to immediately push updated state
    pub remote_notify_tx: broadcast::Sender<()>,
    pub config_revision: AtomicU64,
    pub model_revision: AtomicU64,
    /// Becomes `true` only after persisted `config.json` has been loaded & confirmed at startup.
    pub sync_ready: AtomicBool,
    config_path: PathBuf,
    models_dir: PathBuf,
}

impl AppState {
    pub fn new() -> Arc<Self> {
        let base_dir = Self::resolve_app_data_dir();
        let config_path = base_dir.join("config.json");
        let models_dir = base_dir.join("models");
        let model_path = models_dir.join(DEFAULT_AI_MODEL_FILENAME);

        let loaded_from_disk = Self::load_config_from_disk(&config_path);
        let config = loaded_from_disk.unwrap_or_default();
        let (audio_tx, _) = broadcast::channel(32);
        let (remote_notify_tx, _) = broadcast::channel(32);

        let mut statuses = HashMap::new();
        for dev in &config.devices {
            statuses.insert(
                dev.id.clone(),
                DeviceRuntimeStatus {
                    id: dev.id.clone(),
                    connected: false,
                    status_text: if !config.sync_enabled {
                        "Idle / Off".to_string()
                    } else if dev.enabled {
                        "Inicializace".to_string()
                    } else {
                        "Pozastaveno".to_string()
                    },
                    ..Default::default()
                },
            );
        }

        let initial_model_status = Self::probe_model_status(&models_dir, &model_path, "heuristic");
        let profile_store = TrackProfileStore::load_default();

        let state = Arc::new(Self {
            config: RwLock::new(config),
            media: RwLock::new(MediaState::default()),
            mood: RwLock::new(MoodState::default()),
            track_mood_hint: RwLock::new(None),
            reccobeats_status: RwLock::new(ReccoBeatsStatus::default()),
            ai_model_status: RwLock::new(initial_model_status),
            profile_store,
            zero_hour: ZeroHourDirector::new(),
            device_statuses: RwLock::new(statuses),
            latest_audio: RwLock::new(AudioTelemetry::default()),
            audio_tx,
            remote_notify_tx,
            config_revision: AtomicU64::new(1),
            model_revision: AtomicU64::new(1),
            sync_ready: AtomicBool::new(false),
            config_path,
            models_dir,
        });
        // Mark startup config hydration complete so lighting workers may evaluate `sync_enabled`
        state.sync_ready.store(true, Ordering::Release);
        state
    }

    /// Returns `true` ONLY when startup config is confirmed AND user has `sync_enabled == true`.
    #[allow(dead_code)]
    pub fn is_sync_active(&self) -> bool {
        self.sync_ready.load(Ordering::Acquire) && self.config.read().sync_enabled
    }

    /// Returns `true` when lighting workers should be actively driving hardware:
    /// either normal music sync is active OR Zero Hour is actively in Countdown/Show override.
    pub fn should_drive_lights(&self) -> bool {
        if !self.sync_ready.load(Ordering::Acquire) {
            return false;
        }
        let cfg = self.config.read();
        cfg.sync_enabled || self.zero_hour.is_overriding(&cfg.zero_hour_config)
    }

    pub fn resolve_app_data_dir() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("LumaFlow")
    }

    pub fn models_dir(&self) -> PathBuf {
        self.models_dir.clone()
    }

    pub fn default_model_path(&self) -> PathBuf {
        self.models_dir.join(DEFAULT_AI_MODEL_FILENAME)
    }

    pub fn probe_model_status(
        models_dir: &PathBuf,
        model_path: &PathBuf,
        active_engine: &str,
    ) -> AiModelStatus {
        let file_size = std::fs::metadata(model_path).ok().map(|m| m.len());
        let exists = file_size.map(|s| s > 0).unwrap_or(false);
        AiModelStatus {
            state: if exists {
                "ready".to_string()
            } else {
                "not_downloaded".to_string()
            },
            onnx_feature_enabled: cfg!(feature = "onnx"),
            active_engine: active_engine.to_string(),
            file_name: DEFAULT_AI_MODEL_FILENAME.to_string(),
            model_path: model_path.display().to_string(),
            models_dir: models_dir.display().to_string(),
            expected_size_mb: DEFAULT_AI_MODEL_EXPECTED_MB,
            downloaded_bytes: file_size.unwrap_or(0),
            total_bytes: file_size.unwrap_or(0),
            file_size_bytes: file_size,
            progress_percent: if exists { 100.0 } else { 0.0 },
            error: None,
            model_url: DEFAULT_AI_MODEL_URL.to_string(),
        }
    }

    pub fn refresh_model_status_from_disk(&self) -> AiModelStatus {
        let current_engine = self.ai_model_status.read().active_engine.clone();
        let current_state = self.ai_model_status.read().state.clone();
        if current_state == "downloading" {
            return self.ai_model_status.read().clone();
        }
        let fresh = Self::probe_model_status(
            &self.models_dir,
            &self.default_model_path(),
            &current_engine,
        );
        *self.ai_model_status.write() = fresh.clone();
        fresh
    }

    fn load_config_from_disk(path: &PathBuf) -> Option<AppConfig> {
        let raw = std::fs::read_to_string(path).ok()?;
        serde_json::from_str::<AppConfig>(&raw).ok()
    }

    pub fn save_config(&self) -> Result<(), String> {
        let cfg = self.config.read().clone();
        if let Some(parent) = self.config_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed creating config dir: {e}"))?;
        }
        let json = serde_json::to_string_pretty(&cfg)
            .map_err(|e| format!("Failed serializing config: {e}"))?;
        std::fs::write(&self.config_path, json)
            .map_err(|e| format!("Failed writing config: {e}"))?;
        Ok(())
    }

    pub fn bump_config_revision(&self) -> u64 {
        self.config_revision.fetch_add(1, Ordering::SeqCst) + 1
    }

    pub fn current_config_revision(&self) -> u64 {
        self.config_revision.load(Ordering::SeqCst)
    }

    pub fn bump_model_revision(&self) -> u64 {
        self.model_revision.fetch_add(1, Ordering::SeqCst) + 1
    }

    pub fn current_model_revision(&self) -> u64 {
        self.model_revision.load(Ordering::SeqCst)
    }

    /// Notifies any connected LAN remote clients that state/config has changed.
    pub fn notify_remote_state(&self) {
        let _ = self.remote_notify_tx.send(());
    }

    pub fn update_device_status(&self, status: DeviceRuntimeStatus) {
        self.device_statuses
            .write()
            .insert(status.id.clone(), status);
    }

    pub fn snapshot(&self) -> AppSnapshot {
        let audio = self.latest_audio.read();
        let cfg = self.config.read().clone();
        let zero_hour_status = self.zero_hour.current_status(&cfg.zero_hour_config);
        AppSnapshot {
            config: cfg,
            media: self.media.read().clone(),
            mood: self.mood.read().clone(),
            ai_model_status: self.ai_model_status.read().clone(),
            reccobeats_status: self.reccobeats_status.read().clone(),
            zero_hour_status,
            device_statuses: self.device_statuses.read().clone(),
            audio_active: audio.active,
            audio_device: audio.device_name.clone(),
            audio_capture_mode: audio.capture_mode.clone(),
            audio_status_note: audio.status_note.clone(),
        }
    }
}
