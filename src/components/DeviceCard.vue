<script setup lang="ts">
import { computed } from "vue";
import { Settings2, Trash2, Sun } from "lucide-vue-next";
import ModeSwitcher from "./ModeSwitcher.vue";
import {
  hexToRgb,
  rgbToCss,
  rgbToHex,
  type DeviceConfig,
  type DeviceRuntimeStatus,
  type LightMode,
  type RgbColor,
} from "../types/lumaflow";

const props = defineProps<{
  device: DeviceConfig;
  status?: DeviceRuntimeStatus;
  globalMode: LightMode;
  syncEnabled: boolean;
}>();

const emit = defineEmits<{
  (e: "toggle-enabled", id: string, enabled: boolean): void;
  (e: "change-mode", id: string, mode: LightMode | null): void;
  (e: "change-brightness", id: string, brightness: number): void;
  (e: "change-static-color", id: string, color: RgbColor, useAlbum: boolean): void;
  (e: "edit", device: DeviceConfig): void;
  (e: "delete", id: string): void;
}>();

const subtitle = computed(() => {
  switch (props.device.driver.kind) {
    case "wled":
      return `WLED · ${props.device.driver.ip}:${props.device.driver.port}`;
    case "hue":
      return `Hue DTLS · ${props.device.driver.bridge_ip}`;
    case "aqara":
      return `Aqara · ${props.device.driver.entity_id}`;
    case "hyperx":
      return `HyperX · USB HID (${props.device.driver.columns} zón)`;
    case "trust_gxt160":
      return `Trust GXT 160 · USB HID (max ${props.device.driver.fps} FPS)`;
  }
});

const effectiveMode = computed<LightMode>(() => props.device.mode_override ?? props.globalMode);

const liveDotColor = computed(() => {
  if (!props.device.enabled || !props.syncEnabled) return "rgba(255, 255, 255, 0.22)";
  const c = props.status?.last_color;
  if (c && (c.r > 3 || c.g > 3 || c.b > 3)) {
    return rgbToCss(c);
  }
  return rgbToCss(props.device.static_color);
});

function onBrightnessInput(event: Event) {
  const val = parseFloat((event.target as HTMLInputElement).value);
  emit("change-brightness", props.device.id, val);
}

function onColorInput(event: Event) {
  const hex = (event.target as HTMLInputElement).value;
  emit("change-static-color", props.device.id, hexToRgb(hex), false);
}
</script>

<template>
  <article
    class="party-stagger-item group glass-panel rounded-[20px] p-6 flex flex-col gap-4 transition-opacity duration-200"
    :class="!device.enabled ? 'opacity-50' : ''"
  >
    <!-- Header: Live dot, Editorial Name, Mono IP/Protocol + Hover Actions + Apple Switch -->
    <div class="flex items-center justify-between gap-3">
      <div class="flex items-center gap-3 min-w-0">
        <span
          class="w-2.5 h-2.5 rounded-full shrink-0 transition-all duration-300"
          :style="{
            backgroundColor: liveDotColor,
            boxShadow: device.enabled && syncEnabled ? `0 0 10px ${liveDotColor}` : 'none',
          }"
        />
        <div class="min-w-0">
          <h3 class="font-display text-[15px] font-bold text-white/95 truncate leading-tight">
            {{ device.name }}
          </h3>
          <p class="font-mono-tech text-[11px] text-white/45 truncate mt-0.5">{{ subtitle }}</p>
        </div>
      </div>

      <div class="flex items-center gap-1.5 shrink-0">
        <button
          type="button"
          @click="emit('edit', device)"
          class="w-8 h-8 rounded-full flex items-center justify-center text-white/35 hover:text-white hover:bg-white/10 transition cursor-pointer"
          title="Nastavení zařízení"
        >
          <Settings2 class="w-4 h-4" :stroke-width="1.6" />
        </button>
        <button
          type="button"
          @click="emit('delete', device.id)"
          class="w-8 h-8 rounded-full flex items-center justify-center text-white/35 hover:text-rose-300 hover:bg-white/10 transition cursor-pointer"
          title="Odstranit zařízení"
        >
          <Trash2 class="w-4 h-4" :stroke-width="1.6" />
        </button>

        <!-- Clean Apple-style Toggle Switch -->
        <button
          type="button"
          role="switch"
          :aria-checked="device.enabled"
          @click="emit('toggle-enabled', device.id, !device.enabled)"
          class="ml-1 w-9 h-5 rounded-full p-0.5 transition-colors duration-200 cursor-pointer flex items-center"
          :class="device.enabled ? 'bg-white' : 'bg-white/15'"
          :title="device.enabled ? 'Vypnout' : 'Zapnout'"
        >
          <span
            class="w-4 h-4 rounded-full transition-transform duration-200"
            :class="device.enabled ? 'translate-x-4 bg-zinc-950' : 'translate-x-0 bg-white/75'"
          />
        </button>
      </div>
    </div>

    <!-- Compact Mode Selector + Optional Static Color Dot -->
    <div class="flex items-center justify-between gap-2 flex-wrap">
      <ModeSwitcher
        :model-value="device.mode_override"
        allow-global-inherit
        allow-party-mode
        compact
        @update:model-value="(m) => emit('change-mode', device.id, m)"
      />

      <div v-if="effectiveMode === 'static'" class="flex items-center gap-2 font-ui">
        <label class="cursor-pointer flex items-center" title="Zvolit statickou barvu">
          <input
            type="color"
            :value="rgbToHex(device.static_color)"
            @input="onColorInput"
            class="w-5 h-5 rounded-full bg-transparent border-0 cursor-pointer"
          />
        </label>
        <button
          type="button"
          @click="emit('change-static-color', device.id, device.static_color, !device.use_album_color)"
          class="text-[11.5px] px-3 py-1 rounded-full font-medium transition cursor-pointer"
          :class="
            device.use_album_color
              ? 'bg-white text-zinc-950'
              : 'glass-control text-white/55 hover:text-white'
          "
        >
          Album
        </button>
      </div>
    </div>

    <!-- Thin Apple Brightness Slider -->
    <div class="flex items-center gap-3">
      <Sun class="w-4 h-4 text-white/40 shrink-0" :stroke-width="1.6" />
      <input
        type="range"
        min="0.05"
        max="1"
        step="0.01"
        :value="device.brightness"
        @input="onBrightnessInput"
        class="apple-slider flex-1"
      />
      <span class="font-mono-tech text-[11.5px] text-white/55 w-9 text-right">
        {{ Math.round(device.brightness * 100) }}%
      </span>
    </div>

    <!-- Quiet Single-Line Status / Error -->
    <div class="flex items-center justify-between text-[11px] font-ui text-white/40">
      <span class="truncate" :class="status?.last_error && device.enabled ? 'text-rose-300/85' : ''">
        {{
          !syncEnabled
            ? device.driver.kind === "hyperx"
              ? "USB uvolněno (onboard)"
              : device.driver.kind === "trust_gxt160"
                ? "USB uvolněno"
                : "Sync pozastaven"
            : status?.last_error && device.enabled
              ? status.last_error
              : status?.status_text || (device.enabled ? "Připravuji..." : "Pozastaveno")
        }}
      </span>
      <span
        v-if="syncEnabled && status?.connected && device.driver.kind !== 'aqara'"
        class="shrink-0 ml-2 font-mono-tech text-white/45"
      >
        {{ status.fps_actual.toFixed(0) }} FPS
      </span>
    </div>
  </article>
</template>
