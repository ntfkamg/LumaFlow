<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import {
  AlertTriangle,
  Check,
  Play,
  Sparkles,
  Square,
  Timer,
  X,
} from "lucide-vue-next";
import { useI18n } from "../i18n/useI18n";
import {
  hexToRgb,
  rgbToHex,
  type AfterZeroHourAction,
  type ZeroHourConfig,
  type ZeroHourPreset,
  type ZeroHourStatus,
} from "../types/lumaflow";

const { t } = useI18n();

const props = defineProps<{
  open: boolean;
  status: ZeroHourStatus;
}>();

const emit = defineEmits<{
  (e: "close"): void;
}>();

const PRESETS: ZeroHourPreset[] = [
  "new_year_fireworks",
  "epic_burst",
  "golden_cascade",
  "strobe_finale",
];

const AFTER_ACTIONS: AfterZeroHourAction[] = [
  "return_to_sync",
  "stay_off",
  "ambient_hold",
];

const enabled = ref(false);
const targetDateTimeLocal = ref("");
const countdownSeconds = ref(10);
const showDurationSeconds = ref(60);
const countdownColorHex = ref("#ffc45c");
const peakColorHex = ref("#ffffff");
const backgroundBrightness = ref(0.0);
const preset = ref<ZeroHourPreset>("new_year_fireworks");
const afterAction = ref<AfterZeroHourAction>("return_to_sync");

const busy = ref(false);
const feedback = ref<string | null>(null);
const feedbackIsError = ref(false);

function toDateTimeLocalString(tsMs: number): string {
  const d = new Date(tsMs);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(
    d.getHours()
  )}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
}

function nextMidnightMs(): number {
  const now = new Date();
  const next = new Date(
    now.getFullYear(),
    now.getMonth(),
    now.getDate() + 1,
    0,
    0,
    0,
    0
  );
  return next.getTime();
}

function nextNewYearMidnightMs(): number {
  const now = new Date();
  const target = new Date(now.getFullYear() + 1, 0, 1, 0, 0, 0, 0);
  return target.getTime();
}

function formatRemainingDuration(totalSecs: number): string {
  const s = Math.max(0, Math.floor(totalSecs));
  const days = Math.floor(s / 86400);
  const hrs = Math.floor((s % 86400) / 3600);
  const mins = Math.floor((s % 3600) / 60);
  const secs = s % 60;
  const pad = (n: number) => String(n).padStart(2, "0");
  if (days > 0) {
    return `${days}d ${pad(hrs)}:${pad(mins)}:${pad(secs)}`;
  }
  return `${pad(hrs)}:${pad(mins)}:${pad(secs)}`;
}

const isLiveActive = computed(
  () => props.status.state === "countdown" || props.status.state === "show"
);

const statusLine = computed(() => {
  if (props.status.state === "countdown") {
    return t("zeroHour.statusCountdown", {
      secs: String(Math.max(0, props.status.seconds_remaining)).padStart(2, "0"),
    });
  }
  if (props.status.state === "show") {
    return t("zeroHour.statusShow", {
      secs: Math.max(0, props.status.seconds_remaining),
    });
  }
  if (props.status.enabled && props.status.seconds_remaining > 0) {
    return t("zeroHour.statusScheduled", {
      time: formatRemainingDuration(props.status.seconds_remaining),
    });
  }
  return t("zeroHour.statusIdle");
});

function setFeedback(msg: string, isError = false) {
  feedback.value = msg;
  feedbackIsError.value = isError;
}

function hydrateFromConfig(cfg: ZeroHourConfig) {
  enabled.value = cfg.enabled;
  const ts = cfg.target_timestamp_ms > 0 ? cfg.target_timestamp_ms : nextMidnightMs();
  targetDateTimeLocal.value = toDateTimeLocalString(ts);
  countdownSeconds.value = cfg.countdown_seconds;
  showDurationSeconds.value = cfg.show_duration_seconds;
  countdownColorHex.value = rgbToHex({
    r: cfg.countdown_color[0],
    g: cfg.countdown_color[1],
    b: cfg.countdown_color[2],
  });
  peakColorHex.value = rgbToHex({
    r: cfg.countdown_peak_color[0],
    g: cfg.countdown_peak_color[1],
    b: cfg.countdown_peak_color[2],
  });
  backgroundBrightness.value = cfg.background_brightness;
  preset.value = cfg.preset;
  afterAction.value = cfg.after_action;
}

