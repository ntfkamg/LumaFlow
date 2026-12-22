<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { Check, ChevronDown, Palette, Waves, Zap } from "lucide-vue-next";
import { EFFECT_OPTIONS, type EffectStyle, type MoodKind } from "../types/lumaflow";
import { useI18n } from "../i18n/useI18n";

const { t, tEffect, tEffectDesc } = useI18n();

const props = defineProps<{
  modelValue: EffectStyle;
  paletteOnly: boolean;
  beatBlackout: boolean;
  activeMood: MoodKind;
}>();

const emit = defineEmits<{
  (e: "update:modelValue", value: EffectStyle): void;
  (e: "update:paletteOnly", value: boolean): void;
  (e: "update:beatBlackout", value: boolean): void;
}>();

const open = ref(false);
const containerRef = ref<HTMLElement | null>(null);

const currentLabel = computed(() => tEffect(props.modelValue));
const isFocusMood = computed(() => props.activeMood === "focus");
const autoBlackoutMood = computed(
  () => props.activeMood === "party" || props.activeMood === "wild"
);
const blackoutEffective = computed(
  () => !isFocusMood.value && (props.beatBlackout || autoBlackoutMood.value)
);

function selectEffect(id: EffectStyle) {
  emit("update:modelValue", id);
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
      :title="t('effect.triggerTitle')"
    >
      <Waves class="w-3.5 h-3.5 text-[var(--aether-text-muted)] shrink-0" :stroke-width="1.5" />
      <span class="whitespace-nowrap">{{ currentLabel }}</span>

      <span
        v-if="paletteOnly || blackoutEffective"
        class="flex items-center gap-1.5 pl-2 border-l border-[var(--aether-rule)] text-[var(--aether-text-secondary)]"
      >
        <Palette
          v-if="paletteOnly"
          class="w-3.5 h-3.5"
          :stroke-width="1.5"
          title="Jen z palety obalu alba"
        />
        <Zap
          v-if="blackoutEffective"
          class="w-3.5 h-3.5"
          :stroke-width="1.5"
          title="Dynamický kontrast a zhasínání zón"
        />
      </span>

      <ChevronDown
        class="w-3.5 h-3.5 text-[var(--aether-text-muted)] transition-transform duration-150"
        :stroke-width="1.5"
        :class="open ? 'rotate-180' : ''"
      />
    </button>

    <Transition name="popover-fade">
      <div
        v-if="open"
        class="aether-popover absolute left-1/2 -translate-x-1/2 mt-2 w-84 p-2 z-40"
      >
        <div class="px-2.5 pt-1 pb-2 aether-kicker">{{ t("effect.header") }}</div>

        <div class="max-h-64 overflow-y-auto aether-scroll flex flex-col gap-0.5">
          <button
            v-for="opt in EFFECT_OPTIONS"
            :key="opt.id"
            type="button"
            @click="selectEffect(opt.id)"
            class="w-full rounded-[4px] px-2.5 py-2 flex items-center justify-between gap-3 text-left transition-colors cursor-pointer"
            :class="
              modelValue === opt.id
                ? 'bg-[var(--aether-surface-2)] text-[var(--aether-text-primary)]'
                : 'text-[var(--aether-text-secondary)] hover:bg-[var(--aether-surface-ghost)] hover:text-[var(--aether-text-primary)]'
            "
          >
            <div class="min-w-0">
              <span class="text-[12px] font-medium block truncate">{{ tEffect(opt.id) }}</span>
              <p class="text-[10.5px] text-[var(--aether-text-muted)] truncate mt-0.5">
                {{ tEffectDesc(opt.id) }}
              </p>
            </div>
            <Check
              v-if="modelValue === opt.id"
              class="w-3.5 h-3.5 text-[var(--aether-text-primary)] shrink-0"
              :stroke-width="1.75"
            />
          </button>
        </div>

        <!-- Crisp Editorial Toggles: Palette Lock & Optical Segment Blackout -->
        <div class="mt-2 pt-2 border-t border-[var(--aether-rule)] flex flex-col gap-0.5">
          <button
            type="button"
            role="switch"
            :aria-checked="paletteOnly"
            @click="emit('update:paletteOnly', !paletteOnly)"
            class="w-full rounded-[4px] px-2.5 py-2 flex items-center justify-between gap-3 text-left hover:bg-[var(--aether-surface-ghost)] transition-colors cursor-pointer"
          >
            <div class="flex items-center gap-2.5 min-w-0">
              <Palette class="w-3.5 h-3.5 text-[var(--aether-text-muted)] shrink-0" :stroke-width="1.5" />
              <div class="min-w-0">
                <span class="text-[12px] font-medium text-[var(--aether-text-primary)] block">
                  {{ t("effect.paletteOnly") }}
                </span>
                <span class="text-[10.5px] text-[var(--aether-text-muted)] block truncate">
                  {{ t("effect.paletteOnlyDesc") }}
                </span>
              </div>
            </div>
            <span
              class="w-8 h-4 rounded-[2px] p-0.5 transition-colors duration-150 flex items-center shrink-0"
              :class="paletteOnly ? 'bg-[var(--aether-text-primary)]' : 'bg-white/12'"
            >
              <span
                class="w-3 h-3 rounded-[1px] transition-transform duration-150"
                :class="
                  paletteOnly
                    ? 'translate-x-4 bg-[var(--aether-bg)]'
                    : 'translate-x-0 bg-[var(--aether-text-secondary)]'
                "
              />
            </span>
          </button>

          <button
            type="button"
            role="switch"
            :aria-checked="blackoutEffective"
            :disabled="isFocusMood"
            @click="emit('update:beatBlackout', !beatBlackout)"
            class="w-full rounded-[4px] px-2.5 py-2 flex items-center justify-between gap-3 text-left hover:bg-[var(--aether-surface-ghost)] disabled:opacity-40 transition-colors cursor-pointer"
          >
            <div class="flex items-center gap-2.5 min-w-0">
              <Zap class="w-3.5 h-3.5 text-[var(--aether-text-muted)] shrink-0" :stroke-width="1.5" />
              <div class="min-w-0">
                <div class="flex items-center gap-1.5">
                  <span class="text-[12px] font-medium text-[var(--aether-text-primary)]">
                    {{ t("effect.beatBlackout") }}
                  </span>
                  <span
                    v-if="autoBlackoutMood && !beatBlackout"
                    class="font-mono-tech text-[9.5px] text-[var(--aether-text-muted)]"
                  >
                    Auto
                  </span>
                  <span
                    v-else-if="isFocusMood"
                    class="text-[10px] text-[var(--aether-text-muted)]"
                  >
                    {{ t("effect.disabledInFocus") }}
                  </span>
                </div>
                <span class="text-[10.5px] text-[var(--aether-text-muted)] block truncate">
                  {{ t("effect.beatBlackoutDesc") }}
                </span>
              </div>
            </div>
            <span
              class="w-8 h-4 rounded-[2px] p-0.5 transition-colors duration-150 flex items-center shrink-0"
              :class="blackoutEffective ? 'bg-[var(--aether-text-primary)]' : 'bg-white/12'"
            >
              <span
                class="w-3 h-3 rounded-[1px] transition-transform duration-150"
                :class="
                  blackoutEffective
                    ? 'translate-x-4 bg-[var(--aether-bg)]'
                    : 'translate-x-0 bg-[var(--aether-text-secondary)]'
                "
              />
            </span>
          </button>
        </div>
      </div>
    </Transition>
  </div>
</template>
