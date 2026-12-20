<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { Check, ChevronDown } from "lucide-vue-next";
import { MOOD_OPTIONS, moodLabel, rgbToCss, type MoodKind, type RgbColor } from "../types/lumaflow";

const props = defineProps<{
  modelValue: MoodKind | null;
  activeMood: MoodKind;
  accentColor: RgbColor;
}>();

const emit = defineEmits<{
  (e: "update:modelValue", value: MoodKind | null): void;
}>();

const open = ref(false);
const containerRef = ref<HTMLElement | null>(null);

const currentLabel = computed(() => {
  if (props.modelValue === null) {
    return `Auto · ${moodLabel(props.activeMood)}`;
  }
  return moodLabel(props.modelValue);
});

function selectMood(id: MoodKind | null) {
  emit("update:modelValue", id);
  open.value = false;
}

function handleClickOutside(event: MouseEvent) {
  if (!open.value) return;
  const el = containerRef.value;
  if (el && !el.contains(event.target as Node)) {
    open.value = false;
  }
}

onMounted(() => {
  window.addEventListener("mousedown", handleClickOutside);
});

onBeforeUnmount(() => {
  window.removeEventListener("mousedown", handleClickOutside);
});
</script>

<template>
  <div ref="containerRef" class="relative font-ui">
    <!-- Clean Editorial Monochrome Trigger (DM Sans / Inter for sharp legibility) -->
    <button
      type="button"
      @click="open = !open"
      class="glass-control rounded-full px-4 py-2 flex items-center gap-2.5 text-[12.5px] font-medium text-white/92 cursor-pointer"
      title="Zvolit režim nálady nebo ponechat Automaticky (AI)"
    >
      <span
        class="w-2 h-2 rounded-full shrink-0 transition-colors duration-700"
        :style="{
          backgroundColor: rgbToCss(accentColor),
          boxShadow: `0 0 8px ${rgbToCss(accentColor, 0.7)}`,
        }"
      />
      <span class="whitespace-nowrap">{{ currentLabel }}</span>
      <ChevronDown
        class="w-3.5 h-3.5 text-white/45 transition-transform duration-200"
        :stroke-width="1.6"
        :class="open ? 'rotate-180' : ''"
      />
    </button>

    <!-- Floating visionOS Popover Menu -->
    <Transition name="popover-fade">
      <div
        v-if="open"
        class="glass-popover absolute left-1/2 -translate-x-1/2 mt-2.5 w-76 rounded-[20px] p-2 z-40"
      >
        <div class="px-3 pt-1 pb-2 text-[10.5px] font-medium uppercase tracking-widest text-white/35">
          Režim nálady
        </div>
        <div class="max-h-80 overflow-y-auto glass-scroll flex flex-col gap-0.5">
          <button
            v-for="opt in MOOD_OPTIONS"
            :key="opt.id ?? 'auto'"
            type="button"
            @click="selectMood(opt.id)"
            class="w-full rounded-xl px-3 py-2.5 flex items-center justify-between gap-3 text-left transition-colors cursor-pointer"
            :class="
              modelValue === opt.id
                ? 'bg-white/12 text-white'
                : 'text-white/75 hover:bg-white/[0.06] hover:text-white'
            "
          >
            <div class="min-w-0">
              <div class="flex items-center gap-2">
                <span class="text-[12.5px] font-medium truncate">{{ opt.label }}</span>
                <span
                  v-if="modelValue === null && opt.id === activeMood"
                  class="font-mono-tech text-[10px] text-white/45"
                >
                  AI
                </span>
              </div>
              <p class="text-[11px] text-white/40 truncate mt-0.5">
                {{ opt.description }}
              </p>
            </div>

            <Check
              v-if="modelValue === opt.id"
              class="w-4 h-4 text-white shrink-0"
              :stroke-width="1.75"
            />
          </button>
        </div>
      </div>
    </Transition>
  </div>
</template>