async function loadConfig() {
  try {
    const cfg = await invoke<ZeroHourConfig>("get_zero_hour_config");
    hydrateFromConfig(cfg);
  } catch (err) {
    setFeedback(String(err), true);
  }
}

watch(
  () => props.open,
  (isOpen) => {
    if (isOpen) {
      feedback.value = null;
      void loadConfig();
    }
  },
  { immediate: true }
);

function buildConfigPayload(): ZeroHourConfig | null {
  const parsed = Date.parse(targetDateTimeLocal.value);
  if (Number.isNaN(parsed)) {
    setFeedback(t("zeroHour.invalidTime"), true);
    return null;
  }
  const c1 = hexToRgb(countdownColorHex.value);
  const c2 = hexToRgb(peakColorHex.value);
  return {
    enabled: enabled.value,
    target_timestamp_ms: parsed,
    countdown_seconds: Math.max(3, Math.min(120, Math.round(Number(countdownSeconds.value) || 10))),
    countdown_color: [c1.r, c1.g, c1.b],
    countdown_peak_color: [c2.r, c2.g, c2.b],
    background_brightness: Math.max(0, Math.min(1, Number(backgroundBrightness.value) || 0)),
    preset: preset.value,
    show_duration_seconds: Math.max(
      5,
      Math.min(600, Math.round(Number(showDurationSeconds.value) || 60))
    ),
    after_action: afterAction.value,
  };
}

function applyQuickTime(kind: "midnight" | "new_year" | "one_min") {
  const ts =
    kind === "midnight"
      ? nextMidnightMs()
      : kind === "new_year"
        ? nextNewYearMidnightMs()
        : Date.now() + 60_000;
  targetDateTimeLocal.value = toDateTimeLocalString(ts);
  enabled.value = true;
}

async function handleSave() {
  const payload = buildConfigPayload();
  if (!payload) return;
  busy.value = true;
  feedback.value = null;
  try {
    const saved = await invoke<ZeroHourConfig>("set_zero_hour_config", { config: payload });
    hydrateFromConfig(saved);
    setFeedback(t("zeroHour.savedFeedback"));
  } catch (err) {
    setFeedback(String(err), true);
  } finally {
    busy.value = false;
  }
}

async function handleTestNow() {
  const payload = buildConfigPayload();
  if (!payload) return;
  busy.value = true;
  feedback.value = null;
  try {
    // Persist user's chosen colors/preset/floor before triggering the non-destructive 10s test
    await invoke<ZeroHourConfig>("set_zero_hour_config", { config: payload });
    await invoke<ZeroHourStatus>("trigger_zero_hour_test");
    setFeedback(t("zeroHour.testStarted"));
  } catch (err) {
    setFeedback(String(err), true);
  } finally {
    busy.value = false;
  }
}

async function handleCancel() {
  busy.value = true;
  feedback.value = null;
  try {
    await invoke<ZeroHourStatus>("cancel_zero_hour");
    await loadConfig();
    setFeedback(t("zeroHour.cancelledFeedback"));
  } catch (err) {
    setFeedback(String(err), true);
  } finally {
    busy.value = false;
  }
}

function presetTitle(p: ZeroHourPreset): string {
  return t(`zeroHour.preset.${p}`);
}

function presetDesc(p: ZeroHourPreset): string {
  return t(`zeroHour.preset.${p}Desc`);
}

