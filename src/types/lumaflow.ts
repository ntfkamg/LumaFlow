export interface RgbColor {
  r: number;
  g: number;
  b: number;
}

export type LightMode = "auto" | "bass_only" | "static" | "party";
export type BassStyle = "smooth" | "pulse";
export type EffectStyle =
  | "auto"
  | "magnitude"
  | "frequency_bands"
  | "energy"
  | "beat_pulse"
  | "wavelength"
  | "kinetic_wave";

export interface EffectOptionMeta {
  id: EffectStyle;
  label: string;
  description: string;
}

export const EFFECT_OPTIONS: EffectOptionMeta[] = [
  {
    id: "auto",
    label: "Auto efekt",
    description: "Automaticky zvolí ideální efekt podle nálady",
  },
  {
    id: "magnitude",
    label: "Magnitude",
    description: "Symetrický výbuch ze středu ke krajům (LedFx styl)",
  },
  {
    id: "frequency_bands",
    label: "Frequency Bands",
    description: "Zóny pásku rozdělené na basy, středy a výšky",
  },
  {
    id: "energy",
    label: "Energy / Power",
    description: "Plynulý akustický tlak s bohatým barevným přechodem",
  },
  {
    id: "beat_pulse",
    label: "Beat Pulse",
    description: "Výrazné strobe-safe záblesky na beat s jemným dojezdem",
  },
  {
    id: "wavelength",
    label: "Wavelength",
    description: "Celé FFT spektrum roztažené přes délku LED pásku",
  },
  {
    id: "kinetic_wave",
    label: "Kinetic Wave",
    description: "Plynulá vlna řízená BPM a energií středů",
  },
];

export function effectLabel(style: EffectStyle): string {
  return EFFECT_OPTIONS.find((e) => e.id === style)?.label ?? style;
}
export type MoodKind =
  | "chill"
  | "wild"
  | "party"
  | "euphoric"
  | "dark"
  | "energetic"
  | "aggressive"
  | "focus";

export interface MoodOptionMeta {
  id: MoodKind | null;
  label: string;
  shortLabel: string;
  description: string;
  accentCss: string;
  glowCss: string;
}

export const MOOD_OPTIONS: MoodOptionMeta[] = [
  {
    id: null,
    label: "Automatický (AI)",
    shortLabel: "Auto AI",
    description: "Lokální AI analyzuje zvuk a volí náladu samo",
    accentCss: "from-sky-400/35 to-indigo-400/35",
    glowCss: "rgba(56, 189, 248, 0.45)",
  },
  {
    id: "chill",
    label: "Klidná",
    shortLabel: "Klidná",
    description: "Pomalé dýchající přechody, teplé/pastelové odstíny",
    accentCss: "from-teal-400/35 to-sky-400/35",
    glowCss: "rgba(45, 212, 191, 0.45)",
  },
  {
    id: "wild",
    label: "Divoká",
    shortLabel: "Divoká",
    description: "Vysoká energie, rychlé střídání kontrastních barev",
    accentCss: "from-pink-500/40 to-amber-400/40",
    glowCss: "rgba(255, 45, 117, 0.50)",
  },
  {
    id: "party",
    label: "PAAAARTY",
    shortLabel: "PAAAARTY",
    description: "Maximální klubová show, neonové skoky na kick/beat",
    accentCss: "from-fuchsia-500/50 via-cyan-400/45 to-lime-400/45",
    glowCss: "rgba(255, 0, 128, 0.62)",
  },
  {
    id: "euphoric",
    label: "Euforická",
    shortLabel: "Euforická",
    description: "Jasné, syté tóny, plynulé vlnění napříč spektrem",
    accentCss: "from-fuchsia-400/35 to-amber-300/35",
    glowCss: "rgba(244, 114, 182, 0.48)",
  },
  {
    id: "dark",
    label: "Temná",
    shortLabel: "Temná",
    description: "Hluboká fialová, modrá, karmínová, tlumené pulzy",
    accentCss: "from-violet-600/40 to-rose-700/35",
    glowCss: "rgba(124, 58, 237, 0.48)",
  },
  {
    id: "energetic",
    label: "Energická",
    shortLabel: "Energická",
    description: "Dynamický rytmus pro pop/rock/electronic",
    accentCss: "from-orange-500/40 to-rose-500/35",
    glowCss: "rgba(255, 94, 58, 0.48)",
  },
  {
    id: "aggressive",
    label: "Agresivní",
    shortLabel: "Agresivní",
    description: "Ostré kontrastní akcenty, rychlý attack na basy",
    accentCss: "from-red-600/45 to-orange-500/40",
    glowCss: "rgba(239, 68, 68, 0.55)",
  },
  {
    id: "focus",
    label: "Soustředění",
    shortLabel: "Focus",
    description: "Minimální pohyb, téměř statická harmonická aura",
    accentCss: "from-blue-400/30 to-violet-400/30",
    glowCss: "rgba(96, 165, 250, 0.40)",
  },
];

