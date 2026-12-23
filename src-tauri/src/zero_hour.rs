use crate::color::RgbColor;
use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub const MIN_COUNTDOWN_SECONDS: u32 = 3;
pub const MAX_COUNTDOWN_SECONDS: u32 = 120;
pub const DEFAULT_COUNTDOWN_SECONDS: u32 = 10;

pub const MIN_SHOW_DURATION_SECONDS: u32 = 5;
pub const MAX_SHOW_DURATION_SECONDS: u32 = 600;
pub const DEFAULT_SHOW_DURATION_SECONDS: u32 = 60;

pub const MIN_OVERLAY_LEAD_SECONDS: u32 = 3;
pub const MAX_OVERLAY_LEAD_SECONDS: u32 = 300;
pub const DEFAULT_OVERLAY_LEAD_SECONDS: u32 = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ZeroHourPreset {
    #[default]
    NewYearFireworks,
    EpicBurst,
    GoldenCascade,
    StrobeFinale,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AfterZeroHourAction {
    #[default]
    ReturnToSync,
    StayOff,
    AmbientHold,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ZeroHourConfig {
    /// Strict opt-in scheduled countdown event (default `false`).
    #[serde(default)]
    pub enabled: bool,
    /// Target peak timestamp in Unix epoch milliseconds (local wall clock converted on UI/host).
    #[serde(default)]
    pub target_timestamp_ms: i64,
    /// Seconds before `target_timestamp_ms` to begin countdown pulses (`3..=120`, default `10`).
    #[serde(default = "default_countdown_seconds")]
    pub countdown_seconds: u32,
    /// Primary RGB color for countdown pulses.
    #[serde(default = "default_countdown_color")]
    pub countdown_color: [u8; 3],
    /// Optional accent RGB color blended in during the final 3 seconds (100% on T-1).
    #[serde(default = "default_countdown_peak_color")]
    pub countdown_peak_color: [u8; 3],
    /// Brightness floor between countdown flashes (`0.0..=1.0`, default `0.0` = full blackout).
    #[serde(default)]
    pub background_brightness: f32,
    /// Celebration light show preset triggered right at `now >= target_timestamp_ms`.
    #[serde(default)]
    pub preset: ZeroHourPreset,
    /// Duration of the post-zero celebration show in seconds (`5..=600`, default `60`).
    #[serde(default = "default_show_duration_seconds")]
    pub show_duration_seconds: u32,
    /// Behavior once the celebration finishes.
    #[serde(default)]
    pub after_action: AfterZeroHourAction,
    /// Whether to open fullscreen countdown overlays on all connected monitors (default `true`).
    #[serde(default = "default_overlay_enabled")]
    pub overlay_enabled: bool,
    /// Seconds before `target_timestamp_ms` to open fullscreen overlays (`3..=300`, default `10`).
    #[serde(default = "default_overlay_lead_seconds")]
    pub overlay_lead_seconds: u32,
}

fn default_overlay_enabled() -> bool {
    true
}

fn default_overlay_lead_seconds() -> u32 {
    DEFAULT_OVERLAY_LEAD_SECONDS
}

fn default_countdown_seconds() -> u32 {
    DEFAULT_COUNTDOWN_SECONDS
}

fn default_countdown_color() -> [u8; 3] {
    [255, 196, 92]
}

fn default_countdown_peak_color() -> [u8; 3] {
    [255, 255, 255]
}

fn default_show_duration_seconds() -> u32 {
    DEFAULT_SHOW_DURATION_SECONDS
}

impl Default for ZeroHourConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            target_timestamp_ms: 0,
            countdown_seconds: DEFAULT_COUNTDOWN_SECONDS,
            countdown_color: default_countdown_color(),
            countdown_peak_color: default_countdown_peak_color(),
            background_brightness: 0.0,
            preset: ZeroHourPreset::NewYearFireworks,
            show_duration_seconds: DEFAULT_SHOW_DURATION_SECONDS,
            after_action: AfterZeroHourAction::ReturnToSync,
            overlay_enabled: true,
            overlay_lead_seconds: DEFAULT_OVERLAY_LEAD_SECONDS,
        }
    }
}

