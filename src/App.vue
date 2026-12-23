<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { SlidersHorizontal } from "lucide-vue-next";
import AmbientBackground from "./components/AmbientBackground.vue";
import TitleBar from "./components/TitleBar.vue";
import NowPlayingCard from "./components/NowPlayingCard.vue";
import SpectrumCanvas from "./components/SpectrumCanvas.vue";
import GlassDock from "./components/GlassDock.vue";
import DeviceGrid from "./components/DeviceGrid.vue";
import DeviceModal from "./components/DeviceModal.vue";
import AiModelModal from "./components/AiModelModal.vue";
import UpdateModal from "./components/UpdateModal.vue";
import TrackProfilesModal from "./components/TrackProfilesModal.vue";
import RemoteControlModal from "./components/RemoteControlModal.vue";
import ZeroHourModal from "./components/ZeroHourModal.vue";
import ZeroHourOverlay from "./components/ZeroHourOverlay.vue";
import { useLumaFlowState } from "./composables/useLumaFlowState";
import { useAudioTelemetry } from "./composables/useAudioTelemetry";
import { useDevices } from "./composables/useDevices";
import { usePartyAnimation } from "./composables/usePartyAnimation";
import { useUpdater } from "./composables/useUpdater";
import { useI18n } from "./i18n/useI18n";
import { rgbToCss, type MoodKind } from "./types/lumaflow";

const { t, initLocale } = useI18n();

const ambientRef = ref<InstanceType<typeof AmbientBackground> | null>(null);
const spectrumRef = ref<InstanceType<typeof SpectrumCanvas> | null>(null);
const spectrumShockwaveRef = ref<HTMLElement | null>(null);
const partySlamRef = ref<HTMLElement | null>(null);
const profilesModalOpen = ref(false);
const remoteModalOpen = ref(false);
const zeroHourModalOpen = ref(false);
const remoteRunning = ref(false);

const {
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
} = useLumaFlowState();

const {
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
} = useAudioTelemetry();

const {
  deviceModalOpen,
  editingDevice,
  openAddModal,
  openEditModal,
  closeDeviceModal,
  saveDevice,
  deleteDevice,
  toggleDeviceEnabled,
  setDeviceMode,
  setDeviceBrightness,
  setDeviceStaticColor,
} = useDevices();

const { showPartySlam, triggerPartySequence, disposePartyAnimation } = usePartyAnimation();

const {
  updateAvailable,
  latestVersion,
  releaseNotes,
  isDownloading: isUpdating,
  downloadProgress: updateProgress,
  error: updateError,
  updaterModalOpen,
  scheduleStartupCheck,
  downloadAndInstall,
  openUpdaterModal,
  closeUpdaterModal,
  disposeUpdater,
} = useUpdater();

async function handleMoodChange(nextMood: MoodKind | null) {
  const enteredParty = await setMoodOverride(nextMood);
  if (enteredParty) {
    void triggerPartySequence({
      bgShockwaveEl: ambientRef.value?.getShockwaveEl() ?? null,
      spectrumShockwaveEl: spectrumShockwaveRef.value,
      getPartySlamEl: () => partySlamRef.value,
    });
  }
}

function handleSensitivityInput(event: Event) {
  setAudioSensitivity(parseFloat((event.target as HTMLInputElement).value));
}

const aetherAccentVars = computed(() => {
  const c = primaryAccent.value;
  return {
    "--aether-accent": rgbToCss(c),
    "--aether-accent-soft": rgbToCss(c, 0.13),
    "--aether-accent-rule": rgbToCss(c, 0.44),
  };
});

let unregisterFrame: (() => void) | null = null;

onMounted(async () => {
  unregisterFrame = registerFrameListener((frame) => {
    spectrumRef.value?.pushTelemetry(frame);
    if (frame.beat) {
      ambientRef.value?.pushBeatPulse(frame.beat_intensity);
    }
  });

  const [snap] = await Promise.all([hydrateSnapshot(), refreshAudioSources()]);
  applyAudioSnapshot(snap);
  remoteRunning.value = Boolean(snap.config.remote_settings?.enabled);
  await initLocale(snap.config.language);
  await startSubscriptions();
  scheduleStartupCheck(3000);
});