export function moodLabel(mood: MoodKind): string {
  return MOOD_OPTIONS.find((m) => m.id === mood)?.label ?? mood;
}

export type SongPhase = "intro" | "verse" | "build_up" | "drop" | "breakdown" | "outro";

export function songPhaseLabel(phase: SongPhase): string {
  switch (phase) {
    case "intro":
      return "INTRO";
    case "verse":
      return "VERSE";
    case "build_up":
      return "BUILD-UP";
    case "drop":
      return "DROP";
    case "breakdown":
      return "BREAKDOWN";
    case "outro":
      return "OUTRO";
  }
}

export interface MoodState {
  mood: MoodKind;
  song_phase: SongPhase;
  phase_intensity: number;
  directed_effect: EffectStyle;
  confidence: number;
  estimated_bpm: number;
  spectral_centroid_hz: number;
  bass_dynamics: number;
  palette: RgbColor[];
  transition_speed: number;
  effect_style: string;
  engine_source: string;
  profile_mode?: "profile" | "learning" | "live" | string;
  is_override: boolean;
}

export interface TrackProfileSummary {
  key: string;
  artist: string;
  title: string;
  duration_ms: number;
  segment_count: number;
  source_hint: string | null;
}

export interface ProfileSettings {
  auto_learn_enabled: boolean;
  enabled_native_sources: string[];
  allow_browsers: boolean;
  enabled_browser_sources: string[];
}

export interface RemoteSettings {
  enabled: boolean;
  port: number;
  hostname: string;
  pin: string;
}

export interface RemoteInfo {
  enabled: boolean;
  running: boolean;
  port: number;
  hostname: string;
  pin: string;
  mdns_url: string;
  ip_url: string | null;
  local_ip: string | null;
  qr_svg: string;
  connected_clients: number;
  last_error: string | null;
}

export type ZeroHourPreset =
  | "new_year_fireworks"
  | "epic_burst"
  | "golden_cascade"
  | "strobe_finale";

export type AfterZeroHourAction = "return_to_sync" | "stay_off" | "ambient_hold";

export interface ZeroHourConfig {
  enabled: boolean;
  target_timestamp_ms: number;
  countdown_seconds: number;
  countdown_color: [number, number, number];
  countdown_peak_color: [number, number, number];
  background_brightness: number;
  preset: ZeroHourPreset;
  show_duration_seconds: number;
  after_action: AfterZeroHourAction;
  overlay_enabled: boolean;
  overlay_lead_seconds: number;
}

export interface ZeroHourStatus {
  state: "idle" | "countdown" | "show" | string;
  enabled: boolean;
  is_test: boolean;
  overlay_active: boolean;
  target_timestamp_ms: number;
  now_ms: number;
  seconds_remaining: number;
  countdown_seconds: number;
  show_duration_seconds: number;
  show_elapsed_secs: number;
  countdown_color: [number, number, number];
  countdown_peak_color: [number, number, number];
  preset: ZeroHourPreset;
}

export interface AiModelStatus {
  state: "not_downloaded" | "downloading" | "ready" | "error" | string;
  onnx_feature_enabled: boolean;
  active_engine: string;
  file_name: string;
  model_path: string;
  models_dir: string;
  expected_size_mb: number;
  downloaded_bytes: number;
  total_bytes: number;
  file_size_bytes: number | null;
  progress_percent: number;
  error: string | null;
  model_url: string;
}

export interface ReccoBeatsStatus {
  state: "idle" | "ok" | "cached" | "rate_limited" | "cooldown_429" | "unavailable" | string;
  retry_after_secs: number;
  message: string | null;
}

export interface AudioAppSession {
  pid: number;
  exe_name: string;
  display_name: string;
}

