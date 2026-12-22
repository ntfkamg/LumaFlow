<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import {
  AlertTriangle,
  Download,
  FileJson2,
  Languages,
  Search,
  Trash2,
  Upload,
  X,
} from "lucide-vue-next";
import { useI18n } from "../i18n/useI18n";
import type { ProfileSettings, TrackProfileSummary } from "../types/lumaflow";

const { locale, t, setLocale } = useI18n();

const props = defineProps<{
  open: boolean;
}>();

const emit = defineEmits<{
  (e: "close"): void;
}>();

const ALL_NATIVE_SOURCES = [
  "Spotify.exe",
  "Tidal.exe",
  "AppleMusic.exe",
  "foobar2000.exe",
  "vlc.exe",
];

const ALL_BROWSER_SOURCES = [
  "chrome.exe",
  "msedge.exe",
  "brave.exe",
  "firefox.exe",
];

const profiles = ref<TrackProfileSummary[]>([]);
const settings = ref<ProfileSettings>({
  auto_learn_enabled: false,
  enabled_native_sources: [...ALL_NATIVE_SOURCES],
  allow_browsers: false,
  enabled_browser_sources: [...ALL_BROWSER_SOURCES],
});
const searchQuery = ref("");
const confirmClearAll = ref(false);
const busy = ref(false);
const feedback = ref<string | null>(null);
const feedbackIsError = ref(false);

const filteredProfiles = computed(() => {
  const q = searchQuery.value.trim().toLowerCase();
  if (!q) return profiles.value;
  return profiles.value.filter(
    (p) =>
      p.artist.toLowerCase().includes(q) ||
      p.title.toLowerCase().includes(q) ||
      (p.source_hint ?? "").toLowerCase().includes(q)
  );
});

function formatDuration(ms: number): string {
  const totalSec = Math.max(0, Math.round(ms / 1000));
  const m = Math.floor(totalSec / 60);
  const s = totalSec % 60;
  return `${m}:${String(s).padStart(2, "0")}`;
}

function showFeedback(msg: string, isError = false) {
  feedback.value = msg;
  feedbackIsError.value = isError;
}

async function refreshAll() {
  busy.value = true;
  try {
    const [list, cfg] = await Promise.all([
      invoke<TrackProfileSummary[]>("list_track_profiles"),
      invoke<ProfileSettings>("get_profile_settings"),
    ]);
    profiles.value = list;
    settings.value = cfg;
  } catch (err) {
    showFeedback(String(err), true);
  } finally {
    busy.value = false;
  }
}

watch(
  () => props.open,
  (isOpen) => {
    if (isOpen) {
      feedback.value = null;
      confirmClearAll.value = false;
      void refreshAll();
    }
  },
  { immediate: true }
);

async function saveSettings(next: ProfileSettings) {
  try {
    settings.value = await invoke<ProfileSettings>("set_profile_settings", { settings: next });
  } catch (err) {
    showFeedback(String(err), true);
  }
}

function toggleAutoLearn() {
  void saveSettings({
    ...settings.value,
    auto_learn_enabled: !settings.value.auto_learn_enabled,
  });
}

function toggleNativeSource(src: string) {
  const exists = settings.value.enabled_native_sources.some(
    (s) => s.toLowerCase() === src.toLowerCase()
  );
  const nextList = exists
    ? settings.value.enabled_native_sources.filter((s) => s.toLowerCase() !== src.toLowerCase())
    : [...settings.value.enabled_native_sources, src];
  void saveSettings({ ...settings.value, enabled_native_sources: nextList });
}

function toggleAllowBrowsers() {
  void saveSettings({
    ...settings.value,
    allow_browsers: !settings.value.allow_browsers,
  });
}

function toggleBrowserSource(src: string) {
  const exists = settings.value.enabled_browser_sources.some(
    (s) => s.toLowerCase() === src.toLowerCase()
  );
  const nextList = exists
    ? settings.value.enabled_browser_sources.filter((s) => s.toLowerCase() !== src.toLowerCase())
    : [...settings.value.enabled_browser_sources, src];
  void saveSettings({ ...settings.value, enabled_browser_sources: nextList });
}