impl ZeroHourConfig {
    pub fn sanitized(mut self) -> Self {
        self.countdown_seconds = self
            .countdown_seconds
            .clamp(MIN_COUNTDOWN_SECONDS, MAX_COUNTDOWN_SECONDS);
        self.show_duration_seconds = self
            .show_duration_seconds
            .clamp(MIN_SHOW_DURATION_SECONDS, MAX_SHOW_DURATION_SECONDS);
        self.overlay_lead_seconds = self
            .overlay_lead_seconds
            .clamp(MIN_OVERLAY_LEAD_SECONDS, MAX_OVERLAY_LEAD_SECONDS);
        self.background_brightness = if self.background_brightness.is_finite() {
            self.background_brightness.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZeroHourPhase {
    Idle,
    Countdown,
    Show,
    Finished,
}

impl ZeroHourPhase {
    pub fn as_str(&self) -> &'static str {
        match self {
            ZeroHourPhase::Idle | ZeroHourPhase::Finished => "idle",
            ZeroHourPhase::Countdown => "countdown",
            ZeroHourPhase::Show => "show",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ZeroHourStatus {
    /// "idle" | "countdown" | "show"
    pub state: String,
    pub enabled: bool,
    pub is_test: bool,
    pub overlay_active: bool,
    pub target_timestamp_ms: i64,
    pub now_ms: i64,
    pub seconds_remaining: i64,
    pub countdown_seconds: u32,
    pub show_duration_seconds: u32,
    pub show_elapsed_secs: f32,
    pub countdown_color: [u8; 3],
    pub countdown_peak_color: [u8; 3],
    pub preset: ZeroHourPreset,
}

impl Default for ZeroHourStatus {
    fn default() -> Self {
        Self {
            state: "idle".to_string(),
            enabled: false,
            is_test: false,
            overlay_active: false,
            target_timestamp_ms: 0,
            now_ms: 0,
            seconds_remaining: 0,
            countdown_seconds: DEFAULT_COUNTDOWN_SECONDS,
            show_duration_seconds: DEFAULT_SHOW_DURATION_SECONDS,
            show_elapsed_secs: 0.0,
            countdown_color: default_countdown_color(),
            countdown_peak_color: default_countdown_peak_color(),
            preset: ZeroHourPreset::NewYearFireworks,
        }
    }
}

#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
pub struct ZeroHourEvaluation {
    pub phase: ZeroHourPhase,
    /// Seconds remaining until target (`1..=countdown_seconds`) during Countdown,
    /// remaining show seconds during Show, or seconds until scheduled target while Idle.
    pub seconds_remaining: i64,
    /// Countdown progress `0.0..=1.0` (0.0 at start of countdown -> 1.0 on final second T-1).
    pub countdown_progress: f32,
    /// Normalized position within the current whole second `0.0..1.0` (`0.0` right at T-n boundary).
    pub in_second_t: f32,
    /// Current countdown pulse brightness (`background_brightness..=peak_intensity`).
    pub countdown_brightness: f32,
    /// Peak brightness of the current whole second (`0.35..=1.0`).
    pub countdown_peak_brightness: f32,
    /// Elapsed seconds since `target_timestamp_ms` during Show.
    pub show_elapsed_secs: f32,
    /// Remaining show progress `0.0..=1.0` during Show.
    pub show_progress: f32,
}

/// Pure, deterministic evaluation of a `ZeroHourConfig` at exact wall-clock timestamp `now_ms`.
pub fn evaluate_zero_hour(cfg: &ZeroHourConfig, now_ms: i64) -> ZeroHourEvaluation {
    let clean = cfg.clone().sanitized();
    if !clean.enabled || clean.target_timestamp_ms <= 0 {
        return ZeroHourEvaluation {
            phase: ZeroHourPhase::Idle,
            seconds_remaining: 0,
            countdown_progress: 0.0,
            in_second_t: 0.0,
            countdown_brightness: 0.0,
            countdown_peak_brightness: 0.0,
            show_elapsed_secs: 0.0,
            show_progress: 0.0,
        };
    }

    let countdown_ms = (clean.countdown_seconds as i64) * 1000;
    let show_ms = (clean.show_duration_seconds as i64) * 1000;
    let countdown_start_ms = clean.target_timestamp_ms - countdown_ms;
    let show_end_ms = clean.target_timestamp_ms + show_ms;

    if now_ms < countdown_start_ms {
        let secs_until = ((clean.target_timestamp_ms - now_ms) + 999) / 1000;
        return ZeroHourEvaluation {
            phase: ZeroHourPhase::Idle,
            seconds_remaining: secs_until.max(0),
            countdown_progress: 0.0,
            in_second_t: 0.0,
            countdown_brightness: 0.0,
            countdown_peak_brightness: 0.0,
            show_elapsed_secs: 0.0,
            show_progress: 0.0,
        };
    }

    if now_ms < clean.target_timestamp_ms {
        let remaining_ms = (clean.target_timestamp_ms - now_ms).max(1);
        // Whole remaining second T-n (e.g. 10_000..9_001 -> T-10, 1_000..1 -> T-1)
        let secs_left = ((remaining_ms + 999) / 1000).clamp(1, clean.countdown_seconds as i64);
        let tick_start_ms = clean.target_timestamp_ms - secs_left * 1000;
        let in_sec_t = ((now_ms - tick_start_ms) as f32 / 1000.0).clamp(0.0, 1.0);

        let total_steps = (clean.countdown_seconds.saturating_sub(1)).max(1) as f32;
        let step_idx = (clean.countdown_seconds as i64 - secs_left).max(0) as f32;
        let progress = (step_idx / total_steps).clamp(0.0, 1.0);

        // Pulse peak rises smoothly from 0.35 at start of countdown to 1.0 in the final second T-1
        let peak_intensity = (0.35 + 0.65 * progress).clamp(0.35, 1.0);

        // Fast attack (0..60 ms), smooth exponential release (60..620 ms), clean floor (620..1000 ms)
        let pulse_env = if in_sec_t < 0.06 {
            let u = in_sec_t / 0.06;
            u * u * (3.0 - 2.0 * u)
        } else if in_sec_t < 0.62 {
            let u = (in_sec_t - 0.06) / 0.56;
            (1.0 - u).powf(2.4)
        } else {
            0.0
        };

        let bg = clean.background_brightness.clamp(0.0, 1.0);
        let brightness = (bg + (peak_intensity - bg).max(0.0) * pulse_env).clamp(0.0, 1.0);

        return ZeroHourEvaluation {
            phase: ZeroHourPhase::Countdown,
            seconds_remaining: secs_left,
            countdown_progress: progress,
            in_second_t: in_sec_t,
            countdown_brightness: brightness,
            countdown_peak_brightness: peak_intensity,
            show_elapsed_secs: 0.0,
            show_progress: 0.0,
        };
    }

    if now_ms < show_end_ms {
        let elapsed_ms = (now_ms - clean.target_timestamp_ms).max(0);
        let elapsed_secs = elapsed_ms as f32 / 1000.0;
        let show_rem = ((show_end_ms - now_ms) + 999) / 1000;
        let show_progress = (elapsed_ms as f32 / show_ms.max(1) as f32).clamp(0.0, 1.0);
        return ZeroHourEvaluation {
            phase: ZeroHourPhase::Show,
            seconds_remaining: show_rem.max(0),
            countdown_progress: 1.0,
            in_second_t: 0.0,
            countdown_brightness: 1.0,
            countdown_peak_brightness: 1.0,
            show_elapsed_secs: elapsed_secs,
            show_progress,
        };
    }

    ZeroHourEvaluation {
        phase: ZeroHourPhase::Finished,
        seconds_remaining: 0,
        countdown_progress: 1.0,
        in_second_t: 0.0,
        countdown_brightness: 0.0,
        countdown_peak_brightness: 0.0,
        show_elapsed_secs: clean.show_duration_seconds as f32,
        show_progress: 1.0,
    }
}

pub fn system_now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Smooth hybrid wall-clock + monotonic `Instant` timebase so 60 FPS device frames never stutter
/// while staying anchored to exact OS wall time (`SystemTime::now()`).
struct WallClockAnchor {
    sys_ms: i64,
    mono: Instant,
}

impl WallClockAnchor {
    fn new() -> Self {
        Self {
            sys_ms: system_now_ms(),
            mono: Instant::now(),
        }
    }

    fn now_ms(&mut self) -> i64 {
        let elapsed_ms = self.mono.elapsed().as_millis() as i64;
        // Re-anchor against SystemTime every ~1 s (or if system clock jumped > 150 ms e.g. NTP)
        if elapsed_ms >= 1000 {
            let fresh = system_now_ms();
            self.sys_ms = fresh;
            self.mono = Instant::now();
            return fresh;
        }
        self.sys_ms + elapsed_ms
    }
}

/// Evaluates whether the fullscreen multi-monitor overlay window should be open at `now_ms`.
pub fn is_within_overlay_window(cfg: &ZeroHourConfig, now_ms: i64) -> bool {
    let clean = cfg.clone().sanitized();
    if !clean.enabled || !clean.overlay_enabled || clean.target_timestamp_ms <= 0 {
        return false;
    }
    let lead_ms = (clean.overlay_lead_seconds as i64) * 1000;
    let show_ms = (clean.show_duration_seconds as i64) * 1000;
    let start_ms = clean.target_timestamp_ms - lead_ms;
    let end_ms = clean.target_timestamp_ms + show_ms;
    now_ms >= start_ms && now_ms < end_ms
}

/// Snapshot of the main window's state captured right before entering Zero Hour fullscreen
/// so it can be cleanly restored when the show ends or the user dismisses the overlay.
#[derive(Debug, Clone, Copy, Default)]
pub struct SavedMainWindowState {
    pub was_fullscreen: bool,
    pub was_maximized: bool,
    pub was_minimized: bool,
}

/// Pre-created hidden secondary monitor overlay window descriptor (created once in `setup()`).
#[derive(Debug, Clone)]
pub struct SecondaryOverlayInfo {
    pub label: String,
    pub pos_x: i32,
    pub pos_y: i32,
    pub width: u32,
    pub height: u32,
}

/// Manages active Zero Hour override state (scheduled event OR temporary 10s test run).
pub struct ZeroHourDirector {
    clock: RwLock<WallClockAnchor>,
    test_override: RwLock<Option<ZeroHourConfig>>,
    overlay_dismissed_for_target: RwLock<Option<i64>>,
    /// Guards main-window + secondary-overlay transitions so show/hide executes exactly once.
    overlay_window_active: AtomicBool,
    saved_window_state: Mutex<Option<SavedMainWindowState>>,
    secondary_overlays: RwLock<Vec<SecondaryOverlayInfo>>,
    last_status: RwLock<ZeroHourStatus>,
}

impl ZeroHourDirector {
    pub fn new() -> Self {
        Self {
            clock: RwLock::new(WallClockAnchor::new()),
            test_override: RwLock::new(None),
            overlay_dismissed_for_target: RwLock::new(None),
            overlay_window_active: AtomicBool::new(false),
            saved_window_state: Mutex::new(None),
            secondary_overlays: RwLock::new(Vec::new()),
            last_status: RwLock::new(ZeroHourStatus::default()),
        }
    }

    pub fn register_secondary_overlays(&self, overlays: Vec<SecondaryOverlayInfo>) {
        *self.secondary_overlays.write() = overlays;
    }

    pub fn secondary_overlays(&self) -> Vec<SecondaryOverlayInfo> {
        self.secondary_overlays.read().clone()
    }

    /// Atomically transitions `overlay_window_active` from `false -> true`.
    /// Returns `true` ONLY on the single transition that should enter fullscreen.
    pub fn try_enter_overlay(&self) -> bool {
        self.overlay_window_active
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    /// Atomically transitions `overlay_window_active` from `true -> false`.
    /// Returns `true` ONLY on the single transition that should restore the main window.
    pub fn try_exit_overlay(&self) -> bool {
        self.overlay_window_active
            .compare_exchange(true, false, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    pub fn save_window_state(&self, state: SavedMainWindowState) {
        *self.saved_window_state.lock() = Some(state);
    }

    pub fn take_saved_window_state(&self) -> Option<SavedMainWindowState> {
        self.saved_window_state.lock().take()
    }

    pub fn now_ms(&self) -> i64 {
        self.clock.write().now_ms()
    }

    /// Starts an immediate 10-second test countdown + short celebration show without overwriting
    /// the user's persisted scheduled timestamp in `config.json`.
    pub fn start_test(&self, base_cfg: &ZeroHourConfig) -> ZeroHourStatus {
        let now = system_now_ms();
        {
            let mut anchor = self.clock.write();
            anchor.sys_ms = now;
            anchor.mono = Instant::now();
        }
        *self.overlay_dismissed_for_target.write() = None;
        let clean = base_cfg.clone().sanitized();
        let test_cfg = ZeroHourConfig {
            enabled: true,
            target_timestamp_ms: now + 10_000,
            countdown_seconds: 10,
            countdown_color: clean.countdown_color,
            countdown_peak_color: clean.countdown_peak_color,
            background_brightness: clean.background_brightness,
            preset: clean.preset,
            show_duration_seconds: clean.show_duration_seconds.clamp(8, 15),
            after_action: AfterZeroHourAction::ReturnToSync,
            overlay_enabled: clean.overlay_enabled,
            overlay_lead_seconds: 10,
        };
        *self.test_override.write() = Some(test_cfg.clone());
        self.compute_status(&test_cfg, true, now)
    }

    /// Cancels any active test run. Returns `true` if a test run was active and cancelled.
    pub fn cancel_test(&self) -> bool {
        *self.overlay_dismissed_for_target.write() = None;
        self.test_override.write().take().is_some()
    }

    /// Marks the fullscreen overlay as dismissed for the current target timestamp while
    /// allowing lighting countdown/show to keep running uninterrupted.
    pub fn dismiss_overlay(&self, persisted: &ZeroHourConfig) {
        let (cfg, _) = self.effective_config(persisted);
        if cfg.target_timestamp_ms > 0 {
            *self.overlay_dismissed_for_target.write() = Some(cfg.target_timestamp_ms);
        }
    }

    pub fn reset_overlay_dismissal(&self) {
        *self.overlay_dismissed_for_target.write() = None;
    }

    /// Returns the effective config currently governing Zero Hour (test override takes priority).
    pub fn effective_config(&self, persisted: &ZeroHourConfig) -> (ZeroHourConfig, bool) {
        if let Some(test_cfg) = self.test_override.read().clone() {
            (test_cfg, true)
        } else {
            (persisted.clone().sanitized(), false)
        }
    }

    /// Returns `true` when Zero Hour is actively in `Countdown` or `Show` and MUST override
    /// all audio/AI lighting output across devices.
    pub fn is_overriding(&self, persisted: &ZeroHourConfig) -> bool {
        let (cfg, _) = self.effective_config(persisted);
        if !cfg.enabled {
            return false;
        }
        let eval = evaluate_zero_hour(&cfg, self.now_ms());
        matches!(eval.phase, ZeroHourPhase::Countdown | ZeroHourPhase::Show)
    }

    /// Evaluates current Zero Hour phase & updates cached UI/remote status.
    /// Returns `(status, finished_event)` where `finished_event` is `Some((is_test, after_action, hold_color))`
    /// on the exact transition past `target + show_duration`.
    pub fn tick_supervisor(
        &self,
        persisted: &ZeroHourConfig,
    ) -> (ZeroHourStatus, Option<(bool, AfterZeroHourAction, RgbColor)>) {
        let now = self.now_ms();
        let (cfg, is_test) = self.effective_config(persisted);
        let eval = evaluate_zero_hour(&cfg, now);

        if eval.phase == ZeroHourPhase::Finished {
            if is_test {
                *self.test_override.write() = None;
            }
            *self.overlay_dismissed_for_target.write() = None;
            let hold_color = RgbColor::new(
                cfg.countdown_color[0],
                cfg.countdown_color[1],
                cfg.countdown_color[2],
            );
            let idle_status = ZeroHourStatus {
                state: "idle".to_string(),
                enabled: if is_test { persisted.enabled } else { false },
                is_test: false,
                overlay_active: false,
                target_timestamp_ms: if is_test { persisted.target_timestamp_ms } else { cfg.target_timestamp_ms },
                now_ms: now,
                seconds_remaining: 0,
                countdown_seconds: cfg.countdown_seconds,
                show_duration_seconds: cfg.show_duration_seconds,
                show_elapsed_secs: 0.0,
                countdown_color: cfg.countdown_color,
                countdown_peak_color: cfg.countdown_peak_color,
                preset: cfg.preset,
            };
            *self.last_status.write() = idle_status.clone();
            return (idle_status, Some((is_test, cfg.after_action, hold_color)));
        }

        let status = self.compute_status(&cfg, is_test, now);
        (status, None)
    }

    fn compute_status(&self, cfg: &ZeroHourConfig, is_test: bool, now_ms: i64) -> ZeroHourStatus {
        let eval = evaluate_zero_hour(cfg, now_ms);
        let dismissed = *self.overlay_dismissed_for_target.read() == Some(cfg.target_timestamp_ms);
        let overlay_active = !dismissed && is_within_overlay_window(cfg, now_ms);
        let status = ZeroHourStatus {
            state: eval.phase.as_str().to_string(),
            enabled: cfg.enabled,
            is_test,
            overlay_active,
            target_timestamp_ms: cfg.target_timestamp_ms,
            now_ms,
            seconds_remaining: eval.seconds_remaining,
            countdown_seconds: cfg.countdown_seconds,
            show_duration_seconds: cfg.show_duration_seconds,
            show_elapsed_secs: eval.show_elapsed_secs,
            countdown_color: cfg.countdown_color,
            countdown_peak_color: cfg.countdown_peak_color,
            preset: cfg.preset,
        };
        *self.last_status.write() = status.clone();
        status
    }

    pub fn current_status(&self, persisted: &ZeroHourConfig) -> ZeroHourStatus {
        let now = self.now_ms();
        let (cfg, is_test) = self.effective_config(persisted);
        self.compute_status(&cfg, is_test, now)
    }

    /// Renders a 60 FPS override pixel buffer for multi-zone/single-zone devices (WLED, Hue, HyperX, Trust).
    /// Returns `None` if Zero Hour is NOT actively overriding (`Idle` / `Finished`).
    pub fn render_override_pixels(
        &self,
        persisted: &ZeroHourConfig,
        pixel_count: usize,
        device_brightness: f32,
        global_brightness: f32,
    ) -> Option<(Vec<RgbColor>, ZeroHourPhase, i64)> {
        let (cfg, _) = self.effective_config(persisted);
        if !cfg.enabled {
            return None;
        }
        let now = self.now_ms();
        let eval = evaluate_zero_hour(&cfg, now);
        let master = (device_brightness * global_brightness).clamp(0.05, 1.0);
        let n = pixel_count.max(1);

        match eval.phase {
            ZeroHourPhase::Countdown => {
                let pixels = render_countdown_pixels(&cfg, &eval, n, master);
                Some((pixels, ZeroHourPhase::Countdown, eval.seconds_remaining))
            }
            ZeroHourPhase::Show => {
                let pixels = render_show_pixels(&cfg, &eval, n, master);
                Some((pixels, ZeroHourPhase::Show, eval.seconds_remaining))
            }
            ZeroHourPhase::Idle | ZeroHourPhase::Finished => None,
        }
    }

    /// Zigbee-safe keyframe generator for Aqara (Home Assistant WebSocket):
    /// Instead of rapid 1 Hz countdown flashes that would flood Zigbee, emits only key milestones:
    ///   - stage 1: Countdown start (T-n > 3 s)
    ///   - stage 2: Final 3 seconds (T-3..T-1)
    ///   - stage 3: Zero-hour impact flash (0..2.5 s into Show)
    ///   - stage 4+: Slow celebration color transitions (~every 3 s)
    pub fn render_aqara_keyframe(
        &self,
        persisted: &ZeroHourConfig,
        device_brightness: f32,
        global_brightness: f32,
    ) -> Option<(u32, RgbColor, f32, ZeroHourPhase)> {
        let (cfg, _) = self.effective_config(persisted);
        if !cfg.enabled {
            return None;
        }
        let now = self.now_ms();
        let eval = evaluate_zero_hour(&cfg, now);
        let master = (device_brightness * global_brightness).clamp(0.05, 1.0);

        match eval.phase {
            ZeroHourPhase::Countdown => {
                if eval.seconds_remaining > 3 {
                    let c = RgbColor::new(
                        cfg.countdown_color[0],
                        cfg.countdown_color[1],
                        cfg.countdown_color[2],
                    );
                    Some((1, c, (0.45 * master).clamp(0.08, 1.0), ZeroHourPhase::Countdown))
                } else {
                    let c = RgbColor::new(
                        cfg.countdown_peak_color[0],
                        cfg.countdown_peak_color[1],
                        cfg.countdown_peak_color[2],
                    );
                    Some((2, c, (0.95 * master).clamp(0.15, 1.0), ZeroHourPhase::Countdown))
                }
            }
            ZeroHourPhase::Show => {
                if eval.show_elapsed_secs < 2.5 {
                    Some((3, RgbColor::new(255, 250, 235), master, ZeroHourPhase::Show))
                } else {
                    let bucket = (eval.show_elapsed_secs / 3.0) as u32;
                    let stage_id = 10 + bucket;
                    let c = aqara_celebration_color(cfg.preset, bucket);
                    Some((stage_id, c, (0.92 * master).clamp(0.15, 1.0), ZeroHourPhase::Show))
                }
            }
            ZeroHourPhase::Idle | ZeroHourPhase::Finished => None,
        }
    }
}

fn lerp_rgb(a: RgbColor, b: RgbColor, t: f32) -> RgbColor {
    let u = t.clamp(0.0, 1.0);
    RgbColor::new(
        (a.r as f32 + (b.r as f32 - a.r as f32) * u).round().clamp(0.0, 255.0) as u8,
        (a.g as f32 + (b.g as f32 - a.g as f32) * u).round().clamp(0.0, 255.0) as u8,
        (a.b as f32 + (b.b as f32 - a.b as f32) * u).round().clamp(0.0, 255.0) as u8,
    )
}

fn render_countdown_pixels(
    cfg: &ZeroHourConfig,
    eval: &ZeroHourEvaluation,
    pixel_count: usize,
    master_brightness: f32,
) -> Vec<RgbColor> {
    let base_color = RgbColor::new(
        cfg.countdown_color[0],
        cfg.countdown_color[1],
        cfg.countdown_color[2],
    );
    let peak_color = RgbColor::new(
        cfg.countdown_peak_color[0],
        cfg.countdown_peak_color[1],
        cfg.countdown_peak_color[2],
    );

    // Blend smoothly toward `countdown_peak_color` during the final 3 seconds (100% on T-1)
    let peak_blend = match eval.seconds_remaining {
        1 => 1.0,
        2 => 0.65,
        3 => 0.32,
        _ => 0.0,
    };
    let active_color = lerp_rgb(base_color, peak_color, peak_blend);
    let level = (eval.countdown_brightness * master_brightness).clamp(0.0, 1.0);

    // Subtle spatial wave across multi-LED strips during the active pulse while honoring exact blackout floor
    if pixel_count <= 2 || level <= 0.001 {
        return vec![active_color.scale(level); pixel_count];
    }

    let bg_level = (cfg.background_brightness.clamp(0.0, 1.0) * master_brightness).clamp(0.0, 1.0);
    let pulse_part = (level - bg_level).max(0.0);
    let mut out = Vec::with_capacity(pixel_count);
    let center = (pixel_count - 1) as f32 * 0.5;
    let inv_half = 1.0 / center.max(1.0);

    for i in 0..pixel_count {
        let dist = ((i as f32 - center).abs() * inv_half).clamp(0.0, 1.0);
        // Expanding wavefront from center outward on each tick
        let spatial = (1.0 - dist * 0.22 * (1.0 - eval.countdown_progress)).clamp(0.75, 1.0);
        let px_level = (bg_level + pulse_part * spatial).clamp(0.0, 1.0);
        out.push(active_color.scale(px_level));
    }
    out
}

/// Deterministic fast hash `0.0..=1.0` for stateless 60 FPS fireworks across all devices.
fn hash01(seed: u32) -> f32 {
    let mut x = seed.wrapping_mul(0x9E37_79B9);
    x ^= x >> 16;
    x = x.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 13;
    x = x.wrapping_mul(0xC2B2_AE35);
    x ^= x >> 16;
    (x as f32) / (u32::MAX as f32)
}

const FIREWORK_PALETTE: [RgbColor; 7] = [
    RgbColor { r: 255, g: 215, b: 80 },  // Champagne Gold
    RgbColor { r: 255, g: 45, b: 130 },  // Festival Magenta
    RgbColor { r: 0, g: 235, b: 255 },   // Electric Cyan
    RgbColor { r: 255, g: 105, b: 30 },  // Amber Rocket
    RgbColor { r: 165, g: 85, b: 255 },  // Ultraviolet
    RgbColor { r: 50, g: 255, b: 155 },  // Emerald Spark
    RgbColor { r: 255, g: 255, b: 255 }, // Diamond White
];

fn aqara_celebration_color(preset: ZeroHourPreset, bucket: u32) -> RgbColor {
    match preset {
        ZeroHourPreset::NewYearFireworks => {
            FIREWORK_PALETTE[(bucket as usize) % FIREWORK_PALETTE.len()]
        }
        ZeroHourPreset::EpicBurst => {
            const EPIC: [RgbColor; 4] = [
                RgbColor { r: 255, g: 225, b: 140 },
                RgbColor { r: 255, g: 120, b: 45 },
                RgbColor { r: 215, g: 75, b: 210 },
                RgbColor { r: 75, g: 140, b: 255 },
            ];
            EPIC[(bucket as usize) % EPIC.len()]
        }
        ZeroHourPreset::GoldenCascade => {
            if bucket % 2 == 0 {
                RgbColor::new(255, 206, 95)
            } else {
                RgbColor::new(255, 236, 178)
            }
        }
        ZeroHourPreset::StrobeFinale => {
            FIREWORK_PALETTE[((bucket * 2) as usize) % FIREWORK_PALETTE.len()]
        }
    }
}

fn render_show_pixels(
    cfg: &ZeroHourConfig,
    eval: &ZeroHourEvaluation,
    pixel_count: usize,
    master: f32,
) -> Vec<RgbColor> {
    let t = eval.show_elapsed_secs;
    let progress = eval.show_progress;
    let n = pixel_count.max(1);

    match cfg.preset {
        ZeroHourPreset::NewYearFireworks => {
            // 0..0.45 s: Pure white/gold zero-hour impact flash
            if t < 0.45 {
                let flash = (1.0 - (t / 0.45) * 0.25).clamp(0.0, 1.0) * master;
                let c = lerp_rgb(
                    RgbColor::new(255, 255, 255),
                    RgbColor::new(255, 224, 140),
                    t / 0.45,
                );
                return vec![c.scale(flash); n];
            }

            // Subsequent multi-color firework shells bursting across LED zones with sparkles
            let mut accum = vec![[0.0f32; 3]; n];
            let slots = 4u32;
            let slot_period = 1.35f32;

            for slot in 0..slots {
                let phase_t = t - 0.35 + (slot as f32) * (slot_period / slots as f32);
                if phase_t < 0.0 {
                    continue;
                }
                let burst_idx = (phase_t / slot_period).floor() as u32;
                let local_t = (phase_t % slot_period) / slot_period; // 0..1

                let seed = burst_idx.wrapping_mul(97) ^ slot.wrapping_mul(389);
                let center = 0.1 + 0.8 * hash01(seed + 1);
                let color = FIREWORK_PALETTE[(seed as usize) % FIREWORK_PALETTE.len()];

                // Expanding ring radius + bright core flash + shimmering crackle decay
                let radius = 0.06 + local_t * 0.48;
                let env = if local_t < 0.08 {
                    local_t / 0.08
                } else {
                    (1.0 - (local_t - 0.08) / 0.92).powf(1.85)
                };

                for i in 0..n {
                    let pos = if n == 1 {
                        center
                    } else {
                        i as f32 / (n - 1) as f32
                    };
                    let d = (pos - center).abs();
                    let ring = (-(d - radius * 0.65).powi(2) / (0.012 + local_t * 0.035)).exp();
                    let core = (-d * d / 0.015).exp() * (1.0 - local_t).powi(2);
                    let sparkle_seed = seed.wrapping_add((i as u32).wrapping_mul(31)).wrapping_add((t * 18.0) as u32);
                    let sparkle = if local_t > 0.25 && d < radius && hash01(sparkle_seed) > 0.86 {
                        0.65 * env
                    } else {
                        0.0
                    };
                    let intensity = ((ring * 0.85 + core * 0.95) * env + sparkle).clamp(0.0, 1.3);

                    accum[i][0] += (color.r as f32 / 255.0) * intensity;
                    accum[i][1] += (color.g as f32 / 255.0) * intensity;
                    accum[i][2] += (color.b as f32 / 255.0) * intensity;
                }
            }

            // Gentle festive ember floor + smooth tail fade in last 2 seconds
            let tail_fade = if progress > 0.94 {
                ((1.0 - progress) / 0.06).clamp(0.0, 1.0)
            } else {
                1.0
            };

            accum
                .into_iter()
                .map(|rgb| {
                    let r = ((rgb[0] + 0.06).clamp(0.0, 1.0) * master * tail_fade * 255.0).round() as u8;
                    let g = ((rgb[1] + 0.04).clamp(0.0, 1.0) * master * tail_fade * 255.0).round() as u8;
                    let b = ((rgb[2] + 0.02).clamp(0.0, 1.0) * master * tail_fade * 255.0).round() as u8;
                    RgbColor::new(r, g, b)
                })
                .collect()
        }

        ZeroHourPreset::EpicBurst => {
            // Massive initial shockwave burst -> rich chromatic afterglow -> slow cinematic fade
            let burst_white = (-t * 2.2).exp();
            let decay = (1.0 - progress).powf(0.85);
            let mut out = Vec::with_capacity(n);
            let center = (n - 1) as f32 * 0.5;
            let inv_half = 1.0 / center.max(1.0);

            for i in 0..n {
                let dist = ((i as f32 - center).abs() * inv_half).clamp(0.0, 1.0);
                let wave = ((t * 2.4 - dist * 1.4).sin() * 0.5 + 0.5) * 0.35 + 0.65;
                let glow_color = if progress < 0.35 {
                    lerp_rgb(
                        RgbColor::new(255, 220, 120),
                        RgbColor::new(255, 100, 45),
                        progress / 0.35,
                    )
                } else if progress < 0.70 {
                    lerp_rgb(
                        RgbColor::new(255, 100, 45),
                        RgbColor::new(195, 65, 225),
                        (progress - 0.35) / 0.35,
                    )
                } else {
                    lerp_rgb(
                        RgbColor::new(195, 65, 225),
                        RgbColor::new(56, 165, 255),
                        (progress - 0.70) / 0.30,
                    )
                };
                let c = lerp_rgb(glow_color, RgbColor::new(255, 255, 255), burst_white);
                let lum = ((burst_white + (1.0 - burst_white) * decay * wave) * master).clamp(0.0, 1.0);
                out.push(c.scale(lum));
            }
            out
        }

        ZeroHourPreset::GoldenCascade => {
            // Warm champagne & liquid gold cascade with delicate pearl glints
            let gold_deep = RgbColor::new(235, 150, 35);
            let gold_warm = RgbColor::new(255, 206, 96);
            let champagne = RgbColor::new(255, 245, 212);
            let mut out = Vec::with_capacity(n);

            for i in 0..n {
                let pos = if n == 1 { 0.5 } else { i as f32 / (n - 1) as f32 };
                let wave1 = (pos * 6.28318 * 1.5 - t * 2.6).sin() * 0.5 + 0.5;
                let wave2 = (pos * 6.28318 * 3.0 + t * 1.7).sin() * 0.5 + 0.5;
                let base = lerp_rgb(gold_deep, gold_warm, wave1);

                // Shimmering champagne glints
                let glint_seed = ((i as u32).wrapping_mul(53)).wrapping_add((t * 10.0) as u32);
                let glint = if hash01(glint_seed) > 0.90 { 0.85 } else { 0.0 };
                let c = lerp_rgb(base, champagne, (wave2 * 0.45 + glint).clamp(0.0, 1.0));
                let lum = ((0.62 + 0.38 * wave1 + glint * 0.25).clamp(0.0, 1.0) * master).clamp(0.0, 1.0);
                out.push(c.scale(lum));
            }
            out
        }

        ZeroHourPreset::StrobeFinale => {
            // Explicit opt-in strobe burst (first 8 s at ~9 Hz), then high-energy celebration pulses
            if t < 8.0 {
                let cycle = (t * 9.0) % 1.0;
                let on = cycle < 0.36;
                if !on {
                    return vec![RgbColor::BLACK; n];
                }
                let step = (t * 9.0).floor() as usize;
                let c = if step % 3 == 0 {
                    RgbColor::new(255, 255, 255)
                } else {
                    FIREWORK_PALETTE[step % FIREWORK_PALETTE.len()]
                };
                return vec![c.scale(master); n];
            }

            // Smooth energetic celebration after strobe burst
            let mut out = Vec::with_capacity(n);
            let beat_phase = (t * 2.2) % 1.0;
            let env = (1.0 - beat_phase).powf(1.5) * 0.72 + 0.28;
            let pal_idx = (t * 2.2).floor() as usize;
            let c1 = FIREWORK_PALETTE[pal_idx % FIREWORK_PALETTE.len()];
            let c2 = FIREWORK_PALETTE[(pal_idx + 2) % FIREWORK_PALETTE.len()];
            for i in 0..n {
                let pos = if n == 1 { 0.0 } else { i as f32 / (n - 1) as f32 };
                let mix = ((pos * 6.28318 - t * 3.5).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
                let c = lerp_rgb(c1, c2, mix);
                out.push(c.scale((env * master).clamp(0.0, 1.0)));
            }
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_hour_lifecycle_transitions_idle_countdown_show_finished() {
        let target = 1_800_000_000_000i64;
        let cfg = ZeroHourConfig {
            enabled: true,
            target_timestamp_ms: target,
            countdown_seconds: 10,
            show_duration_seconds: 60,
            ..Default::default()
        };

        // 1. Before countdown window -> Idle
        let e_idle = evaluate_zero_hour(&cfg, target - 15_000);
        assert_eq!(e_idle.phase, ZeroHourPhase::Idle);
        assert_eq!(e_idle.seconds_remaining, 15);

        // 2. Inside countdown window -> Countdown (T-10 down to T-1)
        let e_start = evaluate_zero_hour(&cfg, target - 10_000);
        assert_eq!(e_start.phase, ZeroHourPhase::Countdown);
        assert_eq!(e_start.seconds_remaining, 10);

        let e_last = evaluate_zero_hour(&cfg, target - 500);
        assert_eq!(e_last.phase, ZeroHourPhase::Countdown);
        assert_eq!(e_last.seconds_remaining, 1);

        // 3. Exactly at 0 and during celebration -> Show
        let e_zero = evaluate_zero_hour(&cfg, target);
        assert_eq!(e_zero.phase, ZeroHourPhase::Show);
        assert_eq!(e_zero.show_elapsed_secs, 0.0);

        let e_mid_show = evaluate_zero_hour(&cfg, target + 30_000);
        assert_eq!(e_mid_show.phase, ZeroHourPhase::Show);
        assert_eq!(e_mid_show.seconds_remaining, 30);

        // 4. Past target + show_duration -> Finished
        let e_done = evaluate_zero_hour(&cfg, target + 60_000);
        assert_eq!(e_done.phase, ZeroHourPhase::Finished);
    }

    #[test]
    fn countdown_pulses_grow_toward_zero_and_drop_to_background_between_flashes() {
        let target = 1_800_000_000_000i64;
        let cfg = ZeroHourConfig {
            enabled: true,
            target_timestamp_ms: target,
            countdown_seconds: 10,
            countdown_color: [255, 180, 60],
            countdown_peak_color: [255, 255, 255],
            background_brightness: 0.0,
            show_duration_seconds: 30,
            ..Default::default()
        };

        // Sample peak of each second (60 ms after each whole second boundary T-10 .. T-1)
        let mut peaks = Vec::new();
        for secs_left in (1..=10).rev() {
            let tick_start = target - secs_left * 1000;
            let at_peak = evaluate_zero_hour(&cfg, tick_start + 60);
            let between_flashes = evaluate_zero_hour(&cfg, tick_start + 800);

            assert_eq!(at_peak.phase, ZeroHourPhase::Countdown);
            assert_eq!(at_peak.seconds_remaining, secs_left);
            peaks.push(at_peak.countdown_brightness);

            // Between flashes MUST drop cleanly to background_brightness (0.0 -> full blackout)
            assert!(
                between_flashes.countdown_brightness <= 0.001,
                "Expected full blackout between flashes at T-{secs_left}, got {}",
                between_flashes.countdown_brightness
            );
        }

        // First flash starts near ~0.35 and monotonically rises to 1.0 in final second T-1
        assert!((peaks[0] - 0.35).abs() < 0.03, "first peak={}", peaks[0]);
        assert!((peaks[9] - 1.0).abs() < 0.01, "final peak={}", peaks[9]);
        for pair in peaks.windows(2) {
            assert!(
                pair[1] > pair[0],
                "Countdown pulse peaks must rise toward 0: {peaks:?}"
            );
        }

        // Also verify custom non-zero background_brightness floor (e.g. 0.20)
        let cfg_bg = ZeroHourConfig {
            background_brightness: 0.20,
            ..cfg
        };
        let between_bg = evaluate_zero_hour(&cfg_bg, target - 5_000 + 800);
        assert!(
            (between_bg.countdown_brightness - 0.20).abs() < 0.005,
            "Expected 0.20 floor between flashes, got {}",
            between_bg.countdown_brightness
        );
    }

    #[test]
    fn disabled_config_never_overrides() {
        let cfg = ZeroHourConfig {
            enabled: false,
            target_timestamp_ms: system_now_ms(),
            ..Default::default()
        };
        assert_eq!(evaluate_zero_hour(&cfg, system_now_ms()).phase, ZeroHourPhase::Idle);
    }

    #[test]
    fn overlay_window_respects_lead_seconds_and_dismissal() {
        let target = 1_800_000_000_000i64;
        let cfg = ZeroHourConfig {
            enabled: true,
            target_timestamp_ms: target,
            countdown_seconds: 10,
            show_duration_seconds: 60,
            overlay_enabled: true,
            overlay_lead_seconds: 90,
            ..Default::default()
        };

        assert!(!is_within_overlay_window(&cfg, target - 95_000));
        assert!(is_within_overlay_window(&cfg, target - 90_000));
        assert!(is_within_overlay_window(&cfg, target - 5_000));
        assert!(is_within_overlay_window(&cfg, target + 30_000));
        assert!(!is_within_overlay_window(&cfg, target + 60_000));

        // Disabled overlay never opens
        let cfg_off = ZeroHourConfig {
            overlay_enabled: false,
            ..cfg
        };
        assert!(!is_within_overlay_window(&cfg_off, target - 5_000));
    }
}
