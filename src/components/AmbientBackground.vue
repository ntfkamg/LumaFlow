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
const orb1LayerRef = ref<HTMLElement | null>(null);
const orb2LayerRef = ref<HTMLElement | null>(null);

// Strictly non-reactive smooth pulse envelope for subtle PAAAARTY / Drop orb breathing
let pulseEnergy = 0;
let rafId = 0;

function pushBeatPulse(intensity: number) {
  if (props.activeMood === "party" || props.songPhase === "drop") {
    pulseEnergy = Math.min(1, pulseEnergy + intensity * 0.65);
  }
}

function getShockwaveEl(): HTMLElement | null {
  return shockwaveRef.value;
}

defineExpose({ pushBeatPulse, getShockwaveEl });

const orb1Style = computed(() => {
  const alpha = props.activeMood === "party" ? 0.38 : props.songPhase === "drop" ? 0.36 : 0.32;
  return {
    background: `radial-gradient(circle, ${rgbToCss(props.primaryColor, alpha)} 0%, ${rgbToCss(props.primaryColor, alpha * 0.35)} 44%, ${rgbToCss(props.primaryColor, 0)} 74%)`,
  };
});

const orb2Style = computed(() => {
  const alpha = props.activeMood === "party" ? 0.34 : props.songPhase === "drop" ? 0.32 : 0.28;
  return {
    background: `radial-gradient(circle, ${rgbToCss(props.secondaryColor, alpha)} 0%, ${rgbToCss(props.secondaryColor, alpha * 0.32)} 44%, ${rgbToCss(props.secondaryColor, 0)} 74%)`,
  };
});

function tick() {
  if (pulseEnergy > 0.002) {
    pulseEnergy *= 0.90;
    const scaleBoost = 1 + pulseEnergy * 0.10;
    const opacityBoost = 1 + pulseEnergy * 0.24;
    if (orb1LayerRef.value) {
      orb1LayerRef.value.style.transform = `scale(${scaleBoost.toFixed(4)})`;
      orb1LayerRef.value.style.opacity = `${Math.min(1.25, opacityBoost).toFixed(3)}`;
    }
    if (orb2LayerRef.value) {
      orb2LayerRef.value.style.transform = `scale(${(1 + pulseEnergy * 0.08).toFixed(4)})`;
      orb2LayerRef.value.style.opacity = `${Math.min(1.22, opacityBoost).toFixed(3)}`;
    }
  } else if (pulseEnergy !== 0) {
    pulseEnergy = 0;
    if (orb1LayerRef.value) {
      orb1LayerRef.value.style.transform = "scale(1)";
      orb1LayerRef.value.style.opacity = "1";
    }
    if (orb2LayerRef.value) {
      orb2LayerRef.value.style.transform = "scale(1)";
      orb2LayerRef.value.style.opacity = "1";
    }
  }
  rafId = requestAnimationFrame(tick);
}

onMounted(() => {
  rafId = requestAnimationFrame(tick);
});

onBeforeUnmount(() => {
  cancelAnimationFrame(rafId);
});
</script>

<template>
  <!-- Strictly 2 Clean Vivid Diagonal Orbs (zero muddy overlap, lively glass refraction) -->
  <div class="absolute inset-0 overflow-hidden pointer-events-none z-0">
    <div
      ref="orb1LayerRef"
      class="absolute -top-48 -left-32 w-[660px] h-[660px] will-change-transform"
    >
      <div class="ambient-orb orb-float-a w-full h-full" :style="orb1Style" />
    </div>

    <div
      ref="orb2LayerRef"
      class="absolute -bottom-48 -right-32 w-[660px] h-[660px] will-change-transform"
    >
      <div class="ambient-orb orb-float-b w-full h-full" :style="orb2Style" />
    </div>

    <!-- PAAAARTY Entrance Energy Shockwave Ring -->
    <div
      ref="shockwaveRef"
      class="absolute left-1/2 top-1/2 -translate-x-1/2 -translate-y-1/2 w-[500px] h-[500px] rounded-full opacity-0 pointer-events-none"
      :style="{
        background: `radial-gradient(circle, transparent 48%, ${rgbToCss(primaryColor, 0.44)} 68%, ${rgbToCss(secondaryColor, 0.30)} 82%, transparent 100%)`,
        filter: 'blur(26px)',
      }"
    />
  </div>
</template>
