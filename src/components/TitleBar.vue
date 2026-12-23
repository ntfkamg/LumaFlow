<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  AppWindow,
  ArrowUpCircle,
  Check,
  ChevronDown,
  FileJson2,
  Minus,
  RefreshCw,
  Smartphone,
  Speaker,
  Square,
  Timer,
  X,
} from "lucide-vue-next";
import type { AudioAppSession, ZeroHourStatus } from "../types/lumaflow";
import { useI18n } from "../i18n/useI18n";

const { locale, t, setLocale } = useI18n();

const props = defineProps<{
  audioActive: boolean;
  audioDevice: string;
  audioCaptureMode: string;
  audioStatusNote: string | null;
  availableAudioDevices: string[];
  availableAudioApps: AudioAppSession[];
  selectedAudioDevice: string | null;
  selectedTargetPid: number | null;
  selectedTargetApp: string | null;
  updateAvailable?: boolean;
  latestVersion?: string | null;
  isUpdating?: boolean;
  updateProgress?: number;
  remoteRunning?: boolean;
  zeroHourStatus?: ZeroHourStatus;
}>();

const emit = defineEmits<{
  (
    e: "select-audio-source",
    payload: {
      deviceName: string | null;
      targetPid: number | null;
      targetApp: string | null;
    }
  ): void;
  (e: "refresh-audio-sources"): void;
  (e: "open-updater"): void;
  (e: "open-profiles"): void;
  (e: "open-remote"): void;
  (e: "open-zero-hour"): void;
}>();

const appWindow = getCurrentWindow();
const open = ref(false);
const popoverRef = ref<HTMLElement | null>(null);
const refreshing = ref(false);

const triggerLabel = computed(() => {
  if (props.selectedTargetApp) {
    const clean = props.selectedTargetApp.replace(/\.exe$/i, "");
    return props.audioCaptureMode === "process" ? `${clean} · App` : `${clean} (Fallback)`;
  }
  return props.selectedAudioDevice || props.audioDevice || t("nav.systemAudio");
});

const isProcessMode = computed(
  () => props.selectedTargetPid !== null || props.selectedTargetApp !== null
);

function toggleOpen() {
  open.value = !open.value;
  if (open.value) {
    emit("refresh-audio-sources");
  }
}

function handleRefresh() {
  refreshing.value = true;
  emit("refresh-audio-sources");
  window.setTimeout(() => {
    refreshing.value = false;
  }, 450);
}

function selectSystemDevice(deviceName: string | null) {
  emit("select-audio-source", {
    deviceName,
    targetPid: null,
    targetApp: null,
  });
  open.value = false;
}

function selectApp(app: AudioAppSession) {
  emit("select-audio-source", {
    deviceName: props.selectedAudioDevice,
    targetPid: app.pid,
    targetApp: app.exe_name,
  });
  open.value = false;
}

function handleClickOutside(event: MouseEvent) {
  if (!open.value) return;
  const el = popoverRef.value;
  if (el && !el.contains(event.target as Node)) {
    open.value = false;
  }
}

async function handleMinimize() {
  await appWindow.minimize();
}

async function handleToggleMaximize() {
  await appWindow.toggleMaximize();
}

async function handleClose() {
  await appWindow.close();
}

onMounted(() => {
  window.addEventListener("mousedown", handleClickOutside);
});

onBeforeUnmount(() => {
  window.removeEventListener("mousedown", handleClickOutside);
});
</script>

