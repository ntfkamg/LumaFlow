<script setup lang="ts">
import { computed } from "vue";
import { Settings2, Trash2, Sun } from "lucide-vue-next";
import ModeSwitcher from "./ModeSwitcher.vue";
import { useI18n } from "../i18n/useI18n";
import {
  hexToRgb,
  rgbToCss,
  rgbToHex,
  type DeviceConfig,
  type DeviceRuntimeStatus,
  type LightMode,
  type RgbColor,
} from "../types/lumaflow";

const { t } = useI18n();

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
    class="party-stagger-item group aether-panel p-5 flex flex-col gap-4 transition-opacity duration-200 relative overflow-hidden"
    :class="!device.enabled ? 'opacity-50' : ''"
  >
    <!-- Subtle curated top live-color hairline (1.5px) -->
    <span
      class="absolute top-0 left-0 right-0 h-[1.5px] transition-colors duration-300"
      :style="{
        backgroundColor: device.enabled && syncEnabled ? liveDotColor : 'transparent',
        opacity: device.enabled && syncEnabled ? 0.65 : 0,
      }"
    />

    <!-- Header: Status Dot, Editorial Name, Mono Protocol + Actions + Crisp Switch -->
    <div class="flex items-center justify-between gap-3">
      <div class="flex items-center gap-3 min-w-0">
        <span
          class="w-2 h-2 rounded-full shrink-0 transition-colors duration-300"
          :style="{ backgroundColor: liveDotColor }"
        />
        <div class="min-w-0">
          <h3 class="aether-headline text-[15px] font-bold truncate">
            {{ device.name }}
          </h3>
          <p class="font-mono-tech text-[10.5px] text-[var(--aether-text-muted)] truncate mt-0.5">
            {{ subtitle }}
          </p>
        </div>
      </div>

      <div class="flex items-center gap-1 shrink-0">
        <button
          type="button"
          @click="emit('edit', device)"
          class="w-7 h-7 rounded-[4px] flex items-center justify-center text-[var(--aether-text-muted)] hover:text-[var(--aether-text-primary)] hover:bg-[var(--aether-surface-2)] transition cursor-pointer"
          :title="t('devices.settings')"
        >
          <Settings2 class="w-3.5 h-3.5" :stroke-width="1.5" />
        </button>
        <button
          type="button"
          @click="emit('delete', device.id)"
          class="w-7 h-7 rounded-[4px] flex items-center justify-center text-[var(--aether-text-muted)] hover:text-rose-300 hover:bg-[var(--aether-surface-2)] transition cursor-pointer"
          :title="t('devices.delete')"
        >
          <Trash2 class="w-3.5 h-3.5" :stroke-width="1.5" />
        </button>

        <!-- Sharp Gallery Toggle Switch -->
        <button
          type="button"
          role="switch"
          :aria-checked="device.enabled"
          @click="emit('toggle-enabled', device.id, !device.enabled)"
          class="ml-1.5 w-8 h-4 rounded-[2px] p-0.5 transition-colors duration-150 cursor-pointer flex items-center"
          :class="device.enabled ? 'bg-[var(--aether-text-primary)]' : 'bg-white/12'"
          :title="device.enabled ? t('devices.turnOff') : t('devices.turnOn')"
        >
          <span
            class="w-3 h-3 rounded-[1px] transition-transform duration-150"
            :class="
              device.enabled
                ? 'translate-x-4 bg-[var(--aether-bg)]'
                : 'translate-x-0 bg-[var(--aether-text-secondary)]'
            "
          />
        </button>
      </div>
    </div>

    <!-- Compact Mode Selector + Optional Static Color -->
    <div class="flex items-center justify-between gap-2 flex-wrap">
      <ModeSwitcher
        :model-value="device.mode_override"
        allow-global-inherit
        allow-party-mode
        compact
        @update:model-value="(m) => emit('change-mode', device.id, m)"
      />

      <div v-if="effectiveMode === 'static'" class="flex items-center gap-2 font-ui">
        <label class="cursor-pointer flex items-center" :title="t('np.useAsStatic')">
          <input
            type="color"
            :value="rgbToHex(device.static_color)"
            @input="onColorInput"
            class="w-4 h-4 rounded-[2px] bg-transparent border-0 cursor-pointer"
          />
        </label>
        <button
          type="button"
          @click="emit('change-static-color', device.id, device.static_color, !device.use_album_color)"
          class="text-[11px] px-2.5 py-1 rounded-[4px] font-medium transition cursor-pointer border"
          :class="
            device.use_album_color
              ? 'bg-[var(--aether-text-primary)] text-[var(--aether-bg)] border-transparent'
              : 'aether-control text-[var(--aether-text-secondary)]'
          "
        >
          {{ t("devices.album") }}
        </button>
      </div>
    </div>

    <!-- Precision Hairline Brightness Slider -->
    <div class="flex items-center gap-3">
      <Sun class="w-3.5 h-3.5 text-[var(--aether-text-muted)] shrink-0" :stroke-width="1.5" />
      <input
        type="range"
        min="0.05"
        max="1"
        step="0.01"
        :value="device.brightness"
        @input="onBrightnessInput"
        class="aether-slider flex-1"
      />
      <span class="font-mono-tech text-[11px] text-[var(--aether-text-secondary)] w-9 text-right">
        {{ Math.round(device.brightness * 100) }}%
      </span>
    </div>

    <!-- Quiet Hairline Status Footer -->
    <div class="pt-2.5 border-t border-[var(--aether-rule)] flex items-center justify-between text-[10.5px] font-ui text-[var(--aether-text-muted)]">
      <span class="truncate" :class="status?.last_error && device.enabled ? 'text-rose-300/85' : ''">
        {{
          !syncEnabled
            ? device.driver.kind === "hyperx"
              ? t("devices.idleOffOnboard")
              : t("devices.idleOff")
            : status?.last_error && device.enabled
              ? status.last_error
              : status?.status_text || (device.enabled ? t("devices.preparing") : t("devices.paused"))
        }}
      </span>
      <span
        v-if="syncEnabled && status?.connected && device.driver.kind !== 'aqara'"
        class="shrink-0 ml-2 font-mono-tech text-[var(--aether-text-secondary)]"
      >
        {{ status.fps_actual.toFixed(0) }} FPS
      </span>
    </div>
  </article>
</template>
