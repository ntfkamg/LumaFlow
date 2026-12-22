<script setup lang="ts">
import { Plus } from "lucide-vue-next";
import DeviceCard from "./DeviceCard.vue";
import { useI18n } from "../i18n/useI18n";
import type {
  DeviceConfig,
  DeviceRuntimeStatus,
  LightMode,
  RgbColor,
} from "../types/lumaflow";

const { t } = useI18n();

defineProps<{
  devices: DeviceConfig[];
  deviceStatuses: Record<string, DeviceRuntimeStatus>;
  globalMode: LightMode;
  syncEnabled: boolean;
}>();

const emit = defineEmits<{
  (e: "add"): void;
  (e: "edit", device: DeviceConfig): void;
  (e: "delete", id: string): void;
  (e: "toggle-enabled", id: string, enabled: boolean): void;
  (e: "change-mode", id: string, mode: LightMode | null): void;
  (e: "change-brightness", id: string, brightness: number): void;
  (e: "change-static-color", id: string, color: RgbColor, useAlbum: boolean): void;
}>();
</script>

<template>
  <section class="flex flex-col gap-4">
    <div class="flex items-center justify-between">
      <div class="flex items-center gap-3">
        <h2 class="aether-kicker">{{ t("devices.title") }}</h2>
        <span class="font-mono-tech text-[11px] text-[var(--aether-text-muted)]">
          {{ String(devices.length).padStart(2, "0") }}
        </span>
      </div>

      <button
        type="button"
        @click="emit('add')"
        class="font-ui aether-control px-3.5 py-1.5 text-[11.5px] font-medium flex items-center gap-1.5 cursor-pointer"
      >
        <Plus class="w-3.5 h-3.5" :stroke-width="1.5" />
        <span>{{ t("devices.add") }}</span>
      </button>
    </div>

    <!-- Matte Editorial Empty State -->
    <div
      v-if="devices.length === 0"
      class="party-stagger-item aether-panel px-7 py-8 flex flex-col sm:flex-row items-center justify-between gap-4"
    >
      <div>
        <h3 class="aether-headline text-[17px] font-bold">
          {{ t("devices.emptyTitle") }}
        </h3>
        <p class="font-ui text-xs text-[var(--aether-text-secondary)] mt-1.5">
          {{ t("devices.emptyDesc") }}
        </p>
      </div>
      <button
        type="button"
        @click="emit('add')"
        class="font-ui bg-[var(--aether-text-primary)] text-[var(--aether-bg)] rounded-[4px] px-4 py-2 text-xs font-semibold flex items-center gap-1.5 hover:opacity-90 transition shrink-0 cursor-pointer"
      >
        <Plus class="w-3.5 h-3.5" :stroke-width="1.75" />
        <span>{{ t("devices.addFirst") }}</span>
      </button>
    </div>

    <!-- Balanced Matte Editorial Module Grid -->
    <div
      v-else
      class="grid gap-4 [grid-template-columns:repeat(auto-fit,minmax(340px,1fr))]"
    >
      <DeviceCard
        v-for="device in devices"
        :key="device.id"
        :device="device"
        :status="deviceStatuses[device.id]"
        :global-mode="globalMode"
        :sync-enabled="syncEnabled"
        @toggle-enabled="(id, en) => emit('toggle-enabled', id, en)"
        @change-mode="(id, m) => emit('change-mode', id, m)"
        @change-brightness="(id, b) => emit('change-brightness', id, b)"
        @change-static-color="(id, c, a) => emit('change-static-color', id, c, a)"
        @edit="(d) => emit('edit', d)"
        @delete="(id) => emit('delete', id)"
      />
    </div>
  </section>
</template>