<template>
  <header
    data-tauri-drag-region
    class="h-12 px-8 flex items-center justify-between shrink-0 relative z-30 border-b border-[var(--aether-rule)] bg-[var(--aether-bg)]"
  >
    <!-- Left: Editorial Masthead Wordmark -->
    <div data-tauri-drag-region class="flex items-center gap-3">
      <span
        class="w-1.5 h-1.5 rounded-full shrink-0"
        :style="{ backgroundColor: 'var(--aether-accent)' }"
      />
      <span class="font-display text-[15px] font-extrabold uppercase tracking-[0.12em] text-[var(--aether-text-primary)]">
        LumaFlow
      </span>
      <span class="hidden sm:inline aether-kicker border-l border-[var(--aether-rule)] pl-3">
        Aether Studio
      </span>
    </div>

    <!-- Center: Sharp Two-Section Audio Source Selector + Discreet Update Pill -->
    <div class="flex items-center gap-2 font-ui">
      <div ref="popoverRef" class="relative">
        <button
          type="button"
          @click="toggleOpen"
          class="aether-control px-3 py-1.5 flex items-center gap-2 text-[11.5px] font-medium cursor-pointer max-w-[310px]"
          :title="t('nav.audioSourceTitle')"
        >
          <span
            class="w-1.5 h-1.5 rounded-full shrink-0"
            :class="
              audioCaptureMode === 'fallback'
                ? 'bg-amber-400'
                : audioActive
                  ? 'bg-emerald-400'
                  : 'bg-[var(--aether-text-muted)]'
            "
          />
          <AppWindow
            v-if="isProcessMode"
            class="w-3.5 h-3.5 text-[var(--aether-text-secondary)] shrink-0"
            :stroke-width="1.5"
          />
          <Speaker
            v-else
            class="w-3.5 h-3.5 text-[var(--aether-text-secondary)] shrink-0"
            :stroke-width="1.5"
          />
          <span class="truncate">{{ triggerLabel }}</span>
          <ChevronDown
            class="w-3.5 h-3.5 text-[var(--aether-text-muted)] shrink-0 transition-transform duration-150"
            :stroke-width="1.5"
            :class="open ? 'rotate-180' : ''"
          />
        </button>

        <!-- Matte Editorial Two-Section Popover (ZERO backdrop-filter) -->
        <Transition name="popover-fade">
          <div
            v-if="open"
            class="aether-popover absolute left-1/2 -translate-x-1/2 mt-2 w-88 p-2.5 z-50"
          >
            <!-- Section 1: Whole System (WASAPI Loopback) -->
            <div class="flex items-center justify-between px-2 pt-1 pb-2">
              <span class="aether-kicker">{{ t("nav.systemAudio") }}</span>
              <button
                type="button"
                @click="handleRefresh"
                class="text-[10.5px] text-[var(--aether-text-secondary)] hover:text-[var(--aether-text-primary)] flex items-center gap-1 cursor-pointer"
                :title="t('nav.refresh')"
              >
                <RefreshCw
                  class="w-3 h-3"
                  :stroke-width="1.5"
                  :class="refreshing ? 'animate-spin' : ''"
                />
                <span>{{ t("nav.refresh") }}</span>
              </button>
            </div>

            <div class="max-h-36 overflow-y-auto aether-scroll flex flex-col gap-0.5">
              <button
                type="button"
                @click="selectSystemDevice(null)"
                class="w-full rounded-[4px] px-2.5 py-2 flex items-center justify-between gap-2 text-left transition-colors cursor-pointer"
                :class="
                  !isProcessMode && selectedAudioDevice === null
                    ? 'bg-[var(--aether-surface-2)] text-[var(--aether-text-primary)]'
                    : 'text-[var(--aether-text-secondary)] hover:bg-[var(--aether-surface-ghost)] hover:text-[var(--aether-text-primary)]'
                "
              >
                <div class="flex items-center gap-2.5 min-w-0">
                  <Speaker class="w-3.5 h-3.5 text-[var(--aether-text-muted)] shrink-0" :stroke-width="1.5" />
                  <div class="min-w-0">
                    <span class="text-xs font-medium block truncate">{{ t("nav.defaultOutput") }}</span>
                    <span class="text-[10.5px] text-[var(--aether-text-muted)] block truncate">
                      {{ audioDevice || t("nav.wholeSystemSound") }}
                    </span>
                  </div>
                </div>
                <Check
                  v-if="!isProcessMode && selectedAudioDevice === null"
                  class="w-3.5 h-3.5 text-[var(--aether-text-primary)] shrink-0"
                  :stroke-width="1.75"
                />
              </button>

              <button
                v-for="dev in availableAudioDevices"
                :key="dev"
                type="button"
                @click="selectSystemDevice(dev)"
                class="w-full rounded-[4px] px-2.5 py-2 flex items-center justify-between gap-2 text-left transition-colors cursor-pointer"
                :class="
                  !isProcessMode && selectedAudioDevice === dev
                    ? 'bg-[var(--aether-surface-2)] text-[var(--aether-text-primary)]'
                    : 'text-[var(--aether-text-secondary)] hover:bg-[var(--aether-surface-ghost)] hover:text-[var(--aether-text-primary)]'
                "
              >
                <span class="text-xs font-medium truncate pl-6">{{ dev }}</span>
                <Check
                  v-if="!isProcessMode && selectedAudioDevice === dev"
                  class="w-3.5 h-3.5 text-[var(--aether-text-primary)] shrink-0"
                  :stroke-width="1.75"
                />
              </button>
            </div>

            <!-- Section 2: Specific Application (Windows Process Loopback) -->
            <div class="mt-2.5 pt-2.5 border-t border-[var(--aether-rule)]">
              <div class="px-2 pb-1.5 flex items-center justify-between">
                <span class="aether-kicker">{{ t("nav.specificApp") }}</span>
              </div>

              <div
                v-if="availableAudioApps.length === 0"
                class="px-2.5 py-2 text-[11px] text-[var(--aether-text-muted)]"
              >
                {{ t("nav.noActiveApp") }}
              </div>

              <div v-else class="max-h-40 overflow-y-auto aether-scroll flex flex-col gap-0.5">
                <button
                  v-for="app in availableAudioApps"
                  :key="`${app.pid}-${app.exe_name}`"
                  type="button"
                  @click="selectApp(app)"
                  class="w-full rounded-[4px] px-2.5 py-2 flex items-center justify-between gap-2 text-left transition-colors cursor-pointer"
                  :class="
                    selectedTargetApp?.toLowerCase() === app.exe_name.toLowerCase()
                      ? 'bg-[var(--aether-surface-2)] text-[var(--aether-text-primary)]'
                      : 'text-[var(--aether-text-secondary)] hover:bg-[var(--aether-surface-ghost)] hover:text-[var(--aether-text-primary)]'
                  "
                >
                  <div class="flex items-center gap-2.5 min-w-0">
                    <AppWindow class="w-3.5 h-3.5 text-[var(--aether-text-muted)] shrink-0" :stroke-width="1.5" />
                    <div class="min-w-0">
                      <span class="text-xs font-medium block truncate">{{ app.display_name }}</span>
                      <span class="font-mono-tech text-[10px] text-[var(--aether-text-muted)] block truncate">
                        {{ app.exe_name }} · PID {{ app.pid }}
                      </span>
                    </div>
                  </div>
                  <Check
                    v-if="selectedTargetApp?.toLowerCase() === app.exe_name.toLowerCase()"
                    class="w-3.5 h-3.5 text-[var(--aether-text-primary)] shrink-0"
                    :stroke-width="1.75"
                  />
                </button>
              </div>
            </div>

            <!-- Graceful Fallback Status Note -->
            <div
              v-if="audioStatusNote"
              class="mt-2.5 rounded-[4px] bg-amber-500/10 border border-amber-400/20 px-2.5 py-2 text-[11px] text-amber-200/90 leading-snug"
            >
              {{ audioStatusNote }}
            </div>
          </div>
        </Transition>
      </div>

      <!-- Profiles (.luma) Manager Trigger -->
      <button
        type="button"
        @click="emit('open-profiles')"
        class="aether-control px-2.5 py-1.5 flex items-center gap-1.5 text-[11px] font-medium text-[var(--aether-text-secondary)] hover:text-[var(--aether-text-primary)] cursor-pointer"
        :title="t('nav.profilesTitle')"
      >
        <FileJson2 class="w-3.5 h-3.5" :stroke-width="1.5" />
        <span class="hidden md:inline">{{ t("nav.profiles") }}</span>
      </button>

      <!-- Zero Hour Scheduled Override Trigger -->
      <button
        type="button"
        @click="emit('open-zero-hour')"
        class="aether-control px-2.5 py-1.5 flex items-center gap-1.5 text-[11px] font-medium text-[var(--aether-text-secondary)] hover:text-[var(--aether-text-primary)] cursor-pointer"
        :style="
          zeroHourStatus?.state === 'countdown' || zeroHourStatus?.state === 'show'
            ? { borderColor: 'var(--aether-accent-rule)' }
            : undefined
        "
        :title="t('nav.zeroHourTitle')"
      >
        <span
          v-if="zeroHourStatus?.state === 'countdown' || zeroHourStatus?.state === 'show'"
          class="w-1.5 h-1.5 rounded-full animate-pulse shrink-0"
          :style="{ backgroundColor: 'var(--aether-accent)' }"
        />
        <span
          v-else-if="zeroHourStatus?.enabled"
          class="w-1.5 h-1.5 rounded-full bg-amber-400 shrink-0"
        />
        <Timer class="w-3.5 h-3.5" :stroke-width="1.5" />
        <span
          v-if="zeroHourStatus?.state === 'countdown'"
          class="font-mono-tech text-[var(--aether-text-primary)]"
        >
          T-{{ String(Math.max(0, zeroHourStatus.seconds_remaining)).padStart(2, "0") }}
        </span>
        <span
          v-else-if="zeroHourStatus?.state === 'show'"
          class="font-mono-tech text-[var(--aether-text-primary)]"
        >
          00:00
        </span>
        <span v-else class="hidden md:inline">{{ t("nav.zeroHour") }}</span>
      </button>

      <!-- LAN Mobile Remote Trigger -->
      <button
        type="button"
        @click="emit('open-remote')"
        class="aether-control px-2.5 py-1.5 flex items-center gap-1.5 text-[11px] font-medium text-[var(--aether-text-secondary)] hover:text-[var(--aether-text-primary)] cursor-pointer"
        :style="remoteRunning ? { borderColor: 'var(--aether-accent-rule)' } : undefined"
        :title="t('nav.remoteTitle')"
      >
        <span
          v-if="remoteRunning"
          class="w-1.5 h-1.5 rounded-full bg-emerald-400 shrink-0"
        />
        <Smartphone class="w-3.5 h-3.5" :stroke-width="1.5" />
        <span class="hidden md:inline">{{ t("nav.remote") }}</span>
      </button>

      <!-- Compact CZ / EN Editorial Language Switcher -->
      <div
        class="aether-segment-track inline-flex items-center p-0.5 font-mono-tech text-[10px]"
        :title="t('nav.language')"
      >
        <button
          type="button"
          @click="setLocale('cs')"
          class="px-1.5 py-0.5 rounded-[2px] transition-colors cursor-pointer"
          :class="
            locale === 'cs'
              ? 'bg-[var(--aether-text-primary)] text-[var(--aether-bg)] font-semibold'
              : 'text-[var(--aether-text-muted)] hover:text-[var(--aether-text-primary)]'
          "
        >
          CZ
        </button>
        <button
          type="button"
          @click="setLocale('en')"
          class="px-1.5 py-0.5 rounded-[2px] transition-colors cursor-pointer"
          :class="
            locale === 'en'
              ? 'bg-[var(--aether-text-primary)] text-[var(--aether-bg)] font-semibold'
              : 'text-[var(--aether-text-muted)] hover:text-[var(--aether-text-primary)]'
          "
        >
          EN
        </button>
      </div>

      <!-- Discreet In-App Update Badge -->
      <button
        v-if="updateAvailable && latestVersion"
        type="button"
        @click="emit('open-updater')"
        class="aether-control px-2.5 py-1.5 flex items-center gap-1.5 text-[11px] font-medium cursor-pointer"
        :style="{ borderColor: 'var(--aether-accent-rule)' }"
        :title="t('nav.updateAvailable', { version: latestVersion })"
      >
        <ArrowUpCircle
          class="w-3.5 h-3.5 text-emerald-400 shrink-0"
          :stroke-width="1.5"
          :class="isUpdating ? 'animate-pulse' : ''"
        />
        <span class="font-mono-tech">
          {{ isUpdating ? `${updateProgress ?? 0}%` : `v${latestVersion}` }}
        </span>
      </button>
    </div>

    <!-- Right: Sharp Editorial Window Controls -->
    <div class="flex items-center gap-1">
      <button
        type="button"
        @click="handleMinimize"
        class="w-7 h-7 rounded-[4px] flex items-center justify-center text-[var(--aether-text-muted)] hover:text-[var(--aether-text-primary)] hover:bg-[var(--aether-surface-2)] transition cursor-pointer"
        :title="t('nav.minimize')"
      >
        <Minus class="w-3.5 h-3.5" :stroke-width="1.5" />
      </button>
      <button
        type="button"
        @click="handleToggleMaximize"
        class="w-7 h-7 rounded-[4px] flex items-center justify-center text-[var(--aether-text-muted)] hover:text-[var(--aether-text-primary)] hover:bg-[var(--aether-surface-2)] transition cursor-pointer"
        :title="t('nav.maximize')"
      >
        <Square class="w-3 h-3" :stroke-width="1.5" />
      </button>
      <button
        type="button"
        @click="handleClose"
        class="w-7 h-7 rounded-[4px] flex items-center justify-center text-[var(--aether-text-muted)] hover:text-[var(--aether-text-primary)] hover:bg-rose-500/20 transition cursor-pointer"
        :title="t('nav.close')"
      >
        <X class="w-3.5 h-3.5" :stroke-width="1.5" />
      </button>
    </div>
  </header>
</template>
