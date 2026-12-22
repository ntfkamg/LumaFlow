<script setup lang="ts">
import { onBeforeUnmount, ref, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { Check, Copy, RefreshCw, Shield, Smartphone, Wifi, X } from "lucide-vue-next";
import { useI18n } from "../i18n/useI18n";
import type { RemoteInfo, RemoteSettings } from "../types/lumaflow";

const { t } = useI18n();

const props = defineProps<{
  open: boolean;
}>();

const emit = defineEmits<{
  (e: "close"): void;
  (e: "status-changed", running: boolean): void;
}>();

const info = ref<RemoteInfo>({
  enabled: false,
  running: false,
  port: 3777,
  hostname: "lumaflow",
  pin: "",
  mdns_url: "http://lumaflow.local:3777",
  ip_url: null,
  local_ip: null,
  qr_svg: "",
  connected_clients: 0,
  last_error: null,
});

const pinDraft = ref("");
const hostnameDraft = ref("lumaflow");
const portDraft = ref(3777);
const busy = ref(false);
const feedback = ref<string | null>(null);
const feedbackIsError = ref(false);
const copiedKey = ref<"mdns" | "ip" | null>(null);

let pollTimer: number | null = null;

function setFeedback(msg: string, isError = false) {
  feedback.value = msg;
  feedbackIsError.value = isError;
}

function syncDraftsFromInfo(next: RemoteInfo) {
  info.value = next;
  pinDraft.value = next.pin;
  hostnameDraft.value = next.hostname;
  portDraft.value = next.port;
  emit("status-changed", next.running);
}

async function refreshInfo(syncInputs = true) {
  try {
    const next = await invoke<RemoteInfo>("get_remote_info");
    if (syncInputs) {
      syncDraftsFromInfo(next);
    } else {
      info.value = next;
      emit("status-changed", next.running);
    }
  } catch (err) {
    setFeedback(String(err), true);
  }
}

function stopPoll() {
  if (pollTimer !== null) {
    window.clearInterval(pollTimer);
    pollTimer = null;
  }
}

function startPoll() {
  stopPoll();
  pollTimer = window.setInterval(() => {
    if (props.open && info.value.enabled) {
      void refreshInfo(false);
    }
  }, 2500);
}

watch(
  () => props.open,
  (isOpen) => {
    if (isOpen) {
      feedback.value = null;
      void refreshInfo(true);
      startPoll();
    } else {
      stopPoll();
    }
  },
  { immediate: true }
);

onBeforeUnmount(stopPoll);

async function toggleEnabled() {
  busy.value = true;
  feedback.value = null;
  try {
    const payload: RemoteSettings = {
      enabled: !info.value.enabled,
      port: Number(portDraft.value) || 3777,
      hostname: hostnameDraft.value.trim() || "lumaflow",
      pin: pinDraft.value.trim(),
    };
    const next = await invoke<RemoteInfo>("set_remote_settings", { settings: payload });
    syncDraftsFromInfo(next);
  } catch (err) {
    setFeedback(String(err), true);
  } finally {
    busy.value = false;
  }
}

async function handleSavePin() {
  busy.value = true;
  feedback.value = null;
  try {
    const next = await invoke<RemoteInfo>("set_remote_pin", { pin: pinDraft.value.trim() });
    syncDraftsFromInfo(next);
    setFeedback(t("remote.pinSaved"));
  } catch (err) {
    setFeedback(String(err), true);
  } finally {
    busy.value = false;
  }
}

async function handleRegeneratePin() {
  busy.value = true;
  feedback.value = null;
  try {
    const next = await invoke<RemoteInfo>("regenerate_remote_pin");
    syncDraftsFromInfo(next);
    setFeedback(t("remote.pinRegenerated"));
  } catch (err) {
    setFeedback(String(err), true);
  } finally {
    busy.value = false;
  }
}

async function handleSaveNetwork() {
  busy.value = true;
  feedback.value = null;
  try {
    const payload: RemoteSettings = {
      enabled: info.value.enabled,
      port: Number(portDraft.value) || 3777,
      hostname: hostnameDraft.value.trim() || "lumaflow",
      pin: info.value.pin,
    };
    const next = await invoke<RemoteInfo>("set_remote_settings", { settings: payload });
    syncDraftsFromInfo(next);
    setFeedback(t("remote.networkSaved"));
  } catch (err) {
    setFeedback(String(err), true);
  } finally {
    busy.value = false;
  }
}

async function copyUrl(key: "mdns" | "ip", text: string) {
  try {
    await navigator.clipboard.writeText(text);
    copiedKey.value = key;
    window.setTimeout(() => {
      if (copiedKey.value === key) copiedKey.value = null;
    }, 1500);
  } catch {
    // Fallback ignored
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
          class="modal-sheet aether-popover w-full max-w-2xl p-7 flex flex-col gap-6 max-h-[88vh] overflow-y-auto aether-scroll"
        >
          <!-- Editorial Header -->
          <div class="flex items-start justify-between gap-4 pb-4 border-b border-[var(--aether-rule)]">
            <div>
              <div class="flex items-center gap-2.5">
                <span class="aether-kicker">{{ t("remote.kicker") }}</span>
                <span class="inline-flex items-center gap-1.5 font-mono-tech text-[10px] text-[var(--aether-text-secondary)]">
                  <span
                    class="w-1.5 h-1.5 rounded-full"
                    :class="info.running ? 'bg-emerald-400' : 'bg-[var(--aether-text-muted)]'"
                  />
                  {{
                    info.running
                      ? t("remote.statusRunning", { count: info.connected_clients })
                      : t("remote.statusStopped")
                  }}
                </span>
              </div>
              <h2 class="aether-headline text-xl font-bold mt-1.5">
                {{ t("remote.title") }}
              </h2>
              <p class="text-xs text-[var(--aether-text-secondary)] mt-1">
                {{ t("remote.subtitle") }}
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

          <!-- Master Opt-In / Immediate Opt-Out Toggle -->
          <div class="rounded-[4px] bg-[var(--aether-bg)] border border-[var(--aether-rule)] p-4 flex items-start justify-between gap-4">
            <div class="flex items-start gap-3 min-w-0">
              <div class="w-8 h-8 rounded-[4px] bg-[var(--aether-surface-2)] border border-[var(--aether-rule)] flex items-center justify-center shrink-0 mt-0.5">
                <Smartphone class="w-4 h-4 text-[var(--aether-text-primary)]" :stroke-width="1.5" />
              </div>
              <div class="min-w-0">
                <span class="text-xs font-semibold text-[var(--aether-text-primary)] block">
                  {{ t("remote.toggleTitle") }}
                </span>
                <p class="text-[11px] text-[var(--aether-text-secondary)] mt-1 leading-relaxed">
                  {{ t("remote.toggleDesc") }}
                </p>
              </div>
            </div>

            <button
              type="button"
              role="switch"
              :disabled="busy"
              :aria-checked="info.enabled"
              @click="toggleEnabled"
              class="w-9 h-5 rounded-[2px] p-0.5 transition-colors duration-150 flex items-center shrink-0 cursor-pointer disabled:opacity-40 mt-0.5"
              :class="info.enabled ? 'bg-[var(--aether-text-primary)]' : 'bg-white/12'"
            >
              <span
                class="w-4 h-4 rounded-[1px] transition-transform duration-150"
                :class="
                  info.enabled
                    ? 'translate-x-4 bg-[var(--aether-bg)]'
                    : 'translate-x-0 bg-[var(--aether-text-secondary)]'
                "
              />
            </button>
          </div>

          <!-- QR Code + mDNS & Fallback IP (only when enabled) -->
          <div
            v-if="info.enabled"
            class="grid grid-cols-1 sm:grid-cols-[200px_1fr] gap-5 items-center rounded-[4px] bg-[var(--aether-bg)] border border-[var(--aether-rule)] p-5"
          >
            <div class="flex flex-col items-center gap-2">
              <div
                v-if="info.qr_svg"
                class="w-[184px] h-[184px] rounded-[4px] overflow-hidden border border-[var(--aether-rule-strong)] bg-[#f4f3ef] flex items-center justify-center [&>svg]:w-full [&>svg]:h-full"
                v-html="info.qr_svg"
              />
              <span class="font-mono-tech text-[10px] text-[var(--aether-text-muted)] text-center">
                {{ t("remote.scanQr") }}
              </span>
            </div>

            <div class="flex flex-col gap-3.5 min-w-0">
              <!-- Primary mDNS URL -->
              <div class="flex flex-col gap-1">
                <span class="aether-kicker text-[9.5px]">{{ t("remote.mdnsLabel") }}</span>
                <div class="flex items-center gap-2">
                  <code class="flex-1 min-w-0 truncate font-mono-tech text-xs text-[var(--aether-text-primary)] bg-[var(--aether-surface-1)] border border-[var(--aether-rule)] rounded-[4px] px-3 py-2">
                    {{ info.mdns_url }}
                  </code>
                  <button
                    type="button"
                    @click="copyUrl('mdns', info.mdns_url)"
                    class="aether-control px-2.5 py-2 text-[11px] flex items-center gap-1 cursor-pointer shrink-0"
                  >
                    <Check v-if="copiedKey === 'mdns'" class="w-3.5 h-3.5 text-emerald-400" :stroke-width="1.6" />
                    <Copy v-else class="w-3.5 h-3.5" :stroke-width="1.5" />
                    <span>{{ copiedKey === "mdns" ? t("remote.copied") : t("remote.copy") }}</span>
                  </button>
                </div>
              </div>

              <!-- Fallback Direct IP URL -->
              <div v-if="info.ip_url" class="flex flex-col gap-1">
                <span class="aether-kicker text-[9.5px]">{{ t("remote.ipLabel") }}</span>
                <div class="flex items-center gap-2">
                  <code class="flex-1 min-w-0 truncate font-mono-tech text-xs text-[var(--aether-text-secondary)] bg-[var(--aether-surface-1)] border border-[var(--aether-rule)] rounded-[4px] px-3 py-2">
                    {{ info.ip_url }}
                  </code>
                  <button
                    type="button"
                    @click="copyUrl('ip', info.ip_url)"
                    class="aether-control px-2.5 py-2 text-[11px] flex items-center gap-1 cursor-pointer shrink-0"
                  >
                    <Check v-if="copiedKey === 'ip'" class="w-3.5 h-3.5 text-emerald-400" :stroke-width="1.6" />
                    <Copy v-else class="w-3.5 h-3.5" :stroke-width="1.5" />
                    <span>{{ copiedKey === "ip" ? t("remote.copied") : t("remote.copy") }}</span>
                  </button>
                </div>
              </div>
            </div>
          </div>

          <!-- PIN Management (Custom 4-8 digits + Save + Random) -->
          <div class="pt-4 border-t border-[var(--aether-rule)] flex flex-col gap-3">
            <div class="flex items-center gap-2">
              <Shield class="w-3.5 h-3.5 text-[var(--aether-text-muted)]" :stroke-width="1.5" />
              <span class="aether-kicker">{{ t("remote.pinSection") }}</span>
            </div>
            <p class="text-[11px] text-[var(--aether-text-secondary)]">
              {{ t("remote.pinHint") }}
            </p>

            <div class="flex flex-wrap items-center gap-2">
              <input
                v-model="pinDraft"
                type="text"
                inputmode="numeric"
                maxlength="8"
                :placeholder="t('remote.pinPlaceholder')"
                class="aether-input font-mono-tech text-sm tracking-[0.22em] px-3.5 py-2 w-44"
              />

              <button
                type="button"
                :disabled="busy"
                @click="handleSavePin"
                class="bg-[var(--aether-text-primary)] text-[var(--aether-bg)] rounded-[4px] px-3.5 py-2 text-xs font-semibold hover:opacity-90 transition cursor-pointer disabled:opacity-40"
              >
                {{ t("remote.pinSave") }}
              </button>

              <button
                type="button"
                :disabled="busy"
                @click="handleRegeneratePin"
                class="aether-control px-3 py-2 text-xs font-medium flex items-center gap-1.5 cursor-pointer disabled:opacity-40"
              >
                <RefreshCw class="w-3.5 h-3.5" :stroke-width="1.5" />
                <span>{{ t("remote.pinRandom") }}</span>
              </button>
            </div>
          </div>

          <!-- Optional Hostname & Port Configuration -->
          <div class="pt-4 border-t border-[var(--aether-rule)] flex flex-col gap-3">
            <div class="flex items-center gap-2">
              <Wifi class="w-3.5 h-3.5 text-[var(--aether-text-muted)]" :stroke-width="1.5" />
              <span class="aether-kicker">{{ t("remote.networkSection") }}</span>
            </div>

            <div class="flex flex-wrap items-end gap-3">
              <label class="flex flex-col gap-1 flex-1 min-w-[170px]">
                <span class="text-[11px] text-[var(--aether-text-secondary)]">{{ t("remote.hostname") }}</span>
                <div class="flex items-center">
                  <input
                    v-model="hostnameDraft"
                    type="text"
                    class="aether-input font-mono-tech text-xs px-3 py-2 flex-1 rounded-r-none border-r-0"
                  />
                  <span class="px-2.5 py-2 bg-[var(--aether-surface-2)] border border-[var(--aether-rule)] rounded-r-[4px] font-mono-tech text-xs text-[var(--aether-text-muted)]">
                    .local
                  </span>
                </div>
              </label>

              <label class="flex flex-col gap-1 w-28">
                <span class="text-[11px] text-[var(--aether-text-secondary)]">{{ t("remote.port") }}</span>
                <input
                  v-model.number="portDraft"
                  type="number"
                  min="1024"
                  max="65535"
                  class="aether-input font-mono-tech text-xs px-3 py-2"
                />
              </label>

              <button
                type="button"
                :disabled="busy"
                @click="handleSaveNetwork"
                class="aether-control px-3.5 py-2 text-xs font-medium cursor-pointer disabled:opacity-40"
              >
                {{ t("remote.applyNetwork") }}
              </button>
            </div>
          </div>

          <!-- Feedback / Error -->
          <p
            v-if="feedback || info.last_error"
            class="text-xs font-ui"
            :class="feedbackIsError || info.last_error ? 'text-rose-300' : 'text-emerald-300'"
          >
            {{ feedback || info.last_error }}
          </p>
        </div>
      </div>
    </Transition>
  </Teleport>
</template>
