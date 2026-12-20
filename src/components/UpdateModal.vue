<script setup lang="ts">
import { ArrowUpCircle, ShieldCheck, X } from "lucide-vue-next";

defineProps<{
  open: boolean;
  latestVersion: string | null;
  releaseNotes: string;
  isDownloading: boolean;
  downloadProgress: number;
  error: string | null;
}>();

const emit = defineEmits<{
  (e: "close"): void;
  (e: "install"): void;
}>();
</script>

<template>
  <Teleport to="body">
    <Transition name="modal-backdrop">
      <div
        v-if="open"
        class="fixed inset-0 z-50 flex items-center justify-center bg-black/65 backdrop-blur-md p-4 font-ui"
        @click.self="emit('close')"
      >
        <div
          class="modal-sheet glass-popover w-full max-w-md rounded-3xl p-7 flex flex-col gap-5 max-h-[90vh] overflow-y-auto glass-scroll"
        >
          <!-- Header -->
          <div class="flex items-start justify-between gap-3">
            <div>
              <div class="flex items-center gap-2">
                <h2 class="font-display text-lg font-bold text-white tracking-tight">
                  Dostupná aktualizace
                </h2>
                <span
                  v-if="latestVersion"
                  class="font-mono-tech text-[11px] font-medium px-2 py-0.5 rounded-full bg-white/12 text-white/90"
                >
                  v{{ latestVersion }}
                </span>
              </div>
              <div class="flex items-center gap-1.5 mt-1 text-[11.5px] text-white/50">
                <ShieldCheck class="w-3.5 h-3.5 text-emerald-400" :stroke-width="1.6" />
                <span>Kryptograficky ověřený balíček z GitHub Releases</span>
              </div>
            </div>

            <button
              type="button"
              :disabled="isDownloading"
              @click="emit('close')"
              class="w-8 h-8 rounded-full glass-control flex items-center justify-center text-white/55 hover:text-white disabled:opacity-35 cursor-pointer"
            >
              <X class="w-4 h-4" :stroke-width="1.6" />
            </button>
          </div>

          <!-- Release Notes -->
          <div class="rounded-[14px] bg-white/[0.04] px-4 py-3.5 text-xs text-white/75 leading-relaxed whitespace-pre-line max-h-48 overflow-y-auto glass-scroll">
            {{ releaseNotes || "Nová verze aplikace LumaFlow připravena k instalaci." }}
          </div>

          <!-- Download Progress Bar -->
          <div v-if="isDownloading || downloadProgress > 0" class="flex flex-col gap-1.5">
            <div class="flex items-center justify-between text-[11.5px]">
              <span class="text-white/60">
                {{ downloadProgress >= 100 ? "Instalace a restart..." : "Stahuji a ověřuji podpis..." }}
              </span>
              <span class="font-mono-tech text-white/90">{{ downloadProgress }}%</span>
            </div>
            <div class="h-1.5 rounded-full bg-white/10 overflow-hidden">
              <div
                class="h-full rounded-full bg-white transition-all duration-200"
                :style="{ width: `${Math.max(4, downloadProgress)}%` }"
              />
            </div>
          </div>

          <!-- Error message -->
          <p v-if="error" class="text-xs text-rose-300/90 leading-snug">
            {{ error }}
          </p>

          <!-- Footer Actions -->
          <div class="flex items-center justify-end gap-2.5 pt-2 border-t border-white/[0.07]">
            <button
              type="button"
              :disabled="isDownloading"
              @click="emit('close')"
              class="glass-control rounded-full px-4 py-2 text-xs font-medium text-white/70 hover:text-white disabled:opacity-35 cursor-pointer"
            >
              Později
            </button>
            <button
              type="button"
              :disabled="isDownloading"
              @click="emit('install')"
              class="bg-white text-zinc-950 rounded-full px-5 py-2 text-xs font-semibold flex items-center gap-1.5 hover:opacity-90 active:scale-95 transition cursor-pointer disabled:opacity-45"
            >
              <ArrowUpCircle class="w-4 h-4" :stroke-width="1.75" />
              <span>{{ isDownloading ? "Aktualizuji..." : "Aktualizovat a restartovat" }}</span>
            </button>
          </div>
        </div>
      </div>
    </Transition>
  </Teleport>
</template>
