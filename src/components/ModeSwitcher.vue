<script setup lang="ts">
import { computed } from "vue";
import type { LightMode } from "../types/lumaflow";
import { useI18n } from "../i18n/useI18n";

const { t } = useI18n();

const props = withDefaults(
  defineProps<{
    modelValue: LightMode | null;
    allowGlobalInherit?: boolean;
    allowPartyMode?: boolean;
    compact?: boolean;
  }>(),
  {
    allowGlobalInherit: false,
    allowPartyMode: false,
    compact: false,
  }
);

const emit = defineEmits<{
  (e: "update:modelValue", value: LightMode | null): void;
}>();

const modes = computed<Array<{ id: LightMode; label: string; hint: string }>>(() => {
  const base: Array<{ id: LightMode; label: string; hint: string }> = [
    { id: "auto", label: t("mode.auto"), hint: t("mode.autoHint") },
    { id: "bass_only", label: t("mode.bass"), hint: t("mode.bassHint") },
    { id: "static", label: t("mode.static"), hint: t("mode.staticHint") },
  ];
  if (props.allowPartyMode) {
    base.push({ id: "party", label: t("mode.party"), hint: t("mode.partyHint") });
  }
  return base;
});

function selectMode(mode: LightMode | null) {
  emit("update:modelValue", mode);
}
</script>

<template>
  <div
    class="font-ui inline-flex items-center p-0.5 aether-segment-track gap-0.5 flex-wrap"
    :class="compact ? 'text-[10.5px]' : 'text-[12px]'"
  >
    <button
      v-if="props.allowGlobalInherit"
      type="button"
      @click="selectMode(null)"
      :title="t('mode.globalHint')"
      class="rounded-[2px] font-medium transition-colors duration-150 cursor-pointer"
      :class="[
        compact ? 'px-2.5 py-1' : 'px-3.5 py-1.5',
        modelValue === null
          ? 'bg-[var(--aether-text-primary)] text-[var(--aether-bg)] font-semibold'
          : 'text-[var(--aether-text-secondary)] hover:text-[var(--aether-text-primary)]',
      ]"
    >
      {{ t("mode.global") }}
    </button>

    <button
      v-for="m in modes"
      :key="m.id"
      type="button"
      @click="selectMode(m.id)"
      :title="m.hint"
      class="rounded-[2px] font-medium transition-colors duration-150 cursor-pointer"
      :class="[
        compact ? 'px-2.5 py-1' : 'px-3.5 py-1.5',
        modelValue === m.id
          ? 'bg-[var(--aether-text-primary)] text-[var(--aether-bg)] font-semibold'
          : 'text-[var(--aether-text-secondary)] hover:text-[var(--aether-text-primary)]',
      ]"
    >
      {{ m.label }}
    </button>
  </div>
</template>