export interface AudioTelemetry {
  bands: [number, number, number, number];
  spectrum: number[];
  rms: number;
  raw_rms: number;
  peak: number;
  beat: boolean;
  beat_intensity: number;
  is_silent: boolean;
  spectral_centroid_hz: number;
  sample_rate: number;
  device_name: string;
  capture_mode: "system" | "process" | "fallback" | string;
  status_note: string | null;
  active: boolean;
}

export interface MediaState {
  title: string;
  artist: string;
  album: string;
  app_id: string;
  is_playing: boolean;
  has_session: boolean;
  thumbnail_data_url: string | null;
  dominant_palette: RgbColor[];
  position_secs?: number | null;
  duration_secs?: number | null;
}

export type DriverConfig =
  | {
      kind: "wled";
      ip: string;
      port: number;
      led_count: number;
      fps: number;
    }
  | {
      kind: "hue";
      bridge_ip: string;
      username: string;
      client_key: string;
      application_id: string;
      entertainment_area_id: string;
      channel_count: number;
    }
  | {
      kind: "aqara";
      ha_url: string;
      access_token: string;
      entity_id: string;
      min_interval_ms: number;
      transition_secs: number;
    }
  | {
      kind: "hyperx";
      columns: number;
      fps: number;
    }
  | {
      kind: "trust_gxt160";
      fps: number;
    };

export interface DeviceConfig {
  id: string;
  name: string;
  zone: string;
  enabled: boolean;
  mode_override: LightMode | null;
  brightness: number;
  static_color: RgbColor;
  use_album_color: boolean;
  bass_style: BassStyle;
  driver: DriverConfig;
}

export interface DeviceRuntimeStatus {
  id: string;
  connected: boolean;
  status_text: string;
  last_error: string | null;
  fps_actual: number;
  last_color: RgbColor;
  packets_sent: number;
}

export interface AppConfig {
  sync_enabled: boolean;
  language?: "cs" | "en" | string | null;
  global_mode: LightMode;
  mood_override: MoodKind | null;
  effect_style: EffectStyle;
  palette_only: boolean;
  beat_blackout: boolean;
  global_brightness: number;
  global_static_color: RgbColor;
  global_use_album_color: boolean;
  global_bass_style: BassStyle;
  audio_sensitivity: number;
  audio_device_name: string | null;
  audio_target_pid: number | null;
  audio_target_app: string | null;
  onnx_model_path: string | null;
  profile_settings?: ProfileSettings;
  remote_settings?: RemoteSettings;
  zero_hour_config?: ZeroHourConfig;
  devices: DeviceConfig[];
}

export interface AppSnapshot {
  config: AppConfig;
  media: MediaState;
  mood: MoodState;
  ai_model_status: AiModelStatus;
  reccobeats_status: ReccoBeatsStatus;
  zero_hour_status: ZeroHourStatus;
  device_statuses: Record<string, DeviceRuntimeStatus>;
  audio_active: boolean;
  audio_device: string;
  audio_capture_mode: string;
  audio_status_note: string | null;
}

export interface HuePairingResult {
  username: string;
  client_key: string;
  application_id: string;
}

export interface HueEntertainmentArea {
  id: string;
  name: string;
  channel_count: number;
  status: string;
}

export interface HyperXDetectionInfo {
  connected: boolean;
  product_name: string | null;
  vendor_id: number | null;
  product_id: number | null;
  interface_number: number | null;
  key_columns: number;
}

export interface TrustGxt160DetectionInfo {
  connected: boolean;
  product_name: string | null;
  vendor_id: number | null;
  product_id: number | null;
  interface_number: number | null;
  usage_page: number | null;
}

export function rgbToCss(c: RgbColor, alpha = 1): string {
  if (alpha >= 1) {
    return `rgb(${c.r}, ${c.g}, ${c.b})`;
  }
  return `rgba(${c.r}, ${c.g}, ${c.b}, ${alpha})`;
}

export function rgbToHex(c: RgbColor): string {
  const h = (n: number) =>
    Math.max(0, Math.min(255, Math.round(n)))
      .toString(16)
      .padStart(2, "0");
  return `#${h(c.r)}${h(c.g)}${h(c.b)}`;
}

export function hexToRgb(hex: string): RgbColor {
  const clean = hex.replace("#", "").trim();
  if (clean.length !== 6) return { r: 56, g: 189, b: 248 };
  const num = parseInt(clean, 16);
  if (Number.isNaN(num)) return { r: 56, g: 189, b: 248 };
  return {
    r: (num >> 16) & 255,
    g: (num >> 8) & 255,
    b: num & 255,
  };
}