onBeforeUnmount(() => {
  unregisterFrame?.();
  stopSubscriptions();
  disposePartyAnimation();
  disposeUpdater();
});
</script>

<template>
  <!-- Aether Editorial Matte Print Shell (#08090c, crisp 6px gallery corners, ZERO chained blur) -->
  <div
    class="w-full h-full flex flex-col rounded-[6px] overflow-hidden relative bg-[var(--aether-bg)] border border-[var(--aether-rule)] text-[var(--aether-text-primary)]"
    :style="aetherAccentVars"
  >
    <!-- Ultra-low-contrast GPU-composited radial ambient aura (zero filter: blur) -->
    <AmbientBackground
      ref="ambientRef"
      :primary-color="primaryAccent"
      :secondary-color="secondaryAccent"
      :active-mood="mood.mood"
      :song-phase="mood.song_phase"
    />

    <!-- One-Shot Editorial PAAAARTY Typography Slam (~1.4s spring burst) -->
    <div
      v-if="showPartySlam"
      class="absolute inset-0 z-40 flex items-center justify-center pointer-events-none"
    >
      <div
        ref="partySlamRef"
        class="aether-popover px-10 py-4 opacity-0 flex items-center gap-3.5"
        :style="{ borderColor: 'var(--aether-accent-rule)' }"
      >
        <span
          class="w-2.5 h-2.5 rounded-full"
          :style="{ backgroundColor: 'var(--aether-accent)' }"
        />
        <span class="font-display text-3xl font-extrabold text-[var(--aether-text-primary)] tracking-wider">
          PAAAARTY
        </span>
      </div>
    </div>

    <!-- Editorial Masthead TitleBar -->
    <TitleBar
      :audio-active="audioActive"
      :audio-device="audioDeviceName"
      :audio-capture-mode="audioCaptureMode"
      :audio-status-note="audioStatusNote"
      :available-audio-devices="availableAudioDevices"
      :available-audio-apps="availableAudioApps"
      :selected-audio-device="config.audio_device_name"
      :selected-target-pid="config.audio_target_pid"
      :selected-target-app="config.audio_target_app"
      :update-available="updateAvailable"
      :latest-version="latestVersion"
      :is-updating="isUpdating"
      :update-progress="updateProgress"
      :remote-running="remoteRunning"
      :zero-hour-status="zeroHourStatus"
      @select-audio-source="selectAudioSource"
      @refresh-audio-sources="refreshAudioSources"
      @open-updater="openUpdaterModal"
      @open-profiles="profilesModalOpen = true"
      @open-remote="remoteModalOpen = true"
      @open-zero-hour="zeroHourModalOpen = true"
    />

    <!-- Open Editorial Workspace divided by 1px Hairline Rules -->
    <main class="relative z-10 flex-1 overflow-y-auto aether-scroll px-8 py-6 flex flex-col gap-7">
      <!-- TOP ROW: Gallery Now Playing + Hairline-Separated Precision FFT Analyzer -->
      <div class="grid grid-cols-1 lg:grid-cols-[440px_1fr] gap-8 lg:h-[348px] shrink-0">
        <NowPlayingCard
          class="h-full"
          :media="media"
          :mood="mood"
          :ai-model-status="aiModelStatus"
          :reccobeats-status="reccobeatsStatus"
          :accent-color="primaryAccent"
          @media-action="sendMediaAction"
          @pick-swatch="(c) => setGlobalStaticColor(c, false)"
          @open-ai-modal="openAiModal"
          @open-profiles-modal="profilesModalOpen = true"
        />

        <section
          class="party-stagger-item h-[280px] lg:h-full lg:border-l lg:border-[var(--aether-rule)] lg:pl-8 flex flex-col relative overflow-hidden"
        >
          <div
            ref="spectrumShockwaveRef"
            class="absolute inset-0 pointer-events-none opacity-0 border"
            :style="{ borderColor: 'var(--aether-accent-rule)' }"
          />

          <div class="flex items-center justify-between pb-3 border-b border-[var(--aether-rule)] shrink-0">
            <div class="flex items-center gap-3">
              <span class="aether-kicker">{{ t("spectrum.title") }}</span>
              <span class="font-mono-tech text-[10px] text-[var(--aether-text-muted)]">
                60 HZ · 64 BINS
              </span>
            </div>

            <div
              class="flex items-center gap-2.5 text-[var(--aether-text-secondary)]"
              :title="t('spectrum.sensitivityTitle')"
            >
              <SlidersHorizontal class="w-3.5 h-3.5 text-[var(--aether-text-muted)]" :stroke-width="1.5" />
              <span class="aether-kicker hidden sm:inline">{{ t("spectrum.gain") }}</span>
              <input
                type="range"
                min="0.3"
                max="2.5"
                step="0.05"
                :value="config.audio_sensitivity"
                @input="handleSensitivityInput"
                class="aether-slider w-24"
              />
              <span class="font-mono-tech text-[10.5px] text-[var(--aether-text-secondary)] w-8 text-right">
                {{ config.audio_sensitivity.toFixed(1) }}×
              </span>
            </div>
          </div>

          <div class="w-full flex-1 min-h-0 pt-2">
            <SpectrumCanvas
              ref="spectrumRef"
              :primary-color="primaryAccent"
              :secondary-color="secondaryAccent"
              :active-mode="config.global_mode"
              :song-phase="mood.song_phase"
            />
          </div>
        </section>
      </div>

      <!-- MIDDLE ROW: Full-Width Editorial Hairline Control Bar -->
      <GlassDock
        :config="config"
        :active-mood="mood.mood"
        :accent-color="primaryAccent"
        @toggle-sync="toggleMasterSync"
        @change-mode="setGlobalMode"
        @change-mood="handleMoodChange"
        @change-effect="setEffectStyle"
        @change-palette-only="setPaletteOnly"
        @change-beat-blackout="setBeatBlackout"
        @change-brightness="setGlobalBrightness"
        @change-bass-style="setGlobalBassStyle"
        @change-static-color="(c) => setGlobalStaticColor(c, false)"
        @toggle-use-album="toggleGlobalUseAlbumColor"
      />

      <!-- BOTTOM ROW: Matte Editorial Device Modules -->
      <DeviceGrid
        :devices="config.devices"
        :device-statuses="deviceStatuses"
        :global-mode="config.global_mode"
        :sync-enabled="config.sync_enabled"
        @add="openAddModal"
        @edit="openEditModal"
        @delete="deleteDevice"
        @toggle-enabled="toggleDeviceEnabled"
        @change-mode="setDeviceMode"
        @change-brightness="setDeviceBrightness"
        @change-static-color="setDeviceStaticColor"
      />
    </main>
  </div>

  <!-- Modals -->
  <DeviceModal
    :open="deviceModalOpen"
    :editing-device="editingDevice"
    @close="closeDeviceModal"
    @save="saveDevice"
  />

  <AiModelModal
    :open="aiModalOpen"
    :status="aiModelStatus"
    @close="aiModalOpen = false"
    @updated="(s) => (aiModelStatus = s)"
  />

  <UpdateModal
    :open="updaterModalOpen"
    :latest-version="latestVersion"
    :release-notes="releaseNotes"
    :is-downloading="isUpdating"
    :download-progress="updateProgress"
    :error="updateError"
    @close="closeUpdaterModal"
    @install="downloadAndInstall"
  />

  <TrackProfilesModal
    :open="profilesModalOpen"
    @close="profilesModalOpen = false"
  />

  <RemoteControlModal
    :open="remoteModalOpen"
    @close="remoteModalOpen = false"
    @status-changed="(running) => (remoteRunning = running)"
  />

  <ZeroHourModal
    :open="zeroHourModalOpen"
    :status="zeroHourStatus"
    @close="zeroHourModalOpen = false"
  />

  <!-- Fullscreen Zero Hour Editorial Overlay rendered safely inside main window (zero WebView2 deadlock) -->
  <ZeroHourOverlay
    v-if="zeroHourStatus.overlay_active"
    :initial-status="zeroHourStatus"
  />
</template>
