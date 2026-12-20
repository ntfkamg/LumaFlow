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
  <section
    class="party-stagger-item glass-panel rounded-[20px] px-5 py-3.5 flex flex-wrap items-center justify-between gap-4 shrink-0 relative z-20"
  >
    <!-- Left: Master Sync Toggle + Clean Mode Segmented Control -->
    <div class="flex items-center gap-3 flex-wrap">
      <button
        type="button"
        role="switch"
        :aria-checked="config.sync_enabled"
        @click="emit('toggle-sync')"
        class="font-ui rounded-full px-4 py-2 flex items-center gap-2 text-[12.5px] font-medium transition-all duration-200 cursor-pointer active:scale-95"
        :class="
          config.sync_enabled
            ? 'bg-white/12 text-white ring-1 ring-white/15'
            : 'glass-control text-white/50 hover:text-white/80'
        "
        title="Master přepínač synchronizace světel (spektrum a metadata běží dál)"
      >
        <span
          class="w-2 h-2 rounded-full transition-all duration-300"
          :class="
            config.sync_enabled
              ? 'bg-emerald-400 shadow-[0_0_8px_rgba(52,211,153,0.85)]'
              : 'bg-white/30'
          "
        />
        <Power class="w-3.5 h-3.5" :stroke-width="1.6" />
        <span>{{ config.sync_enabled ? "Sync aktivní" : "Pozastaveno" }}</span>
      </button>

      <div class="hidden sm:block w-px h-5 bg-white/10" />

      <ModeSwitcher
        :model-value="config.global_mode"
        @update:model-value="(m) => emit('change-mode', m)"
      />

      <Transition name="mode-fade" mode="out-in">
        <div
          v-if="config.global_mode === 'bass_only'"
          key="bass"
          class="font-ui inline-flex items-center p-1 rounded-full glass-segment-track text-[11.5px]"
        >
          <button
            type="button"
            @click="emit('change-bass-style', 'smooth')"
            class="px-3 py-1 rounded-full font-medium transition cursor-pointer"
            :class="
              config.global_bass_style === 'smooth'
                ? 'bg-white/15 text-white'
                : 'text-white/50 hover:text-white'
            "
          >
            Plynulý
          </button>
          <button
            type="button"
            @click="emit('change-bass-style', 'pulse')"
            class="px-3 py-1 rounded-full font-medium transition cursor-pointer"
            :class="
              config.global_bass_style === 'pulse'
                ? 'bg-white/15 text-white'
                : 'text-white/50 hover:text-white'
            "
          >
            Pulzující
          </button>
        </div>

        <div
          v-else-if="config.global_mode === 'static'"
          key="static"
          class="font-ui flex items-center gap-2"
        >
          <label
            class="glass-control rounded-full px-3 py-1.5 flex items-center gap-2 text-[11.5px] text-white/80 cursor-pointer"
          >
            <input
              type="color"
              :value="rgbToHex(config.global_static_color)"
              @input="onStaticColorInput"
              class="w-4 h-4 rounded-full bg-transparent border-0 cursor-pointer"
            />
            <span class="font-mono-tech uppercase text-[11px]">
              {{ rgbToHex(config.global_static_color) }}
            </span>
          </label>
          <button
            type="button"
            @click="emit('toggle-use-album')"
            class="px-3.5 py-1.5 rounded-full text-[11.5px] font-medium transition cursor-pointer"
            :class="
              config.global_use_album_color
                ? 'bg-white text-zinc-950'
                : 'glass-control text-white/60 hover:text-white'
            "
          >
            Z alba
          </button>
        </div>
      </Transition>
    </div>

    <!-- Center: Mood Popover + Effect Style Popover -->
    <div class="flex items-center gap-3 flex-wrap">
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

    <!-- Right: Thin Apple-Style Brightness Slider -->
    <div class="flex items-center gap-3 min-w-[185px]">
      <Sun class="w-4 h-4 text-white/45 shrink-0" :stroke-width="1.6" />
      <input
        type="range"
        min="0.05"
        max="1"
        step="0.01"
        :value="config.global_brightness"
        @input="onBrightnessInput"
        class="apple-slider flex-1"
        title="Globální jas"
      />
      <span class="font-mono-tech text-[11.5px] font-medium text-white/65 w-10 text-right">
        {{ Math.round(config.global_brightness * 100) }}%
      </span>
    </div>
  </section>
</template>
