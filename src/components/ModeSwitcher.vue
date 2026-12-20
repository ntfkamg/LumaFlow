<script setup lang="ts">
import type { LightMode } from "../types/lumaflow";

const props = withDefaults(
  defineProps<{
    modelValue: LightMode | null;
    allowGlobalInherit?: boolean;
    compact?: boolean;
  }>(),
  {
    allowGlobalInherit: false,
    compact: false,
  }
);

const emit = defineEmits<{
  (e: "update:modelValue", value: LightMode | null): void;
}>();

const modes: Array<{ id: LightMode; label: string; hint: string }> = [
  { id: "auto", label: "Auto", hint: "AI nálada a barvy hudby" },
  { id: "bass_only", label: "Bass", hint: "Sub-bass / Bass 20–150 Hz" },
  { id: "static", label: "Static", hint: "Pevná barva nebo obal alba" },
];

function selectMode(mode: LightMode | null) {
  emit("update:modelValue", mode);
}
</script>

<template>
  <div
    class="font-ui inline-flex items-center p-1 rounded-full glass-segment-track gap-0.5"
    :class="compact ? 'text-[11.5px]' : 'text-[12.5px]'"
  >
    <button
      v-if="props.allowGlobalInherit"
      type="button"
      @click="selectMode(null)"
      title="Použít globální režim"
      class="rounded-full font-medium transition-all duration-200 cursor-pointer"
      :class="[
        compact ? 'px-3 py-1' : 'px-4 py-1.5',
        modelValue === null
          ? 'bg-white text-zinc-950 font-semibold shadow-sm'
          : 'text-white/55 hover:text-white',
      ]"
    >
      Globální
    </button>

    <button
      v-for="m in modes"
      :key="m.id"
      type="button"
      @click="selectMode(m.id)"
      :title="m.hint"
      class="rounded-full font-medium transition-all duration-200 cursor-pointer"
      :class="[
        compact ? 'px-3 py-1' : 'px-4 py-1.5',
        modelValue === m.id
          ? 'bg-white text-zinc-950 font-semibold shadow-sm'
          : 'text-white/55 hover:text-white',
      ]"
    >
      {{ m.label }}
    </button>
  </div>
</template>
