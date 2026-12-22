<script setup lang="ts">
import { computed, ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import {
  X,
  Download,
  Trash2,
  FolderOpen,
  RefreshCw,
  ChevronDown,
} from "lucide-vue-next";
import { useI18n } from "../i18n/useI18n";
import type { AiModelStatus } from "../types/lumaflow";

const { t } = useI18n();

const props = defineProps<{
  open: boolean;
  status: AiModelStatus;
}>();

const emit = defineEmits<{
  (e: "close"): void;
  (e: "updated", status: AiModelStatus): void;
}>();

const showAdvancedUrl = ref(false);
const customUrl = ref("");
const localFeedback = ref<string | null>(null);
const localError = ref<string | null>(null);
const actionBusy = ref(false);

const isDownloading = computed(() => props.status.state === "downloading");
const isReady = computed(() => props.status.state === "ready");

const statusSummary = computed(() => {
  if (isDownloading.value) return "Stahuje se...";
  if (isReady.value && props.status.active_engine === "onnx") return "Aktivní lokální ONNX";
  if (isReady.value) return "Model uložen na disku";
  if (props.status.state === "error") return "Chyba stahování";
  return "Není stažen · běží heuristika";
});

const statusDotClass = computed(() => {
  if (isDownloading.value) return "bg-white animate-pulse";
  if (isReady.value) return "bg-emerald-400";
  if (props.status.state === "error") return "bg-rose-400";
  return "bg-white/35";
});

function formatMb(bytes: number): string {
  return (bytes / (1024 * 1024)).toFixed(1);
}

const sizeLabel = computed(() => {
  if (isDownloading.value) {
    const dl = formatMb(props.status.downloaded_bytes);
    if (props.status.total_bytes > 0) {
      return `${dl} / ${formatMb(props.status.total_bytes)} MB (${Math.round(props.status.progress_percent)}%)`;
    }
    return `${dl} MB staženo`;
  }
  if (props.status.file_size_bytes) {
    return `${formatMb(props.status.file_size_bytes)} MB`;
  }
  return `~${props.status.expected_size_mb.toFixed(0)} MB`;
});

async function handleDownload() {
  localError.value = null;
  localFeedback.value = null;
  actionBusy.value = true;
  try {
    const updated = await invoke<AiModelStatus>("download_ai_model", {
      customUrl: customUrl.value.trim() ? customUrl.value.trim() : null,
    });
    emit("updated", updated);
    localFeedback.value = "Lokální AI model byl úspěšně stažen.";
  } catch (err) {
    localError.value = String(err);
  } finally {
    actionBusy.value = false;
  }
}

async function handleDelete() {
  localError.value = null;
  localFeedback.value = null;
  actionBusy.value = true;
  try {
    const updated = await invoke<AiModelStatus>("delete_ai_model");
    emit("updated", updated);
    localFeedback.value = "Model odstraněn. Aktivní je vestavěná heuristika.";
  } catch (err) {
    localError.value = String(err);
  } finally {
    actionBusy.value = false;
  }
}

async function handleOpenFolder() {
  localError.value = null;
  try {
    await invoke<string>("open_models_folder");
  } catch (err) {
    localError.value = String(err);
  }
}

async function handleRefresh() {
  localError.value = null;
  try {
    const updated = await invoke<AiModelStatus>("get_ai_model_status");
    emit("updated", updated);
  } catch (err) {
    localError.value = String(err);
  }
}
</script>

<template>
  <Teleport to="body">
    <Transition name="modal-backdrop">
      <div
        v-if="open"
        class="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-4"
        @click.self="emit('close')"
      >
        <div
          class="modal-sheet aether-popover w-full max-w-md p-7 flex flex-col gap-5 max-h-[90vh] overflow-y-auto aether-scroll font-ui"
        >
          <!-- Header -->
          <div class="flex items-start justify-between gap-3">
            <div>
              <h2 class="font-display text-lg font-bold text-white tracking-tight">{{ t("aiModal.title") }}</h2>
              <div class="flex items-center gap-2 mt-1 text-xs text-white/55">
                <span class="w-1.5 h-1.5 rounded-full" :class="statusDotClass" />
                <span>{{ statusSummary }}</span>
              </div>
            </div>
            <button
              type="button"
              @click="emit('close')"
              class="w-8 h-8 rounded-[4px] aether-control flex items-center justify-center text-[var(--aether-text-secondary)] hover:text-[var(--aether-text-primary)] cursor-pointer"
              :title="t('nav.close')"
            >
              <X class="w-4 h-4" :stroke-width="1.6" />
            </button>
          </div>

          <p class="text-xs text-white/55 leading-relaxed">
            {{ t("aiModal.desc") }}
          </p>

          <!-- Clean Metadata Rows (no nested borders) -->
          <div class="flex flex-col gap-2.5 text-xs">
            <div class="flex items-center justify-between">
              <span class="text-white/40">{{ t("aiModal.file") }}</span>
              <span class="font-mono text-white/85">{{ status.file_name }}</span>
            </div>
            <div class="flex items-center justify-between">
              <span class="text-white/40">{{ t("aiModal.size") }}</span>
              <span class="text-white/80 tabular-nums">{{ sizeLabel }}</span>
            </div>
            <div class="flex flex-col gap-1">
              <div class="flex items-center justify-between">
                <span class="text-white/40">{{ t("aiModal.path") }}</span>
                <button
                  type="button"
                  @click="handleRefresh"
                  :disabled="isDownloading"
                  class="text-[11px] text-white/45 hover:text-white flex items-center gap-1 cursor-pointer disabled:opacity-35"
                >
                  <RefreshCw class="w-3 h-3" :stroke-width="1.6" :class="actionBusy ? 'animate-spin' : ''" />
                  <span>{{ t("nav.refresh") }}</span>
                </button>
              </div>
              <code class="text-[10.5px] font-mono text-[var(--aether-text-secondary)] bg-[var(--aether-bg)] border border-[var(--aether-rule)] rounded-[4px] px-3 py-2 break-all">
                {{ status.model_path || "%APPDATA%\\LumaFlow\\models\\mood_classifier.onnx" }}
              </code>
            </div>
          </div>

          <!-- Minimal Live Progress Bar -->
          <div v-if="isDownloading || status.progress_percent > 0" class="flex flex-col gap-1.5">
            <div class="flex items-center justify-between text-[11px] text-white/55">
              <span>{{ isDownloading ? "Stahování..." : "Dokončeno" }}</span>
              <span class="tabular-nums text-white/85">{{ Math.round(status.progress_percent) }}%</span>
            </div>
            <div class="h-1 rounded-full bg-white/10 overflow-hidden">
              <div
                class="h-full rounded-full bg-white transition-all duration-200"
                :style="{ width: `${Math.max(isDownloading ? 4 : 0, status.progress_percent)}%` }"
              />
            </div>
          </div>

          <!-- Collapsible Custom URL -->
          <div>
            <button
              type="button"
              @click="showAdvancedUrl = !showAdvancedUrl"
              class="text-[11px] text-white/40 hover:text-white/75 flex items-center gap-1 cursor-pointer"
            >
              <ChevronDown
                class="w-3 h-3 transition-transform"
                :stroke-width="1.6"
                :class="showAdvancedUrl ? 'rotate-180' : ''"
              />
              <span>{{ t("aiModal.customUrl") }}</span>
            </button>
            <input
              v-if="showAdvancedUrl"
              v-model="customUrl"
              type="url"
              :placeholder="status.model_url || 'https://.../mood_classifier.onnx'"
              class="aether-input w-full px-3 py-2 text-xs font-mono mt-2"
            />
          </div>

          <!-- Feedback / Error -->
          <p v-if="localError || status.error" class="text-xs text-rose-300/90">
            {{ localError || status.error }}
          </p>
          <p v-else-if="localFeedback" class="text-xs text-emerald-300/90">
            {{ localFeedback }}
          </p>

          <!-- Footer Actions -->
          <div class="flex flex-wrap items-center justify-between gap-2 pt-3 border-t border-[var(--aether-rule)]">
            <button
              type="button"
              @click="handleOpenFolder"
              class="aether-control px-3 py-1.5 text-xs flex items-center gap-1.5 cursor-pointer"
            >
              <FolderOpen class="w-3.5 h-3.5" :stroke-width="1.5" />
              <span>{{ t("aiModal.folder") }}</span>
            </button>

            <div class="flex items-center gap-2">
              <button
                v-if="isReady"
                type="button"
                :disabled="isDownloading || actionBusy"
                @click="handleDelete"
                class="aether-control px-3 py-1.5 text-xs text-rose-300 hover:text-rose-200 flex items-center gap-1.5 cursor-pointer disabled:opacity-35"
              >
                <Trash2 class="w-3.5 h-3.5" :stroke-width="1.5" />
                <span>{{ t("aiModal.delete") }}</span>
              </button>

              <button
                type="button"
                :disabled="isDownloading || actionBusy"
                @click="handleDownload"
                class="bg-[var(--aether-text-primary)] text-[var(--aether-bg)] rounded-[4px] px-4 py-1.5 text-xs font-semibold flex items-center gap-1.5 hover:opacity-90 transition cursor-pointer disabled:opacity-40"
              >
                <Download class="w-3.5 h-3.5" :stroke-width="1.5" />
                <span>{{ isReady ? t("aiModal.redownload") : t("aiModal.download") }}</span>
              </button>
            </div>
          </div>
        </div>
      </div>
    </Transition>
  </Teleport>
</template>