async function handleExportOne(key: string) {
  busy.value = true;
  try {
    const saved = await invoke<string | null>("export_track_profile", { key });
    if (saved) {
      showFeedback(t("profiles.feedbackExported", { path: saved }));
    }
  } catch (err) {
    showFeedback(String(err), true);
  } finally {
    busy.value = false;
  }
}

async function handleExportAll() {
  busy.value = true;
  try {
    const saved = await invoke<string | null>("export_all_track_profiles");
    if (saved) {
      showFeedback(t("profiles.feedbackExportedAll", { path: saved }));
    }
  } catch (err) {
    showFeedback(String(err), true);
  } finally {
    busy.value = false;
  }
}

async function handleImport() {
  busy.value = true;
  try {
    const count = await invoke<number | null>("import_track_profile");
    if (count !== null) {
      profiles.value = await invoke<TrackProfileSummary[]>("list_track_profiles");
      showFeedback(
        count === 1
          ? t("profiles.feedbackImportedOne")
          : t("profiles.feedbackImportedMany", { count })
      );
    }
  } catch (err) {
    showFeedback(String(err), true);
  } finally {
    busy.value = false;
  }
}

async function handleDeleteOne(key: string) {
  busy.value = true;
  try {
    profiles.value = await invoke<TrackProfileSummary[]>("delete_track_profile", { key });
    showFeedback(t("profiles.feedbackDeleted"));
  } catch (err) {
    showFeedback(String(err), true);
  } finally {
    busy.value = false;
  }
}