function afterActionTitle(a: AfterZeroHourAction): string {
  return t(`zeroHour.after.${a}`);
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
          class="modal-sheet aether-popover w-full max-w-2xl p-7 flex flex-col gap-6 max-h-[90vh] overflow-y-auto aether-scroll"
        >
          <!-- Editorial Header -->
          <div class="flex items-start justify-between gap-4 pb-4 border-b border-[var(--aether-rule)]">
            <div>
              <div class="flex items-center gap-2.5 flex-wrap">
                <span class="aether-kicker">{{ t("zeroHour.kicker") }}</span>
                <span
                  class="inline-flex items-center gap-1.5 font-mono-tech text-[10.5px] px-2 py-0.5 rounded-[2px] border"
                  :class="
                    isLiveActive
                      ? 'border-[var(--aether-accent-rule)] text-[var(--aether-text-primary)] bg-[var(--aether-surface-2)]'
                      : props.status.enabled
                        ? 'border-amber-400/35 text-amber-200/90 bg-amber-500/10'
                        : 'border-[var(--aether-rule)] text-[var(--aether-text-muted)]'
                  "
                >
                  <span
                    class="w-1.5 h-1.5 rounded-full"
                    :class="
                      isLiveActive
                        ? 'bg-emerald-400 animate-pulse'
                        : props.status.enabled
                          ? 'bg-amber-400'
                          : 'bg-[var(--aether-text-muted)]'
                    "
                  />
                  {{ statusLine }}
                </span>
              </div>
              <h2 class="aether-headline text-xl font-bold mt-1.5">
                {{ t("zeroHour.title") }}
              </h2>
              <p class="text-xs text-[var(--aether-text-secondary)] mt-1">
                {{ t("zeroHour.subtitle") }}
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

          <!-- Master Enable Switch + Quick Presets + DateTime Picker -->
          <div class="rounded-[4px] bg-[var(--aether-bg)] border border-[var(--aether-rule)] p-4 flex flex-col gap-4">
            <div class="flex items-start justify-between gap-4">
              <div class="flex items-start gap-3 min-w-0">
                <div class="w-8 h-8 rounded-[4px] bg-[var(--aether-surface-2)] border border-[var(--aether-rule)] flex items-center justify-center shrink-0 mt-0.5">
                  <Timer class="w-4 h-4 text-[var(--aether-text-primary)]" :stroke-width="1.5" />
                </div>
                <div class="min-w-0">
                  <span class="text-xs font-semibold text-[var(--aether-text-primary)] block">
                    {{ t("zeroHour.enableTitle") }}
                  </span>
                  <p class="text-[11px] text-[var(--aether-text-secondary)] mt-1 leading-relaxed">
                    {{ t("zeroHour.enableDesc") }}
                  </p>
                </div>
              </div>

              <button
                type="button"
                role="switch"
                :aria-checked="enabled"
                @click="enabled = !enabled"
                class="w-9 h-5 rounded-[2px] p-0.5 transition-colors duration-150 flex items-center shrink-0 cursor-pointer mt-0.5"
                :class="enabled ? 'bg-[var(--aether-text-primary)]' : 'bg-white/12'"
              >
                <span
                  class="w-4 h-4 rounded-[1px] transition-transform duration-150"
                  :class="
                    enabled
                      ? 'translate-x-4 bg-[var(--aether-bg)]'
                      : 'translate-x-0 bg-[var(--aether-text-secondary)]'
                  "
                />
              </button>
            </div>

            <div class="pt-3 border-t border-[var(--aether-rule)] flex flex-col gap-2.5">
              <span class="aether-kicker text-[9.5px]">{{ t("zeroHour.targetTime") }}</span>

              <div class="flex flex-wrap gap-2">
                <button
                  type="button"
                  @click="applyQuickTime('midnight')"
                  class="aether-control px-2.5 py-1.5 text-[11px] font-medium cursor-pointer"
                >
                  {{ t("zeroHour.quickMidnight") }}
                </button>
                <button
                  type="button"
                  @click="applyQuickTime('new_year')"
                  class="aether-control px-2.5 py-1.5 text-[11px] font-medium cursor-pointer"
                >
                  {{ t("zeroHour.quickNewYear") }}
                </button>
                <button
                  type="button"
                  @click="applyQuickTime('one_min')"
                  class="aether-control px-2.5 py-1.5 text-[11px] font-medium cursor-pointer"
                >
                  {{ t("zeroHour.quickOneMin") }}
                </button>
              </div>

              <input
                v-model="targetDateTimeLocal"
                type="datetime-local"
                step="1"
                class="aether-input font-mono-tech text-xs px-3 py-2 w-full sm:w-72"
              />
            </div>
          </div>

          <!-- Show Preset Selection -->
          <div class="flex flex-col gap-3">
            <div class="flex items-center gap-2">
              <Sparkles class="w-3.5 h-3.5 text-[var(--aether-text-muted)]" :stroke-width="1.5" />
              <span class="aether-kicker">{{ t("zeroHour.presetSection") }}</span>
            </div>

            <div class="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
              <button
                v-for="p in PRESETS"
                :key="p"
                type="button"
                @click="preset = p"
                class="rounded-[4px] p-3.5 text-left border transition-colors cursor-pointer flex flex-col gap-1"
                :class="
                  preset === p
                    ? 'bg-[var(--aether-surface-2)] border-[var(--aether-rule-strong)] text-[var(--aether-text-primary)]'
                    : 'bg-[var(--aether-bg)] border-[var(--aether-rule)] text-[var(--aether-text-secondary)] hover:bg-[var(--aether-surface-1)]'
                "
              >
                <div class="flex items-center justify-between gap-2">
                  <span class="text-xs font-semibold">{{ presetTitle(p) }}</span>
                  <Check
                    v-if="preset === p"
                    class="w-3.5 h-3.5 text-[var(--aether-text-primary)] shrink-0"
                    :stroke-width="1.75"
                  />
                </div>
                <p class="text-[11px] text-[var(--aether-text-muted)] leading-snug">
                  {{ presetDesc(p) }}
                </p>
              </button>
            </div>

            <!-- Photosensitivity warning specifically for StrobeFinale -->
            <div
              v-if="preset === 'strobe_finale'"
              class="rounded-[4px] bg-amber-500/10 border border-amber-400/25 px-3.5 py-2.5 flex items-start gap-2.5 text-[11px] text-amber-200/95 leading-relaxed"
            >
              <AlertTriangle class="w-4 h-4 text-amber-300 shrink-0 mt-0.5" :stroke-width="1.5" />
              <span>{{ t("zeroHour.strobeWarning") }}</span>
            </div>
          </div>

          <!-- Timing & After-Show Action -->
          <div class="pt-4 border-t border-[var(--aether-rule)] flex flex-col gap-3.5">
            <span class="aether-kicker">{{ t("zeroHour.timingSection") }}</span>

            <div class="grid grid-cols-1 sm:grid-cols-2 gap-4">
              <label class="flex flex-col gap-1.5">
                <div class="flex items-center justify-between text-[11px] text-[var(--aether-text-secondary)]">
                  <span>{{ t("zeroHour.countdownSeconds") }}</span>
                  <span class="font-mono-tech text-[var(--aether-text-primary)]">{{ countdownSeconds }} s</span>
                </div>
                <input
                  v-model.number="countdownSeconds"
                  type="range"
                  min="3"
                  max="120"
                  step="1"
                  class="aether-slider"
                />
              </label>

              <label class="flex flex-col gap-1.5">
                <div class="flex items-center justify-between text-[11px] text-[var(--aether-text-secondary)]">
                  <span>{{ t("zeroHour.showDuration") }}</span>
                  <span class="font-mono-tech text-[var(--aether-text-primary)]">{{ showDurationSeconds }} s</span>
                </div>
                <input
                  v-model.number="showDurationSeconds"
                  type="range"
                  min="5"
                  max="600"
                  step="5"
                  class="aether-slider"
                />
              </label>
            </div>

            <div class="flex flex-col gap-1.5">
              <span class="text-[11px] text-[var(--aether-text-secondary)]">
                {{ t("zeroHour.afterAction") }}
              </span>
              <div class="grid grid-cols-1 sm:grid-cols-3 gap-2">
                <button
                  v-for="act in AFTER_ACTIONS"
                  :key="act"
                  type="button"
                  @click="afterAction = act"
                  class="px-3 py-2 rounded-[4px] text-[11.5px] font-medium border transition-colors cursor-pointer text-center"
                  :class="
                    afterAction === act
                      ? 'bg-[var(--aether-text-primary)] text-[var(--aether-bg)] border-transparent font-semibold'
                      : 'bg-[var(--aether-bg)] text-[var(--aether-text-secondary)] border-[var(--aether-rule)] hover:text-[var(--aether-text-primary)]'
                  "
                >
                  {{ afterActionTitle(act) }}
                </button>
              </div>
            </div>
          </div>

          <!-- Countdown Colors & Floor Brightness -->
          <div class="pt-4 border-t border-[var(--aether-rule)] flex flex-col gap-4">
            <span class="aether-kicker">{{ t("zeroHour.colorsSection") }}</span>

            <div class="grid grid-cols-1 sm:grid-cols-2 gap-4">
              <label class="flex items-center justify-between gap-3 rounded-[4px] bg-[var(--aether-bg)] border border-[var(--aether-rule)] px-3.5 py-2.5 cursor-pointer">
                <div class="min-w-0">
                  <span class="text-[11.5px] text-[var(--aether-text-primary)] block">
                    {{ t("zeroHour.countdownColor") }}
                  </span>
                  <span class="font-mono-tech text-[10.5px] text-[var(--aether-text-muted)] uppercase">
                    {{ countdownColorHex }}
                  </span>
                </div>
                <input
                  v-model="countdownColorHex"
                  type="color"
                  class="w-7 h-7 rounded-[2px] bg-transparent border-0 cursor-pointer shrink-0"
                />
              </label>

              <label class="flex items-center justify-between gap-3 rounded-[4px] bg-[var(--aether-bg)] border border-[var(--aether-rule)] px-3.5 py-2.5 cursor-pointer">
                <div class="min-w-0">
                  <span class="text-[11.5px] text-[var(--aether-text-primary)] block">
                    {{ t("zeroHour.peakColor") }}
                  </span>
                  <span class="font-mono-tech text-[10.5px] text-[var(--aether-text-muted)] uppercase">
                    {{ peakColorHex }}
                  </span>
                </div>
                <input
                  v-model="peakColorHex"
                  type="color"
                  class="w-7 h-7 rounded-[2px] bg-transparent border-0 cursor-pointer shrink-0"
                />
              </label>
            </div>

            <label class="flex flex-col gap-1.5">
              <div class="flex items-center justify-between text-[11px]">
                <span class="text-[var(--aether-text-secondary)]">
                  {{ t("zeroHour.bgBrightness") }}
                </span>
                <span class="font-mono-tech text-[var(--aether-text-primary)]">
                  {{ Math.round(backgroundBrightness * 100) }}%
                </span>
              </div>
              <input
                v-model.number="backgroundBrightness"
                type="range"
                min="0"
                max="1"
                step="0.01"
                class="aether-slider"
              />
              <span class="text-[10.5px] text-[var(--aether-text-muted)]">
                {{ t("zeroHour.bgBlackout") }}
              </span>
            </label>
          </div>

          <!-- Feedback -->
          <p
            v-if="feedback"
            class="text-xs font-ui"
            :class="feedbackIsError ? 'text-rose-300' : 'text-emerald-300'"
          >
            {{ feedback }}
          </p>

          <!-- Footer Controls -->
          <div class="flex flex-wrap items-center justify-between gap-2.5 pt-4 border-t border-[var(--aether-rule)]">
            <div class="flex items-center gap-2 flex-wrap">
              <button
                type="button"
                :disabled="busy"
                @click="handleTestNow"
                class="aether-control px-3.5 py-2 text-xs font-medium flex items-center gap-1.5 cursor-pointer disabled:opacity-40"
              >
                <Play class="w-3.5 h-3.5" :stroke-width="1.5" />
                <span>{{ t("zeroHour.testNow") }}</span>
              </button>

              <button
                v-if="isLiveActive || props.status.enabled"
                type="button"
                :disabled="busy"
                @click="handleCancel"
                class="aether-control px-3.5 py-2 text-xs font-medium text-rose-300 hover:text-rose-200 border-rose-400/35 flex items-center gap-1.5 cursor-pointer disabled:opacity-40"
              >
                <Square class="w-3 h-3" :stroke-width="1.6" />
                <span>{{ t("zeroHour.cancelActive") }}</span>
              </button>
            </div>

            <button
              type="button"
              :disabled="busy"
              @click="handleSave"
              class="bg-[var(--aether-text-primary)] text-[var(--aether-bg)] rounded-[4px] px-5 py-2 text-xs font-semibold hover:opacity-90 transition cursor-pointer disabled:opacity-40"
            >
              {{ t("zeroHour.save") }}
            </button>
          </div>
        </div>
      </div>
    </Transition>
  </Teleport>
</template>
