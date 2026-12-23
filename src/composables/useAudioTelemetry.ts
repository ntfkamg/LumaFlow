import { ref } from "vue";
import { Channel, invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AiModelStatus,
  AppConfig,
  AppSnapshot,
  AudioAppSession,
  AudioTelemetry,
  DeviceRuntimeStatus,
  MediaState,
  MoodState,
  ReccoBeatsStatus,
  ZeroHourStatus,
} from "../types/lumaflow";
import { useLumaFlowState } from "./useLumaFlowState";

type FrameListener = (frame: AudioTelemetry) => void;

export function useAudioTelemetry() {
  const { config, media, mood, aiModelStatus, reccobeatsStatus, zeroHourStatus, deviceStatuses } =
    useLumaFlowState();

  const audioActive = ref(false);
  const audioDeviceName = ref("");
  const audioCaptureMode = ref("system");
  const audioStatusNote = ref<string | null>(null);
  const availableAudioDevices = ref<string[]>([]);
  const availableAudioApps = ref<AudioAppSession[]>([]);

  const unlisteners: UnlistenFn[] = [];
  const frameListeners = new Set<FrameListener>();

  function applyAudioSnapshot(snap: AppSnapshot) {
    audioActive.value = snap.audio_active;
    audioDeviceName.value = snap.audio_device;
    audioCaptureMode.value = snap.audio_capture_mode;
    audioStatusNote.value = snap.audio_status_note;
  }

  function registerFrameListener(cb: FrameListener): () => void {
    frameListeners.add(cb);
    return () => {
      frameListeners.delete(cb);
    };
  }

  async function refreshAudioSources() {
    const [devs, apps] = await Promise.all([
      invoke<string[]>("list_audio_devices"),
      invoke<AudioAppSession[]>("list_audio_apps"),
    ]);
    availableAudioDevices.value = devs;
    availableAudioApps.value = apps;
  }

  async function selectAudioSource(payload: {
    deviceName: string | null;
    targetPid: number | null;
    targetApp: string | null;
  }) {
    config.value = await invoke<AppConfig>("set_audio_source", {
      audioDeviceName: payload.deviceName,
      audioTargetPid: payload.targetPid,
      audioTargetApp: payload.targetApp,
    });
  }

  async function sendMediaAction(action: "play_pause" | "next" | "previous") {
    try {
      await invoke("media_control", { action });
    } catch (err) {
      console.warn("SMTC command failed:", err);
    }
  }

  async function startSubscriptions() {
    const channel = new Channel<AudioTelemetry>();
    let lastMetaSync = 0;

    channel.onmessage = (frame) => {
      for (const listener of frameListeners) {
        listener(frame);
      }

      const now = performance.now();
      if (now - lastMetaSync > 850) {
        lastMetaSync = now;
        if (audioActive.value !== frame.active) {
          audioActive.value = frame.active;
        }
        if (audioDeviceName.value !== frame.device_name) {
          audioDeviceName.value = frame.device_name;
        }
        if (audioCaptureMode.value !== frame.capture_mode) {
          audioCaptureMode.value = frame.capture_mode;
        }
        if (audioStatusNote.value !== frame.status_note) {
          audioStatusNote.value = frame.status_note;
        }
      }
    };

    await invoke("subscribe_audio_telemetry", { onFrame: channel });

    unlisteners.push(
      await listen<MediaState>("lumaflow://media-update", (e) => {
        media.value = e.payload;
      }),
      await listen<MoodState>("lumaflow://mood-update", (e) => {
        mood.value = e.payload;
      }),
      await listen<AiModelStatus>("lumaflow://ai-model-progress", (e) => {
        aiModelStatus.value = e.payload;
      }),
      await listen<ReccoBeatsStatus>("lumaflow://reccobeats-status", (e) => {
        reccobeatsStatus.value = e.payload;
      }),
      await listen<Record<string, DeviceRuntimeStatus>>("lumaflow://device-statuses", (e) => {
        deviceStatuses.value = e.payload;
      }),
      await listen<AppConfig>("lumaflow://config-update", (e) => {
        config.value = e.payload;
      }),
      await listen<ZeroHourStatus>("lumaflow://zero-hour-status", (e) => {
        zeroHourStatus.value = e.payload;
      })
    );
  }

  function stopSubscriptions() {
    while (unlisteners.length > 0) {
      const fn = unlisteners.pop();
      fn?.();
    }
    frameListeners.clear();
  }

  return {
    audioActive,
    audioDeviceName,
    audioCaptureMode,
    audioStatusNote,
    availableAudioDevices,
    availableAudioApps,
    applyAudioSnapshot,
    registerFrameListener,
    refreshAudioSources,
    selectAudioSource,
    sendMediaAction,
    startSubscriptions,
    stopSubscriptions,
  };
}
