<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { rgbToCss, type MoodKind, type RgbColor, type SongPhase } from "../types/lumaflow";

const props = defineProps<{
  primaryColor: RgbColor;
  secondaryColor: RgbColor;
  activeMood: MoodKind;
  songPhase: SongPhase;
}>();

const shockwaveRef = ref<HTMLElement | null>(null);
const isHidden = ref(typeof document !== "undefined" ? document.hidden : false);

// No continuous 60 FPS rAF loop or CSS blur filters — pure GPU-composited radial aura.
function pushBeatPulse(_intensity: number) {
  // Intentionally lightweight: beat dynamics live in the precision canvas & hardware lights.
}

function getShockwaveEl(): HTMLElement | null {
  return shockwaveRef.value;
}

defineExpose({ pushBeatPulse, getShockwaveEl });

const auraStyle = computed(() => {
  // Low-contrast curated aura strictly below 18% opacity so editorial typography stays razor-sharp
  const peakAlpha =
    props.activeMood === "party" ? 0.17 : props.songPhase === "drop" ? 0.16 : 0.12;
  return {
    background: `radial-gradient(ellipse 68% 62% at 24% 18%, ${rgbToCss(props.primaryColor, peakAlpha)} 0%, ${rgbToCss(props.primaryColor, peakAlpha * 0.35)} 38%, rgba(8, 9, 12, 0) 72%)`,
  };
});

const secondaryAuraStyle = computed(() => {
  const peakAlpha =
    props.activeMood === "party" ? 0.11 : props.songPhase === "drop" ? 0.10 : 0.07;
  return {
    background: `radial-gradient(ellipse 60% 56% at 82% 84%, ${rgbToCss(props.secondaryColor, peakAlpha)} 0%, ${rgbToCss(props.secondaryColor, peakAlpha * 0.3)} 40%, rgba(8, 9, 12, 0) 70%)`,
  };
});

function handleVisibilityChange() {
  isHidden.value = document.hidden;
}

onMounted(() => {
  document.addEventListener("visibilitychange", handleVisibilityChange);
});

onBeforeUnmount(() => {
  document.removeEventListener("visibilitychange", handleVisibilityChange);
});
</script>

<template>
  <!-- GPU-first matte editorial ambient aura: pure radial gradient, ZERO filter: blur(...) -->
  <div class="absolute inset-0 overflow-hidden pointer-events-none z-0">
    <div
      class="absolute -inset-8 aether-aura-motion transition-opacity duration-1000"
      :class="isHidden ? 'aether-aura-paused' : ''"
      :style="auraStyle"
    />
    <div
      class="absolute inset-0 transition-opacity duration-1000"
      :style="secondaryAuraStyle"
    />

    <!-- Lightweight PAAAARTY Entrance Ring (zero CSS blur filter) -->
    <div
      ref="shockwaveRef"
      class="absolute left-1/2 top-1/2 -translate-x-1/2 -translate-y-1/2 w-[480px] h-[480px] rounded-full opacity-0 pointer-events-none"
      :style="{
        background: `radial-gradient(circle, transparent 58%, ${rgbToCss(primaryColor, 0.24)} 69%, transparent 74%)`,
      }"
    />
  </div>
</template>
