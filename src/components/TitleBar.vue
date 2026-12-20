<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  AppWindow,
  ArrowUpCircle,
  Check,
  ChevronDown,
  Minus,
  RefreshCw,
  Speaker,
  Square,
  X,
} from "lucide-vue-next";
import type { AudioAppSession } from "../types/lumaflow";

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
  return props.selectedAudioDevice || props.audioDevice || "Celý systém (WASAPI)";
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
    class="h-12 px-6 flex items-center justify-between shrink-0 relative z-30"
  >
    <!-- Left: Art Display Wordmark (Syne) -->
    <div data-tauri-drag-region class="flex items-center gap-2.5">
      <span class="font-display text-[17px] font-extrabold tracking-tight text-white/95">
        LumaFlow
      </span>
    </div>

    <!-- Center: Two-Section Liquid Glass Audio Source Selector + Discreet Update Pill -->
    <div class="flex items-center gap-2 font-ui">
      <div ref="popoverRef" class="relative">
      <button
        type="button"
        @click="toggleOpen"
        class="glass-control rounded-full px-3.5 py-1.5 flex items-center gap-2 text-[11.5px] font-medium text-white/85 cursor-pointer max-w-[300px]"
        title="Zvolit zdroj zvuku: Celý systém (WASAPI) nebo konkrétní aplikace (Process Loopback)"
      >
        <span
          class="w-1.5 h-1.5 rounded-full shrink-0 transition-colors duration-300"
          :class="
            audioCaptureMode === 'fallback'
              ? 'bg-amber-400'
              : audioActive
                ? 'bg-emerald-400'
                : 'bg-white/30'
          "
        />
        <AppWindow
          v-if="isProcessMode"
          class="w-3.5 h-3.5 text-white/55 shrink-0"
          :stroke-width="1.6"
        />
        <Speaker
          v-else
          class="w-3.5 h-3.5 text-white/55 shrink-0"
          :stroke-width="1.6"
        />
        <span class="truncate">{{ triggerLabel }}</span>
        <ChevronDown
          class="w-3.5 h-3.5 text-white/45 shrink-0 transition-transform duration-200"
          :stroke-width="1.6"
          :class="open ? 'rotate-180' : ''"
        />
      </button>

      <!-- Custom Two-Section Popover -->
      <Transition name="popover-fade">
        <div
          v-if="open"
          class="glass-popover absolute left-1/2 -translate-x-1/2 mt-2.5 w-88 rounded-[20px] p-2.5 z-50"
        >
          <!-- Section 1: Whole System (WASAPI Loopback) -->
          <div class="flex items-center justify-between px-2.5 pt-1 pb-1.5">
            <span class="text-[10.5px] font-medium uppercase tracking-widest text-white/40">
              Celý systém (WASAPI)
            </span>
            <button
              type="button"
              @click="handleRefresh"
              class="text-[10.5px] text-white/45 hover:text-white flex items-center gap-1 cursor-pointer"
              title="Obnovit seznam zařízení a běžících aplikací"
            >
              <RefreshCw
                class="w-3 h-3"
                :stroke-width="1.6"
                :class="refreshing ? 'animate-spin' : ''"
              />
              <span>Obnovit</span>
            </button>
          </div>

          <div class="max-h-36 overflow-y-auto glass-scroll flex flex-col gap-0.5">
            <button
              type="button"
              @click="selectSystemDevice(null)"
              class="w-full rounded-xl px-3 py-2 flex items-center justify-between gap-2 text-left transition-colors cursor-pointer"
              :class="
                !isProcessMode && selectedAudioDevice === null
                  ? 'bg-white/12 text-white'
                  : 'text-white/75 hover:bg-white/[0.06] hover:text-white'
              "
            >
              <div class="flex items-center gap-2.5 min-w-0">
                <Speaker class="w-3.5 h-3.5 text-white/55 shrink-0" :stroke-width="1.6" />
                <div class="min-w-0">
                  <span class="text-xs font-medium block truncate">Výchozí výstup Windows</span>
                  <span class="text-[10.5px] text-white/40 block truncate">
                    {{ audioDevice || "Celý systémový zvuk" }}
                  </span>
                </div>
              </div>
              <Check
                v-if="!isProcessMode && selectedAudioDevice === null"
                class="w-3.5 h-3.5 text-white shrink-0"
                :stroke-width="1.75"
              />
            </button>

            <button
              v-for="dev in availableAudioDevices"
              :key="dev"
              type="button"
              @click="selectSystemDevice(dev)"
              class="w-full rounded-xl px-3 py-2 flex items-center justify-between gap-2 text-left transition-colors cursor-pointer"
              :class="
                !isProcessMode && selectedAudioDevice === dev
                  ? 'bg-white/12 text-white'
                  : 'text-white/75 hover:bg-white/[0.06] hover:text-white'
              "
            >
              <span class="text-xs font-medium truncate pl-6">{{ dev }}</span>
              <Check
                v-if="!isProcessMode && selectedAudioDevice === dev"
                class="w-3.5 h-3.5 text-white shrink-0"
                :stroke-width="1.75"
              />
            </button>
          </div>

          <!-- Section 2: Specific Application (Windows Process Loopback) -->
          <div class="mt-2.5 pt-2.5 border-t border-white/[0.07]">
            <div class="px-2.5 pb-1.5 flex items-center justify-between">
              <span class="text-[10.5px] font-medium uppercase tracking-widest text-white/40">
                Konkrétní aplikace (Process Loopback)
              </span>
            </div>

            <div
              v-if="availableAudioApps.length === 0"
              class="px-3 py-2.5 text-[11px] text-white/40"
            >
              Žádná aktivní audio aplikace nebyla detekována. Spusťte přehrávání (např. Spotify) a
              klikněte na Obnovit.
            </div>

            <div v-else class="max-h-40 overflow-y-auto glass-scroll flex flex-col gap-0.5">
              <button
                v-for="app in availableAudioApps"
                :key="`${app.pid}-${app.exe_name}`"
                type="button"
                @click="selectApp(app)"
                class="w-full rounded-xl px-3 py-2 flex items-center justify-between gap-2 text-left transition-colors cursor-pointer"
                :class="
                  selectedTargetApp?.toLowerCase() === app.exe_name.toLowerCase()
                    ? 'bg-white/12 text-white'
                    : 'text-white/75 hover:bg-white/[0.06] hover:text-white'
                "
              >
                <div class="flex items-center gap-2.5 min-w-0">
                  <AppWindow class="w-3.5 h-3.5 text-white/55 shrink-0" :stroke-width="1.6" />
                  <div class="min-w-0">
                    <span class="text-xs font-medium block truncate">{{ app.display_name }}</span>
                    <span class="font-mono-tech text-[10px] text-white/40 block truncate">
                      {{ app.exe_name }} · PID {{ app.pid }}
                    </span>
                  </div>
                </div>
                <Check
                  v-if="selectedTargetApp?.toLowerCase() === app.exe_name.toLowerCase()"
                  class="w-3.5 h-3.5 text-white shrink-0"
                  :stroke-width="1.75"
                />
              </button>
            </div>
          </div>

          <!-- Graceful Fallback Status Note -->
          <div
            v-if="audioStatusNote"
            class="mt-2.5 rounded-2xl bg-amber-400/10 px-3 py-2 text-[11px] text-amber-200/90 leading-snug"
          >
            {{ audioStatusNote }}
          </div>
        </div>
      </Transition>
      </div>

      <!-- Discreet Liquid Glass In-App Update Badge (only shown when a signed release is available) -->
      <button
        v-if="updateAvailable && latestVersion"
        type="button"
        @click="emit('open-updater')"
        class="glass-control rounded-full px-3 py-1.5 flex items-center gap-1.5 text-[11px] font-medium text-white/90 hover:text-white ring-1 ring-white/15 cursor-pointer"
        :title="`Dostupná aktualizace LumaFlow v${latestVersion}`"
      >
        <ArrowUpCircle
          class="w-3.5 h-3.5 text-emerald-400 shrink-0"
          :stroke-width="1.6"
          :class="isUpdating ? 'animate-pulse' : ''"
        />
        <span class="font-mono-tech">
          {{ isUpdating ? `${updateProgress ?? 0}%` : `v${latestVersion}` }}
        </span>
      </button>
    </div>

    <!-- Right: Minimal Apple-thin Window Controls -->
    <div class="flex items-center gap-1">
      <button
        type="button"
        @click="handleMinimize"
        class="w-7 h-7 rounded-full flex items-center justify-center text-white/45 hover:text-white hover:bg-white/10 transition cursor-pointer"
        title="Minimalizovat"
      >
        <Minus class="w-3.5 h-3.5" :stroke-width="1.6" />
      </button>
      <button
        type="button"
        @click="handleToggleMaximize"
        class="w-7 h-7 rounded-full flex items-center justify-center text-white/45 hover:text-white hover:bg-white/10 transition cursor-pointer"
        title="Maximalizovat / Obnovit"
      >
        <Square class="w-3 h-3" :stroke-width="1.6" />
      </button>
      <button
        type="button"
        @click="handleClose"
        class="w-7 h-7 rounded-full flex items-center justify-center text-white/45 hover:text-white hover:bg-white/12 transition cursor-pointer"
        title="Zavřít"
      >
        <X class="w-3.5 h-3.5" :stroke-width="1.6" />
      </button>
    </div>
  </header>
</template>
