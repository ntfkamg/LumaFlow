import { computed, ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import {
  type AiModelStatus,
  type AppConfig,
  type AppSnapshot,
  type BassStyle,
  type DeviceRuntimeStatus,
  type EffectStyle,
  type LightMode,
  type MediaState,
  type MoodKind,
  type MoodState,
  type ReccoBeatsStatus,
  type RgbColor,
  type ZeroHourStatus,
} from "../types/lumaflow";

const config = ref<AppConfig>({
  sync_enabled: false,
  language: null,
  global_mode: "auto",
  mood_override: null,
  effect_style: "auto",
  palette_only: true,
  beat_blackout: false,
  global_brightness: 0.85,
  global_static_color: { r: 56, g: 189, b: 248 },
  global_use_album_color: true,
  global_bass_style: "pulse",
  audio_sensitivity: 1.15,
  audio_device_name: null,
  audio_target_pid: null,
  audio_target_app: null,
  onnx_model_path: null,
  devices: [],
});

const media = ref<MediaState>({
  title: "",
  artist: "",
  album: "",
  app_id: "",
  is_playing: false,
  has_session: false,
  thumbnail_data_url: null,
  dominant_palette: [],
});

const mood = ref<MoodState>({
  mood: "chill",
  song_phase: "verse",
  phase_intensity: 0.45,
  directed_effect: "kinetic_wave",
  confidence: 0.78,
  estimated_bpm: 0,
  spectral_centroid_hz: 0,
  bass_dynamics: 0,
  palette: [
    { r: 56, g: 189, b: 248 },
    { r: 129, g: 140, b: 248 },
  ],
  transition_speed: 0.35,
  effect_style: "Liquid Aurora",
  engine_source: "heuristic",
  profile_mode: "live",
  is_override: false,
});

const aiModelStatus = ref<AiModelStatus>({
  state: "not_downloaded",
  onnx_feature_enabled: false,
  active_engine: "heuristic",
  file_name: "mood_classifier.onnx",
  model_path: "",
  models_dir: "",
  expected_size_mb: 86.0,
  downloaded_bytes: 0,
  total_bytes: 0,
  file_size_bytes: null,
  progress_percent: 0,
  error: null,
  model_url: "",
});

const reccobeatsStatus = ref<ReccoBeatsStatus>({
  state: "idle",
  retry_after_secs: 0,
  message: null,
});

const zeroHourStatus = ref<ZeroHourStatus>({
  state: "idle",
  enabled: false,
  is_test: false,
  overlay_active: false,
  target_timestamp_ms: 0,
  now_ms: 0,
  seconds_remaining: 0,
  countdown_seconds: 10,
  show_duration_seconds: 60,
  show_elapsed_secs: 0,
  countdown_color: [255, 196, 92],
  countdown_peak_color: [255, 255, 255],
  preset: "new_year_fireworks",
});

const deviceStatuses = ref<Record<string, DeviceRuntimeStatus>>({});
const aiModalOpen = ref(false);

function colorSaturation(c: RgbColor): number {
  const r = c.r / 255;
  const g = c.g / 255;
  const b = c.b / 255;
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  return max < 0.001 ? 0 : (max - min) / max;
}

const cleanTwoColors = computed<[RgbColor, RgbColor]>(() => {
  if (config.value.global_mode === "static") {
    if (config.value.global_use_album_color && media.value.dominant_palette.length > 0) {
      const p0 = media.value.dominant_palette[0];
      const p1 = media.value.dominant_palette[1] ?? p0;
      return [p0, p1];
    }
    return [config.value.global_static_color, config.value.global_static_color];
  }

  const source =
    mood.value.palette.length > 0
      ? mood.value.palette
      : media.value.dominant_palette;

  if (source.length === 0) {
    return [
      { r: 56, g: 189, b: 248 },
      { r: 129, g: 140, b: 248 },
    ];
  }

  const ranked = [...source].sort((a, b) => colorSaturation(b) - colorSaturation(a));
  const primary = ranked[0];
  const secondary = ranked[1] ?? primary;
  return [primary, secondary];
});

const primaryAccent = computed(() => cleanTwoColors.value[0]);
const secondaryAccent = computed(() => cleanTwoColors.value[1]);

export function useLumaFlowState() {
  async function hydrateSnapshot(): Promise<AppSnapshot> {
    const snap = await invoke<AppSnapshot>("get_snapshot");
    config.value = snap.config;
    media.value = snap.media;
    mood.value = snap.mood;
    aiModelStatus.value = snap.ai_model_status;
    reccobeatsStatus.value = snap.reccobeats_status;
    zeroHourStatus.value = snap.zero_hour_status;
    deviceStatuses.value = snap.device_statuses;
    return snap;
  }

  async function patchGlobal(patch: Record<string, unknown>) {
    config.value = await invoke<AppConfig>("update_global_settings", { patch });
  }

  async function setSyncEnabled(syncEnabled: boolean) {
    config.value = await invoke<AppConfig>("set_sync_enabled", { syncEnabled });
  }

  async function toggleMasterSync() {
    await setSyncEnabled(!config.value.sync_enabled);
  }

  async function setGlobalMode(mode: LightMode | null) {
    if (!mode) return;
    config.value = await invoke<AppConfig>("set_global_mode", { mode });
  }

  async function setMoodOverride(moodOverride: MoodKind | null): Promise<boolean> {
    const wasParty = config.value.mood_override === "party";
    config.value = await invoke<AppConfig>("set_mood_override", { moodOverride });
    return moodOverride === "party" && !wasParty;
  }

  async function setEffectStyle(effectStyle: EffectStyle) {
    config.value = await invoke<AppConfig>("set_effect_style", { effectStyle });
  }

  async function setPaletteOnly(paletteOnly: boolean) {
    config.value = await invoke<AppConfig>("set_palette_only", { paletteOnly });
  }

  async function setBeatBlackout(beatBlackout: boolean) {
    config.value = await invoke<AppConfig>("set_beat_blackout", { beatBlackout });
  }

  function setGlobalBrightness(val: number) {
    config.value.global_brightness = val;
    void patchGlobal({ global_brightness: val });
  }

  function setAudioSensitivity(val: number) {
    config.value.audio_sensitivity = val;
    void patchGlobal({ audio_sensitivity: val });
  }

  function setGlobalStaticColor(color: RgbColor, useAlbum = false) {
    config.value.global_static_color = color;
    config.value.global_use_album_color = useAlbum;
    void patchGlobal({ global_static_color: color, global_use_album_color: useAlbum });
  }

  function toggleGlobalUseAlbumColor() {
    const next = !config.value.global_use_album_color;
    config.value.global_use_album_color = next;
    void patchGlobal({ global_use_album_color: next });
  }

  function setGlobalBassStyle(style: BassStyle) {
    config.value.global_bass_style = style;
    void patchGlobal({ global_bass_style: style });
  }

  async function openAiModal() {
    aiModelStatus.value = await invoke<AiModelStatus>("get_ai_model_status");
    aiModalOpen.value = true;
  }

  return {
    config,
    media,
    mood,
    aiModelStatus,
    reccobeatsStatus,
    zeroHourStatus,
    deviceStatuses,
    aiModalOpen,
    primaryAccent,
    secondaryAccent,
    hydrateSnapshot,
    patchGlobal,
    setSyncEnabled,
    toggleMasterSync,
    setGlobalMode,
    setMoodOverride,
    setEffectStyle,
    setPaletteOnly,
    setBeatBlackout,
    setGlobalBrightness,
    setAudioSensitivity,
    setGlobalStaticColor,
    toggleGlobalUseAlbumColor,
    setGlobalBassStyle,
    openAiModal,
  };
}