async function handleClearAll() {
  if (!confirmClearAll.value) {
    confirmClearAll.value = true;
    return;
  }
  busy.value = true;
  try {
    const removed = await invoke<number>("clear_track_profiles");
    profiles.value = [];
    confirmClearAll.value = false;
    showFeedback(t("profiles.feedbackCleared", { count: removed }));
  } catch (err) {
    showFeedback(String(err), true);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <Teleport to="body">
    <Transition name="modal-backdrop">
      <div
        v-if="open"
        class="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-4 font-ui"
        @click.self="emit('close')"
      >
        <div
          class="modal-sheet aether-popover w-full max-w-3xl p-7 flex flex-col gap-6 max-h-[88vh] overflow-y-auto aether-scroll"
        >
          <!-- Editorial Header -->
          <div class="flex items-start justify-between gap-4 pb-4 border-b border-[var(--aether-rule)]">
            <div>
              <div class="flex items-center gap-2.5">
                <span class="aether-kicker">{{ t("profiles.kicker") }}</span>
                <span class="font-mono-tech text-[10px] text-[var(--aether-text-muted)]">
                  SCHEMA V1 · .LUMA
                </span>
              </div>
              <h2 class="aether-headline text-xl font-bold mt-1.5">
                {{ t("profiles.title") }}
              </h2>
              <p class="text-xs text-[var(--aether-text-secondary)] mt-1">
                {{ t("profiles.subtitle") }}
              </p>
            </div>
            <button
              type="button"
              @click="emit('close')"
              class="w-8 h-8 rounded-[4px] aether-control flex items-center justify-center text-[var(--aether-text-secondary)] hover:text-[var(--aether-text-primary)] cursor-pointer shrink-0"
              :title="t('nav.close')"
            >
              <X class="w-4 h-4" :stroke-width="1.5" />
            </button>
          </div>

          <!-- Opt-in Auto-Learn Toggle (.luma) -->
          <div class="rounded-[4px] bg-[var(--aether-bg)] border border-[var(--aether-rule)] p-4 flex items-start justify-between gap-4">
            <div class="min-w-0">
              <span class="text-xs font-semibold text-[var(--aether-text-primary)] block">
                {{ t("profiles.autoLearnTitle") }}
              </span>
              <p class="text-[11px] text-[var(--aether-text-secondary)] mt-1 leading-relaxed">
                {{ t("profiles.autoLearnDesc") }}
              </p>
            </div>
            <button
              type="button"
              role="switch"
              :aria-checked="settings.auto_learn_enabled"
              @click="toggleAutoLearn"
              class="w-8 h-4 rounded-[2px] p-0.5 transition-colors duration-150 flex items-center shrink-0 cursor-pointer mt-0.5"
              :class="settings.auto_learn_enabled ? 'bg-[var(--aether-text-primary)]' : 'bg-white/12'"
            >
              <span
                class="w-3 h-3 rounded-[1px] transition-transform duration-150"
                :class="
                  settings.auto_learn_enabled
                    ? 'translate-x-4 bg-[var(--aether-bg)]'
                    : 'translate-x-0 bg-[var(--aether-text-secondary)]'
                "
              />
            </button>
          </div>

          <!-- Global Actions + Search -->
          <div class="flex flex-wrap items-center justify-between gap-3">
            <div class="relative flex-1 min-w-[220px]">
              <Search
                class="w-3.5 h-3.5 text-[var(--aether-text-muted)] absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none"
                :stroke-width="1.5"
              />
              <input
                v-model="searchQuery"
                type="text"
                :placeholder="t('profiles.searchPlaceholder')"
                class="aether-input w-full pl-9 pr-3 py-2 text-xs"
              />
            </div>

            <div class="flex items-center gap-2 flex-wrap">
              <button
                type="button"
                :disabled="busy"
                @click="handleImport"
                class="bg-[var(--aether-text-primary)] text-[var(--aether-bg)] rounded-[4px] px-3.5 py-2 text-xs font-semibold flex items-center gap-1.5 hover:opacity-90 transition cursor-pointer disabled:opacity-40"
              >
                <Upload class="w-3.5 h-3.5" :stroke-width="1.6" />
                <span>{{ t("profiles.import") }}</span>
              </button>

              <button
                type="button"
                :disabled="busy || profiles.length === 0"
                @click="handleExportAll"
                class="aether-control px-3 py-2 text-xs font-medium flex items-center gap-1.5 cursor-pointer disabled:opacity-35"
              >
                <Download class="w-3.5 h-3.5" :stroke-width="1.5" />
                <span>{{ t("profiles.exportAll") }}</span>
              </button>

              <button
                type="button"
                :disabled="busy || profiles.length === 0"
                @click="handleClearAll"
                class="aether-control px-3 py-2 text-xs font-medium flex items-center gap-1.5 cursor-pointer disabled:opacity-35"
                :class="confirmClearAll ? 'border-rose-400/50 text-rose-300' : 'text-rose-300/80 hover:text-rose-200'"
              >
                <Trash2 class="w-3.5 h-3.5" :stroke-width="1.5" />
                <span>{{ confirmClearAll ? t("profiles.confirmClearAll") : t("profiles.clearAll") }}</span>
              </button>
            </div>
          </div>

          <!-- Saved Track Profiles List -->
          <div class="flex flex-col gap-2">
            <div class="flex items-center justify-between">
              <span class="aether-kicker">{{ t("profiles.savedTracks") }}</span>
              <span class="font-mono-tech text-[10.5px] text-[var(--aether-text-muted)]">
                {{ filteredProfiles.length }} / {{ profiles.length }}
              </span>
            </div>

            <div
              v-if="filteredProfiles.length === 0"
              class="rounded-[4px] bg-[var(--aether-bg)] border border-[var(--aether-rule)] px-5 py-7 text-center"
            >
              <FileJson2
                class="w-6 h-6 text-[var(--aether-text-muted)] mx-auto mb-2"
                :stroke-width="1.4"
              />
              <p class="text-xs text-[var(--aether-text-secondary)]">
                {{ profiles.length === 0 ? t("profiles.empty") : t("profiles.noMatch") }}
              </p>
            </div>

            <div
              v-else
              class="rounded-[4px] border border-[var(--aether-rule)] divide-y divide-[var(--aether-rule)] max-h-60 overflow-y-auto aether-scroll bg-[var(--aether-bg)]"
            >
              <div
                v-for="item in filteredProfiles"
                :key="item.key"
                class="px-3.5 py-2.5 flex items-center justify-between gap-3 hover:bg-[var(--aether-surface-1)] transition-colors"
              >
                <div class="min-w-0 flex-1">
                  <div class="flex items-center gap-2 min-w-0">
                    <span class="text-xs font-semibold text-[var(--aether-text-primary)] truncate">
                      {{ item.title }}
                    </span>
                    <span class="text-[11px] text-[var(--aether-text-muted)] shrink-0">—</span>
                    <span class="text-xs text-[var(--aether-text-secondary)] truncate">
                      {{ item.artist }}
                    </span>
                  </div>
                  <div class="flex items-center gap-3 mt-0.5 font-mono-tech text-[10.5px] text-[var(--aether-text-muted)]">
                    <span>{{ formatDuration(item.duration_ms) }}</span>
                    <span>{{ item.segment_count }} seg.</span>
                    <span v-if="item.source_hint" class="text-[var(--aether-text-secondary)]">
                      {{ item.source_hint }}
                    </span>
                  </div>
                </div>

                <div class="flex items-center gap-1.5 shrink-0">
                  <button
                    type="button"
                    :disabled="busy"
                    @click="handleExportOne(item.key)"
                    class="aether-control px-2.5 py-1 text-[11px] font-medium flex items-center gap-1 cursor-pointer disabled:opacity-35"
                    :title="t('profiles.exportOneTitle')"
                  >
                    <Download class="w-3 h-3" :stroke-width="1.5" />
                    <span>.luma</span>
                  </button>
                  <button
                    type="button"
                    :disabled="busy"
                    @click="handleDeleteOne(item.key)"
                    class="w-7 h-7 rounded-[4px] flex items-center justify-center text-[var(--aether-text-muted)] hover:text-rose-300 hover:bg-[var(--aether-surface-2)] transition cursor-pointer disabled:opacity-35"
                    :title="t('profiles.deleteOneTitle')"
                  >
                    <Trash2 class="w-3.5 h-3.5" :stroke-width="1.5" />
                  </button>
                </div>
              </div>
            </div>
          </div>

          <!-- SMTC Source Whitelist Settings -->
          <div class="pt-5 border-t border-[var(--aether-rule)] flex flex-col gap-4">
            <div>
              <span class="aether-kicker">{{ t("profiles.whitelistKicker") }}</span>
              <p class="text-[11.5px] text-[var(--aether-text-secondary)] mt-1">
                {{ t("profiles.whitelistDesc") }}
              </p>
            </div>

            <!-- Native Desktop Players -->
            <div class="flex flex-col gap-2">
              <span class="aether-kicker text-[9.5px]">{{ t("profiles.nativePlayers") }}</span>
              <div class="flex flex-wrap gap-2">
                <button
                  v-for="src in ALL_NATIVE_SOURCES"
                  :key="src"
                  type="button"
                  @click="toggleNativeSource(src)"
                  class="px-3 py-1.5 rounded-[4px] font-mono-tech text-[11px] border transition-colors cursor-pointer"
                  :class="
                    settings.enabled_native_sources.some((s) => s.toLowerCase() === src.toLowerCase())
                      ? 'bg-[var(--aether-surface-2)] text-[var(--aether-text-primary)] border-[var(--aether-rule-strong)]'
                      : 'bg-transparent text-[var(--aether-text-muted)] border-[var(--aether-rule)] hover:text-[var(--aether-text-secondary)]'
                  "
                >
                  {{ src }}
                </button>
              </div>
            </div>

            <!-- Browser Opt-In Toggle + Explicit Warning -->
            <div class="rounded-[4px] bg-[var(--aether-bg)] border border-[var(--aether-rule)] p-4 flex flex-col gap-3">
              <div class="flex items-center justify-between gap-3">
                <div>
                  <span class="text-xs font-semibold text-[var(--aether-text-primary)] block">
                    {{ t("profiles.allowBrowsers") }}
                  </span>
                  <span class="text-[11px] text-[var(--aether-text-muted)]">
                    chrome.exe, msedge.exe, brave.exe, firefox.exe
                  </span>
                </div>
                <button
                  type="button"
                  role="switch"
                  :aria-checked="settings.allow_browsers"
                  @click="toggleAllowBrowsers"
                  class="w-8 h-4 rounded-[2px] p-0.5 transition-colors duration-150 flex items-center shrink-0 cursor-pointer"
                  :class="settings.allow_browsers ? 'bg-[var(--aether-text-primary)]' : 'bg-white/12'"
                >
                  <span
                    class="w-3 h-3 rounded-[1px] transition-transform duration-150"
                    :class="
                      settings.allow_browsers
                        ? 'translate-x-4 bg-[var(--aether-bg)]'
                        : 'translate-x-0 bg-[var(--aether-text-secondary)]'
                    "
                  />
                </button>
              </div>

              <div class="rounded-[4px] bg-amber-500/10 border border-amber-400/20 px-3 py-2 flex items-start gap-2 text-[11px] text-amber-200/90 leading-relaxed">
                <AlertTriangle class="w-3.5 h-3.5 text-amber-300/85 shrink-0 mt-0.5" :stroke-width="1.5" />
                <span>
                  {{ t("profiles.browserWarning") }}
                </span>
              </div>

              <div v-if="settings.allow_browsers" class="flex flex-wrap gap-2 pt-1">
                <button
                  v-for="src in ALL_BROWSER_SOURCES"
                  :key="src"
                  type="button"
                  @click="toggleBrowserSource(src)"
                  class="px-3 py-1.5 rounded-[4px] font-mono-tech text-[11px] border transition-colors cursor-pointer"
                  :class="
                    settings.enabled_browser_sources.some((s) => s.toLowerCase() === src.toLowerCase())
                      ? 'bg-[var(--aether-surface-2)] text-[var(--aether-text-primary)] border-[var(--aether-rule-strong)]'
                      : 'bg-transparent text-[var(--aether-text-muted)] border-[var(--aether-rule)] hover:text-[var(--aether-text-secondary)]'
                  "
                >
                  {{ src }}
                </button>
              </div>
            </div>
          </div>

          <!-- Language Switcher (CZ / EN) -->
          <div class="pt-4 border-t border-[var(--aether-rule)] flex items-center justify-between gap-4">
            <div class="flex items-center gap-2">
              <Languages class="w-3.5 h-3.5 text-[var(--aether-text-muted)]" :stroke-width="1.5" />
              <span class="aether-kicker">{{ t("profiles.languageSection") }}</span>
            </div>

            <div class="inline-flex items-center gap-1 p-0.5 rounded-[4px] bg-[var(--aether-bg)] border border-[var(--aether-rule)]">
              <button
                type="button"
                @click="setLocale('cs')"
                class="px-3 py-1 rounded-[2px] text-[11px] font-medium transition-colors cursor-pointer"
                :class="
                  locale === 'cs'
                    ? 'bg-[var(--aether-text-primary)] text-[var(--aether-bg)]'
                    : 'text-[var(--aether-text-secondary)] hover:text-[var(--aether-text-primary)]'
                "
              >
                Čeština (CZ)
              </button>
              <button
                type="button"
                @click="setLocale('en')"
                class="px-3 py-1 rounded-[2px] text-[11px] font-medium transition-colors cursor-pointer"
                :class="
                  locale === 'en'
                    ? 'bg-[var(--aether-text-primary)] text-[var(--aether-bg)]'
                    : 'text-[var(--aether-text-secondary)] hover:text-[var(--aether-text-primary)]'
                "
              >
                English (EN)
              </button>
            </div>
          </div>

          <!-- Feedback line -->
          <p
            v-if="feedback"
            class="text-xs font-ui"
            :class="feedbackIsError ? 'text-rose-300' : 'text-emerald-300'"
          >
            {{ feedback }}
          </p>
        </div>
      </div>
    </Transition>
  </Teleport>
</template>
