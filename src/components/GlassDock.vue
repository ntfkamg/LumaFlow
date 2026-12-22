<script setup lang="ts">
import { Power, Sun } from "lucide-vue-next";
import ModeSwitcher from "./ModeSwitcher.vue";
import MoodSelector from "./MoodSelector.vue";
import EffectSelector from "./EffectSelector.vue";
import {
  hexToRgb,
  rgbToHex,
  type AppConfig,
  type BassStyle,
  type EffectStyle,
  type LightMode,
  type MoodKind,
  type RgbColor,
} from "../types/lumaflow";
import { useI18n } from "../i18n/useI18n";

const { t } = useI18n();

defineProps<{
  config: AppConfig;
  activeMood: MoodKind;
  accentColor: RgbColor;
}>();

const emit = defineEmits<{
  (e: "toggle-sync"): void;
  (e: "change-mode", mode: LightMode | null): void;
  (e: "change-mood", mood: MoodKind | null): void;
  (e: "change-effect", style: EffectStyle): void;
  (e: "change-palette-only", val: boolean): void;
  (e: "change-beat-blackout", val: boolean): void;
  (e: "change-brightness", val: number): void;
  (e: "change-bass-style", style: BassStyle): void;
  (e: "change-static-color", color: RgbColor): void;
  (e: "toggle-use-album"): void;
}>();

function onBrightnessInput(event: Event) {
  emit("change-brightness", parseFloat((event.target as HTMLInputElement).value));
}

function onStaticColorInput(event: Event) {
  emit("change-static-color", hexToRgb((event.target as HTMLInputElement).value));
}
</script>

<template>
  <!-- Open Aether Editorial Control Strip bounded by 1px Hairlines -->
  <section
    class="party-stagger-item py-4 border-y border-[var(--aether-rule)] flex flex-wrap items-center justify-between gap-4 shrink-0 relative z-20"
  >
    <!-- Left: Master Sync Toggle + Sharp Segmented Mode Control -->
    <div class="flex items-center gap-3 flex-wrap">
      <button
        type="button"
        role="switch"
        :aria-checked="config.sync_enabled"
        @click="emit('toggle-sync')"
        class="font-ui rounded-[4px] px-3.5 py-2 flex items-center gap-2 text-[12px] font-medium transition-colors cursor-pointer border"
        :class="
          config.sync_enabled
            ? 'bg-[var(--aether-surface-1)] text-[var(--aether-text-primary)] border-[var(--aether-rule-strong)]'
            : 'bg-transparent text-[var(--aether-text-muted)] border-[var(--aether-rule)] hover:text-[var(--aether-text-secondary)]'
        "
        :title="t('dock.syncTitle')"
      >
        <span
          class="w-1.5 h-1.5 rounded-full"
          :class="config.sync_enabled ? 'bg-emerald-400' : 'bg-[var(--aether-text-muted)]'"
        />
        <Power class="w-3.5 h-3.5" :stroke-width="1.5" />
        <span>{{ config.sync_enabled ? t("dock.syncActive") : t("dock.syncIdle") }}</span>
      </button>

      <div class="hidden sm:block w-px h-5 bg-[var(--aether-rule)]" />

      <ModeSwitcher
        :model-value="config.global_mode"
        @update:model-value="(m) => emit('change-mode', m)"
      />

      <Transition name="mode-fade" mode="out-in">
        <div
          v-if="config.global_mode === 'bass_only'"
          key="bass"
          class="font-ui inline-flex items-center p-0.5 aether-segment-track text-[11px]"
        >
          <button
            type="button"
            @click="emit('change-bass-style', 'smooth')"
            class="px-2.5 py-1 rounded-[2px] font-medium transition cursor-pointer"
            :class="
              config.global_bass_style === 'smooth'
                ? 'bg-[var(--aether-surface-2)] text-[var(--aether-text-primary)]'
                : 'text-[var(--aether-text-muted)] hover:text-[var(--aether-text-primary)]'
            "
          >
            {{ t("dock.bassSmooth") }}
          </button>
          <button
            type="button"
            @click="emit('change-bass-style', 'pulse')"
            class="px-2.5 py-1 rounded-[2px] font-medium transition cursor-pointer"
            :class="
              config.global_bass_style === 'pulse'
                ? 'bg-[var(--aether-surface-2)] text-[var(--aether-text-primary)]'
                : 'text-[var(--aether-text-muted)] hover:text-[var(--aether-text-primary)]'
            "
          >
            {{ t("dock.bassPulse") }}
          </button>
        </div>

        <div
          v-else-if="config.global_mode === 'static'"
          key="static"
          class="font-ui flex items-center gap-2"
        >
          <label class="aether-control px-2.5 py-1.5 flex items-center gap-2 text-[11px] cursor-pointer">
            <input
              type="color"
              :value="rgbToHex(config.global_static_color)"
              @input="onStaticColorInput"
              class="w-3.5 h-3.5 rounded-[2px] bg-transparent border-0 cursor-pointer"
            />
            <span class="font-mono-tech uppercase text-[10.5px]">
              {{ rgbToHex(config.global_static_color) }}
            </span>
          </label>
          <button
            type="button"
            @click="emit('toggle-use-album')"
            class="px-3 py-1.5 rounded-[4px] text-[11px] font-medium transition cursor-pointer border"
            :class="
              config.global_use_album_color
                ? 'bg-[var(--aether-text-primary)] text-[var(--aether-bg)] border-transparent'
                : 'aether-control text-[var(--aether-text-secondary)]'
            "
          >
            {{ t("dock.fromAlbum") }}
          </button>
        </div>
      </Transition>
    </div>

    <!-- Center: Mood Popover + Effect Style Popover -->
    <div class="flex items-center gap-2.5 flex-wrap">
      <MoodSelector
        :model-value="config.mood_override"
        :active-mood="activeMood"
        :accent-color="accentColor"
        @update:model-value="(m) => emit('change-mood', m)"
      />
      <EffectSelector
        :model-value="config.effect_style"
        :palette-only="config.palette_only"
        :beat-blackout="config.beat_blackout"
        :active-mood="activeMood"
        @update:model-value="(s) => emit('change-effect', s)"
        @update:palette-only="(v) => emit('change-palette-only', v)"
        @update:beat-blackout="(v) => emit('change-beat-blackout', v)"
      />
    </div>

    <!-- Right: Precision Hairline Brightness Slider -->
    <div class="flex items-center gap-3 min-w-[190px]">
      <Sun class="w-3.5 h-3.5 text-[var(--aether-text-muted)] shrink-0" :stroke-width="1.5" />
      <input
        type="range"
        min="0.05"
        max="1"
        step="0.01"
        :value="config.global_brightness"
        @input="onBrightnessInput"
        class="aether-slider flex-1"
        :title="t('dock.globalBrightness')"
      />
      <span class="font-mono-tech text-[11px] font-medium text-[var(--aether-text-secondary)] w-9 text-right">
        {{ Math.round(config.global_brightness * 100) }}%
      </span>
    </div>
  </section>
</template>
