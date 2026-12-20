<script setup lang="ts">
import { Plus } from "lucide-vue-next";
import DeviceCard from "./DeviceCard.vue";
import type {
  DeviceConfig,
  DeviceRuntimeStatus,
  LightMode,
  RgbColor,
} from "../types/lumaflow";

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
    <div class="flex items-center justify-between px-1">
      <div class="flex items-center gap-2.5">
        <h2 class="font-display text-sm font-bold tracking-tight text-white/85">
          Světla a zóny
        </h2>
        <span class="font-mono-tech text-xs text-white/35">{{ devices.length }}</span>
      </div>

      <button
        type="button"
        @click="emit('add')"
        class="font-ui glass-control rounded-full px-4 py-2 text-xs font-medium text-white/90 flex items-center gap-1.5 cursor-pointer"
      >
        <Plus class="w-3.5 h-3.5" :stroke-width="1.6" />
        <span>Přidat světlo</span>
      </button>
    </div>

    <!-- Minimal Editorial Empty State -->
    <div
      v-if="devices.length === 0"
      class="party-stagger-item glass-panel rounded-[20px] px-7 py-8 flex flex-col sm:flex-row items-center justify-between gap-4"
    >
      <div>
        <h3 class="font-display text-base font-bold text-white/90">
          Zatím nemáte přidaná žádná světla
        </h3>
        <p class="font-ui text-xs text-white/45 mt-1">
          Připojte WLED / Gledopto (DDP UDP 4048), Philips Hue Entertainment v2 (DTLS), Aqara
          (Home Assistant WS), HyperX Alloy Origins nebo Trust GXT 160 Ture (USB HID).
        </p>
      </div>
      <button
        type="button"
        @click="emit('add')"
        class="font-ui bg-white text-zinc-950 rounded-full px-5 py-2.5 text-xs font-semibold flex items-center gap-1.5 hover:opacity-90 active:scale-95 transition shrink-0 cursor-pointer"
      >
        <Plus class="w-3.5 h-3.5" :stroke-width="1.75" />
        <span>Přidat první zařízení</span>
      </button>
    </div>

    <!-- Auto-Fit Full-Width Grid (2 cards = 50/50, 3+ cards = 3 cols, zero empty right gap) -->
    <div
      v-else
      class="grid gap-5 [grid-template-columns:repeat(auto-fit,minmax(340px,1fr))]"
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
