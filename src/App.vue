<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from "vue";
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
import { useLumaFlowState } from "./composables/useLumaFlowState";
import { useAudioTelemetry } from "./composables/useAudioTelemetry";
import { useDevices } from "./composables/useDevices";
import { usePartyAnimation } from "./composables/usePartyAnimation";
import { useUpdater } from "./composables/useUpdater";
import { rgbToCss, type MoodKind } from "./types/lumaflow";

const ambientRef = ref<InstanceType<typeof AmbientBackground> | null>(null);
const spectrumRef = ref<InstanceType<typeof SpectrumCanvas> | null>(null);
const spectrumShockwaveRef = ref<HTMLElement | null>(null);
const partySlamRef = ref<HTMLElement | null>(null);

const {
  config,
  media,
  mood,
  aiModelStatus,
  reccobeatsStatus,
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
  <!-- Clean Dark Translucent Frameless Window Shell over native Windows 11 Mica Blur -->
  <div
    class="w-full h-full flex flex-col rounded-3xl overflow-hidden relative bg-[rgba(14,14,18,0.74)] border border-white/[0.10] shadow-[inset_0_1px_0_rgba(255,255,255,0.14)]"
  >
    <!-- Live 2-Orb Ambient Background with subtle PAAAARTY/Drop breathing -->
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
        class="glass-popover rounded-full px-10 py-4 opacity-0 flex items-center gap-3.5"
        :style="{
          boxShadow: `inset 0 1px 0 rgba(255,255,255,0.22), 0 24px 64px ${rgbToCss(primaryAccent, 0.45)}`,
        }"
      >
        <span
          class="w-3 h-3 rounded-full"
          :style="{
            backgroundColor: rgbToCss(primaryAccent),
            boxShadow: `0 0 16px ${rgbToCss(primaryAccent)}`,
          }"
        />
        <span class="font-display text-3xl font-extrabold text-white tracking-wider">
          PAAAARTY
        </span>
      </div>
    </div>

    <!-- Frameless TitleBar with Two-Section System / Process Loopback Selector -->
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
      @select-audio-source="selectAudioSource"
      @refresh-audio-sources="refreshAudioSources"
      @open-updater="openUpdaterModal"
    />

    <!-- Clean Editorial Workspace Shell -->
    <main class="relative z-10 flex-1 overflow-y-auto glass-scroll px-7 pb-7 pt-2 flex flex-col gap-6">
      <!-- TOP ROW: Hero Now Playing (452px) + Full-Height Epic FFT Spectrum -->
      <div class="grid grid-cols-1 lg:grid-cols-[452px_1fr] gap-6 lg:h-[360px] shrink-0">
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
        />

        <section
          class="party-stagger-item glass-panel rounded-[20px] h-[290px] lg:h-full p-6 flex flex-col relative overflow-hidden"
        >
          <div
            ref="spectrumShockwaveRef"
            class="absolute inset-0 rounded-[20px] pointer-events-none opacity-0"
            :style="{
              boxShadow: `inset 0 0 42px ${rgbToCss(primaryAccent, 0.55)}, inset 0 0 80px ${rgbToCss(secondaryAccent, 0.30)}`,
            }"
          />

          <div class="absolute top-6 left-7 right-7 z-10 flex items-center justify-between pointer-events-none">
            <span class="font-mono-tech text-[11px] text-white/40 tracking-wide">
              FFT · 60 Hz
            </span>

            <div
              class="pointer-events-auto flex items-center gap-2.5 text-[11px] text-white/45"
              title="Citlivost audio analyzátoru"
            >
              <SlidersHorizontal class="w-3.5 h-3.5" :stroke-width="1.6" />
              <input
                type="range"
                min="0.3"
                max="2.5"
                step="0.05"
                :value="config.audio_sensitivity"
                @input="handleSensitivityInput"
                class="apple-slider w-24"
              />
            </div>
          </div>

          <div class="w-full h-full pt-4">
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

      <!-- MIDDLE ROW: Slim Editorial Control Dock -->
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

      <!-- BOTTOM ROW: Balanced Full-Width Devices & Zones -->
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
</template>
