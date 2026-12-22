<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { Check, ChevronDown } from "lucide-vue-next";
import { MOOD_OPTIONS, rgbToCss, type MoodKind, type RgbColor } from "../types/lumaflow";
import { useI18n } from "../i18n/useI18n";

const { t, tMood, tMoodDesc } = useI18n();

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
    return `Auto · ${tMood(props.activeMood)}`;
  }
  return tMood(props.modelValue);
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
    <button
      type="button"
      @click="open = !open"
      class="aether-control px-3.5 py-2 flex items-center gap-2.5 text-[12px] font-medium cursor-pointer"
      :title="t('mood.triggerTitle')"
    >
      <span
        class="w-1.5 h-1.5 rounded-full shrink-0"
        :style="{ backgroundColor: rgbToCss(accentColor) }"
      />
      <span class="whitespace-nowrap">{{ currentLabel }}</span>
      <ChevronDown
        class="w-3.5 h-3.5 text-[var(--aether-text-muted)] transition-transform duration-150"
        :stroke-width="1.5"
        :class="open ? 'rotate-180' : ''"
      />
    </button>

    <Transition name="popover-fade">
      <div
        v-if="open"
        class="aether-popover absolute left-1/2 -translate-x-1/2 mt-2 w-76 p-2 z-40"
      >
        <div class="px-2.5 pt-1 pb-2 aether-kicker">{{ t("mood.header") }}</div>
        <div class="max-h-80 overflow-y-auto aether-scroll flex flex-col gap-0.5">
          <button
            v-for="opt in MOOD_OPTIONS"
            :key="opt.id ?? 'auto'"
            type="button"
            @click="selectMood(opt.id)"
            class="w-full rounded-[4px] px-2.5 py-2 flex items-center justify-between gap-3 text-left transition-colors cursor-pointer"
            :class="
              modelValue === opt.id
                ? 'bg-[var(--aether-surface-2)] text-[var(--aether-text-primary)]'
                : 'text-[var(--aether-text-secondary)] hover:bg-[var(--aether-surface-ghost)] hover:text-[var(--aether-text-primary)]'
            "
          >
            <div class="min-w-0">
              <div class="flex items-center gap-2">
                <span class="text-[12px] font-medium truncate">{{ tMood(opt.id) }}</span>
                <span
                  v-if="modelValue === null && opt.id === activeMood"
                  class="font-mono-tech text-[9.5px] text-[var(--aether-text-muted)]"
                >
                  AI
                </span>
              </div>
              <p class="text-[10.5px] text-[var(--aether-text-muted)] truncate mt-0.5">
                {{ tMoodDesc(opt.id) }}
              </p>
            </div>

            <Check
              v-if="modelValue === opt.id"
              class="w-3.5 h-3.5 text-[var(--aether-text-primary)] shrink-0"
              :stroke-width="1.75"
            />
          </button>
        </div>
      </div>
    </Transition>
  </div>
</template>
