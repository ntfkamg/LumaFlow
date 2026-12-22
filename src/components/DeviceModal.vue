<script setup lang="ts">
import { computed, ref, watch } from "vue";
import {
  Check,
  ChevronDown,
  Cpu,
  Keyboard,
  Lightbulb,
  Link2,
  Mouse,
  RefreshCw,
  Usb,
  Wifi,
  X,
} from "lucide-vue-next";
import { useDevices } from "../composables/useDevices";
import { useI18n } from "../i18n/useI18n";
import type {
  DeviceConfig,
  HueEntertainmentArea,
  HyperXDetectionInfo,
  TrustGxt160DetectionInfo,
} from "../types/lumaflow";

const { t } = useI18n();

const props = defineProps<{
  open: boolean;
  editingDevice: DeviceConfig | null;
}>();

const emit = defineEmits<{
  (e: "close"): void;
  (e: "save", device: DeviceConfig): void;
}>();

type DriverKind = "wled" | "hue" | "aqara" | "hyperx" | "trust_gxt160";

const platformOptions: Array<{
  id: DriverKind;
  title: string;
  protocol: string;
  icon: typeof Cpu;
}> = [
  {
    id: "wled",
    title: "WLED / Gledopto",
    protocol: "DDP UDP 4048",
    icon: Cpu,
  },
  {
    id: "hue",
    title: "Philips Hue",
    protocol: "Entertainment DTLS",
    icon: Lightbulb,
  },
  {
    id: "aqara",
    title: "Aqara",
    protocol: "Home Assistant WS",
    icon: Wifi,
  },
  {
    id: "hyperx",
    title: "HyperX Alloy Origins",
    protocol: "USB HID · Nativní",
    icon: Keyboard,
  },
  {
    id: "trust_gxt160",
    title: "Trust GXT 160 Ture",
    protocol: "USB HID · Nativní",
    icon: Mouse,
  },
];

const kind = ref<DriverKind>("wled");
const id = ref("");
const name = ref("");
const zone = ref("Pracovna");
const brightness = ref(0.85);

const wledIp = ref("192.168.1.50");
const wledPort = ref(4048);
const wledLedCount = ref(60);
const wledFps = ref(60);

const hueBridgeIp = ref("192.168.1.10");
const hueUsername = ref("");
const hueClientKey = ref("");
const hueAppId = ref("");
const hueAreaId = ref("");
const hueChannelCount = ref(4);
const hueAreas = ref<HueEntertainmentArea[]>([]);
const hueDropdownOpen = ref(false);

const aqaraHaUrl = ref("http://homeassistant.local:8123");
const aqaraToken = ref("");
const aqaraEntityId = ref("light.aqara_bulb");
const aqaraIntervalMs = ref(1800);
const aqaraTransitionSecs = ref(1.5);

const hyperxColumns = ref(22);
const hyperxFps = ref(60);
const hyperxDetection = ref<HyperXDetectionInfo | null>(null);
const hyperxChecking = ref(false);

const trustFps = ref(10);
const trustDetection = ref<TrustGxt160DetectionInfo | null>(null);
const trustChecking = ref(false);

const busy = ref(false);
const feedbackMessage = ref<string | null>(null);
const feedbackIsError = ref(false);

const {
  pairHueBridge,
  listHueEntertainmentAreas,
  testHomeAssistant,
  detectHyperXKeyboard,
  detectTrustGxt160,
} = useDevices();

const trustMinIntervalMs = computed(() =>
  Math.max(67, Math.round(1000 / Math.max(1, Math.min(15, trustFps.value))))
);

const selectedHueAreaLabel = computed(() => {
  const found = hueAreas.value.find((a) => a.id === hueAreaId.value);
  return found ? `${found.name} (${found.channel_count} ch)` : "Vyberte Entertainment Area";
});

function formatHexId(val: number | null): string {
  if (val === null || val === undefined) return "0x0000";
  return `0x${val.toString(16).toUpperCase().padStart(4, "0")}`;
}

async function handleDetectHyperX() {
  hyperxChecking.value = true;
  try {
    const info = await detectHyperXKeyboard();
    hyperxDetection.value = info;
    if (info.connected) {
      hyperxColumns.value = info.key_columns || 22;
      if (!name.value.trim() && info.product_name) {
        name.value = info.product_name;
      }
    }
  } catch (err) {
    hyperxDetection.value = {
      connected: false,
      product_name: null,
      vendor_id: null,
      product_id: null,
      interface_number: null,
      key_columns: 22,
    };
    console.warn("HyperX USB detection error:", err);
  } finally {
    hyperxChecking.value = false;
  }
}

async function handleDetectTrustGxt160() {
  trustChecking.value = true;
  try {
    const info = await detectTrustGxt160();
    trustDetection.value = info;
    if (info.connected && !name.value.trim() && info.product_name) {
      name.value = info.product_name;
    }
  } catch (err) {
    trustDetection.value = {
      connected: false,
      product_name: null,
      vendor_id: null,
      product_id: null,
      interface_number: null,
      usage_page: null,
    };
    console.warn("Trust GXT 160 USB detection error:", err);
  } finally {
    trustChecking.value = false;
  }
}

function resetForm(dev: DeviceConfig | null) {
  feedbackMessage.value = null;
  feedbackIsError.value = false;
  hueAreas.value = [];
  hueDropdownOpen.value = false;
  hyperxDetection.value = null;
  trustDetection.value = null;

  if (!dev) {
    id.value = "";
    name.value = "";
    zone.value = "Pracovna";
    brightness.value = 0.85;
    kind.value = "wled";
    wledIp.value = "192.168.1.50";
    wledPort.value = 4048;
    wledLedCount.value = 60;
    wledFps.value = 60;
    hueBridgeIp.value = "192.168.1.10";
    hueUsername.value = "";
    hueClientKey.value = "";
    hueAppId.value = "";
    hueAreaId.value = "";
    hueChannelCount.value = 4;
    aqaraHaUrl.value = "http://homeassistant.local:8123";
    aqaraToken.value = "";
    aqaraEntityId.value = "light.aqara_bulb";
    aqaraIntervalMs.value = 1800;
    aqaraTransitionSecs.value = 1.5;
    hyperxColumns.value = 22;
    hyperxFps.value = 60;
    trustFps.value = 10;
    return;
  }

  id.value = dev.id;
  name.value = dev.name;
  zone.value = dev.zone;
  brightness.value = dev.brightness;
  kind.value = dev.driver.kind;

  if (dev.driver.kind === "wled") {
    wledIp.value = dev.driver.ip;
    wledPort.value = dev.driver.port;
    wledLedCount.value = dev.driver.led_count;
    wledFps.value = dev.driver.fps;
  } else if (dev.driver.kind === "hue") {
    hueBridgeIp.value = dev.driver.bridge_ip;
    hueUsername.value = dev.driver.username;
    hueClientKey.value = dev.driver.client_key;
    hueAppId.value = dev.driver.application_id;
    hueAreaId.value = dev.driver.entertainment_area_id;
    hueChannelCount.value = dev.driver.channel_count;
  } else if (dev.driver.kind === "aqara") {
    aqaraHaUrl.value = dev.driver.ha_url;
    aqaraToken.value = dev.driver.access_token;
    aqaraEntityId.value = dev.driver.entity_id;
    aqaraIntervalMs.value = Math.max(1500, dev.driver.min_interval_ms);
    aqaraTransitionSecs.value = dev.driver.transition_secs;
  } else if (dev.driver.kind === "hyperx") {
    hyperxColumns.value = dev.driver.columns;
    hyperxFps.value = dev.driver.fps;
    void handleDetectHyperX();
  } else if (dev.driver.kind === "trust_gxt160") {
    trustFps.value = Math.max(1, Math.min(15, dev.driver.fps || 10));
    void handleDetectTrustGxt160();
  }
}

watch(
  () => [props.open, props.editingDevice] as const,
  ([isOpen, dev]) => {
    if (isOpen) {
      resetForm(dev);
    }
  },
  { immediate: true }
);

watch(kind, (nextKind) => {
  feedbackMessage.value = null;
  if (nextKind === "hyperx" && props.open) {
    void handleDetectHyperX();
  } else if (nextKind === "trust_gxt160" && props.open) {
    void handleDetectTrustGxt160();
  }
});

async function handlePairHue() {
  busy.value = true;
  feedbackMessage.value = null;
  try {
    const result = await pairHueBridge(hueBridgeIp.value);
    hueUsername.value = result.username;
    hueClientKey.value = result.client_key;
    hueAppId.value = result.application_id;
    feedbackIsError.value = false;
    feedbackMessage.value = "Hue Bridge spárován. Načítám Entertainment Areas...";
    await handleFetchHueAreas();
  } catch (err) {
    feedbackIsError.value = true;
    feedbackMessage.value = String(err);
  } finally {
    busy.value = false;
  }
}

async function handleFetchHueAreas() {
  busy.value = true;
  try {
    const areas = await listHueEntertainmentAreas(hueBridgeIp.value, hueUsername.value);
    hueAreas.value = areas;
    if (areas.length > 0 && !hueAreaId.value) {
      hueAreaId.value = areas[0].id;
      hueChannelCount.value = areas[0].channel_count;
    }
    feedbackIsError.value = false;
    feedbackMessage.value =
      areas.length > 0
        ? `Nalezeno ${areas.length} Entertainment Areas.`
        : "Na Hue Bridge nebyla nalezena žádná Entertainment Area.";
  } catch (err) {
    feedbackIsError.value = true;
    feedbackMessage.value = String(err);
  } finally {
    busy.value = false;
  }
}

function selectHueArea(area: HueEntertainmentArea) {
  hueAreaId.value = area.id;
  hueChannelCount.value = area.channel_count;
  hueDropdownOpen.value = false;
}

async function handleTestHa() {
  busy.value = true;
  feedbackMessage.value = null;
  try {
    const msg = await testHomeAssistant(
      aqaraHaUrl.value,
      aqaraToken.value,
      aqaraEntityId.value
    );
    feedbackIsError.value = false;
    feedbackMessage.value = msg;
  } catch (err) {
    feedbackIsError.value = true;
    feedbackMessage.value = String(err);
  } finally {
    busy.value = false;
  }
}

function handleSubmit() {
  const defaultName =
    kind.value === "wled"
      ? "WLED Pásek"
      : kind.value === "hue"
        ? "Philips Hue"
        : kind.value === "aqara"
          ? "Aqara Žárovka"
          : kind.value === "hyperx"
            ? hyperxDetection.value?.product_name || "HyperX Alloy Origins"
            : trustDetection.value?.product_name || "Trust GXT 160 Ture";

  const driver =
    kind.value === "wled"
      ? {
          kind: "wled" as const,
          ip: wledIp.value.trim(),
          port: Number(wledPort.value) || 4048,
          led_count: Math.max(1, Number(wledLedCount.value) || 60),
          fps: Math.max(10, Math.min(60, Number(wledFps.value) || 60)),
        }
      : kind.value === "hue"
        ? {
            kind: "hue" as const,
            bridge_ip: hueBridgeIp.value.trim(),
            username: hueUsername.value.trim(),
            client_key: hueClientKey.value.trim(),
            application_id: hueAppId.value.trim(),
            entertainment_area_id: hueAreaId.value.trim(),
            channel_count: Math.max(1, Math.min(20, Number(hueChannelCount.value) || 4)),
          }
        : kind.value === "aqara"
          ? {
              kind: "aqara" as const,
              ha_url: aqaraHaUrl.value.trim(),
              access_token: aqaraToken.value.trim(),
              entity_id: aqaraEntityId.value.trim(),
              min_interval_ms: Math.max(1500, Number(aqaraIntervalMs.value) || 1800),
              transition_secs: Math.max(0.4, Math.min(5, Number(aqaraTransitionSecs.value) || 1.5)),
            }
          : kind.value === "hyperx"
            ? {
                kind: "hyperx" as const,
                columns: Math.max(8, Math.min(24, Number(hyperxColumns.value) || 22)),
                fps: Math.max(15, Math.min(60, Number(hyperxFps.value) || 60)),
              }
            : {
                kind: "trust_gxt160" as const,
                fps: Math.max(1, Math.min(15, Number(trustFps.value) || 10)),
              };

  const payload: DeviceConfig = {
    id: id.value,
    name: name.value.trim() || defaultName,
    zone: zone.value.trim() || "Pracovna",
    enabled: props.editingDevice?.enabled ?? true,
    mode_override: props.editingDevice?.mode_override ?? null,
    brightness: brightness.value,
    static_color: props.editingDevice?.static_color ?? { r: 56, g: 189, b: 248 },
    use_album_color: props.editingDevice?.use_album_color ?? false,
    bass_style: props.editingDevice?.bass_style ?? "pulse",
    driver,
  };

  emit("save", payload);
}
</script>

<template>
  <Teleport to="body">
    <Transition name="modal-backdrop">
      <div
        v-if="open"
        class="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-4 font-ui"
        @click.self="emit('close')"
      >
        <div
          class="modal-sheet aether-popover w-full max-w-2xl p-7 flex flex-col gap-5 max-h-[90vh] overflow-y-auto aether-scroll"
        >
          <!-- Header -->
          <div class="flex items-center justify-between">
            <div>
              <h2 class="font-display text-lg font-bold text-white tracking-tight">
                {{ editingDevice ? t("deviceModal.editTitle") : t("deviceModal.addTitle") }}
              </h2>
              <p class="text-xs text-white/45 mt-0.5">
                {{ t("deviceModal.subtitle") }}
              </p>
            </div>
            <button
              type="button"
              @click="emit('close')"
              class="w-8 h-8 rounded-[4px] aether-control flex items-center justify-center text-[var(--aether-text-secondary)] hover:text-[var(--aether-text-primary)] cursor-pointer"
              :title="t('nav.close')"
            >
              <X class="w-4 h-4" :stroke-width="1.6" />
            </button>
          </div>

          <!-- Custom Liquid Glass Card Selector for Platform (5 platforms incl. HyperX & Trust GXT 160) -->
          <div class="grid grid-cols-2 sm:grid-cols-3 gap-2.5">
            <button
              v-for="opt in platformOptions"
              :key="opt.id"
              type="button"
              @click="kind = opt.id"
              class="relative rounded-[4px] p-3.5 flex flex-col items-start gap-2.5 text-left transition-colors duration-150 cursor-pointer border"
              :class="
                kind === opt.id
                  ? 'bg-[var(--aether-surface-2)] text-[var(--aether-text-primary)] border-[var(--aether-rule-strong)]'
                  : 'bg-[var(--aether-surface-ghost)] text-[var(--aether-text-secondary)] border-[var(--aether-rule)] hover:bg-[var(--aether-surface-2)] hover:text-[var(--aether-text-primary)]'
              "
            >
              <div class="w-full flex items-center justify-between">
                <div
                  class="w-7 h-7 rounded-[4px] flex items-center justify-center transition-colors"
                  :class="kind === opt.id ? 'bg-[var(--aether-text-primary)] text-[var(--aether-bg)]' : 'bg-white/[0.06] text-[var(--aether-text-secondary)]'"
                >
                  <component :is="opt.icon" class="w-4 h-4" :stroke-width="1.6" />
                </div>
                <Check
                  v-if="kind === opt.id"
                  class="w-4 h-4 text-white"
                  :stroke-width="1.75"
                />
              </div>

              <div>
                <span class="text-[12.5px] font-semibold block leading-snug">{{ opt.title }}</span>
                <span class="font-mono-tech text-[10px] text-white/45 block mt-0.5">
                  {{ opt.protocol }}
                </span>
              </div>
            </button>
          </div>

          <!-- Name & Zone -->
          <div class="grid grid-cols-2 gap-3.5">
            <label class="flex flex-col gap-1.5 text-[11.5px] font-medium text-white/55">
              <span>{{ t("deviceModal.name") }}</span>
              <input
                v-model="name"
                type="text"
                :placeholder="
                  kind === 'hyperx'
                    ? 'HyperX Alloy Origins'
                    : kind === 'trust_gxt160'
                      ? 'Trust GXT 160 Ture'
                      : 'Monitor LED'
                "
                class="aether-input px-3 py-2 text-xs"
              />
            </label>
            <label class="flex flex-col gap-1.5 text-[11.5px] font-medium text-white/55">
              <span>{{ t("deviceModal.zone") }}</span>
              <input
                v-model="zone"
                type="text"
                placeholder="Desk"
                class="aether-input px-3 py-2 text-xs"
              />
            </label>
          </div>

          <!-- Contextual Protocol Configuration with Smooth Transition -->
          <Transition name="mode-fade" mode="out-in">
            <!-- WLED Fields -->
            <div v-if="kind === 'wled'" key="wled" class="grid grid-cols-2 gap-3.5">
              <label class="flex flex-col gap-1.5 text-[11.5px] font-medium text-white/55">
                <span>IP adresa</span>
                <input
                  v-model="wledIp"
                  type="text"
                  placeholder="192.168.1.50"
                  class="aether-input px-3 py-2 text-xs font-mono-tech"
                />
              </label>
              <label class="flex flex-col gap-1.5 text-[11.5px] font-medium text-white/55">
                <span>DDP Port</span>
                <input
                  v-model.number="wledPort"
                  type="number"
                  class="aether-input px-3 py-2 text-xs font-mono-tech"
                />
              </label>
              <label class="flex flex-col gap-1.5 text-[11.5px] font-medium text-white/55">
                <span>Počet LED</span>
                <input
                  v-model.number="wledLedCount"
                  type="number"
                  min="1"
                  max="2000"
                  class="aether-input px-3 py-2 text-xs font-mono-tech"
                />
              </label>
              <label class="flex flex-col gap-1.5 text-[11.5px] font-medium text-white/55">
                <span>FPS (10–60)</span>
                <input
                  v-model.number="wledFps"
                  type="number"
                  min="10"
                  max="60"
                  class="aether-input px-3 py-2 text-xs font-mono-tech"
                />
              </label>
            </div>

            <!-- Hue Entertainment v2 Fields -->
            <div v-else-if="kind === 'hue'" key="hue" class="flex flex-col gap-3.5">
              <div class="flex items-end gap-2.5">
                <label class="flex flex-col gap-1.5 text-[11.5px] font-medium text-white/55 flex-1">
                  <span>Hue Bridge IP</span>
                  <input
                    v-model="hueBridgeIp"
                    type="text"
                    placeholder="192.168.1.10"
                    class="aether-input px-3 py-2 text-xs font-mono-tech"
                  />
                </label>
                <button
                  type="button"
                  :disabled="busy"
                  @click="handlePairHue"
                  class="bg-[var(--aether-text-primary)] text-[var(--aether-bg)] rounded-[4px] px-4 py-2 text-xs font-semibold flex items-center gap-1.5 disabled:opacity-40 cursor-pointer"
                  title="Nejprve stiskněte tlačítko na Hue Bridge"
                >
                  <Link2 class="w-3.5 h-3.5" :stroke-width="1.6" />
                  <span>Spárovat</span>
                </button>
              </div>

              <div class="grid grid-cols-2 gap-3.5">
                <label class="flex flex-col gap-1.5 text-[11.5px] font-medium text-white/55">
                  <span>Username</span>
                  <input
                    v-model="hueUsername"
                    type="text"
                    class="aether-input px-3 py-2 text-xs font-mono-tech"
                  />
                </label>
                <label class="flex flex-col gap-1.5 text-[11.5px] font-medium text-white/55">
                  <span>DTLS ClientKey</span>
                  <input
                    v-model="hueClientKey"
                    type="password"
                    class="aether-input px-3 py-2 text-xs font-mono-tech"
                  />
                </label>
              </div>

              <div class="flex items-end gap-2.5">
                <div class="flex flex-col gap-1.5 text-[11.5px] font-medium text-white/55 flex-1 relative">
                  <span>Entertainment Area</span>

                  <div v-if="hueAreas.length > 0" class="relative">
                    <button
                      type="button"
                      @click="hueDropdownOpen = !hueDropdownOpen"
                      class="aether-input w-full px-3 py-2 text-xs flex items-center justify-between gap-2 cursor-pointer"
                    >
                      <span class="truncate">{{ selectedHueAreaLabel }}</span>
                      <ChevronDown
                        class="w-3.5 h-3.5 text-white/45 transition-transform"
                        :stroke-width="1.6"
                        :class="hueDropdownOpen ? 'rotate-180' : ''"
                      />
                    </button>

                    <Transition name="popover-fade">
                      <div
                        v-if="hueDropdownOpen"
                        class="aether-popover absolute left-0 right-0 mt-1.5 p-1.5 z-50 flex flex-col gap-0.5"
                      >
                        <button
                          v-for="area in hueAreas"
                          :key="area.id"
                          type="button"
                          @click="selectHueArea(area)"
                          class="w-full rounded-xl px-3 py-2 flex items-center justify-between text-xs text-left transition cursor-pointer"
                          :class="
                            hueAreaId === area.id
                              ? 'bg-white/12 text-white'
                              : 'text-white/75 hover:bg-white/[0.06] hover:text-white'
                          "
                        >
                          <span class="truncate">{{ area.name }} ({{ area.channel_count }} ch)</span>
                          <Check
                            v-if="hueAreaId === area.id"
                            class="w-3.5 h-3.5 text-white shrink-0"
                            :stroke-width="1.75"
                          />
                        </button>
                      </div>
                    </Transition>
                  </div>

                  <input
                    v-else
                    v-model="hueAreaId"
                    type="text"
                    placeholder="UUID oblasti"
                    class="aether-input px-3 py-2 text-xs font-mono-tech"
                  />
                </div>

                <button
                  type="button"
                  :disabled="busy || !hueUsername"
                  @click="handleFetchHueAreas"
                  class="aether-control px-3.5 py-2 text-xs font-medium flex items-center gap-1.5 disabled:opacity-35 cursor-pointer"
                >
                  <RefreshCw
                    class="w-3.5 h-3.5"
                    :stroke-width="1.6"
                    :class="busy ? 'animate-spin' : ''"
                  />
                  <span>Načíst</span>
                </button>
              </div>
            </div>

            <!-- Aqara HA WS Fields -->
            <div v-else-if="kind === 'aqara'" key="aqara" class="flex flex-col gap-3.5">
              <div class="grid grid-cols-2 gap-3.5">
                <label class="flex flex-col gap-1.5 text-[11.5px] font-medium text-white/55">
                  <span>Home Assistant URL</span>
                  <input
                    v-model="aqaraHaUrl"
                    type="text"
                    placeholder="http://homeassistant.local:8123"
                    class="aether-input px-3 py-2 text-xs font-mono-tech"
                  />
                </label>
                <label class="flex flex-col gap-1.5 text-[11.5px] font-medium text-white/55">
                  <span>Entity ID</span>
                  <input
                    v-model="aqaraEntityId"
                    type="text"
                    placeholder="light.aqara_bulb"
                    class="aether-input px-3 py-2 text-xs font-mono-tech"
                  />
                </label>
              </div>

              <label class="flex flex-col gap-1.5 text-[11.5px] font-medium text-white/55">
                <span>Long-Lived Access Token</span>
                <input
                  v-model="aqaraToken"
                  type="password"
                  class="aether-input px-3 py-2 text-xs font-mono-tech"
                />
              </label>

              <div class="grid grid-cols-2 gap-3.5">
                <label class="flex flex-col gap-1.5 text-[11.5px] font-medium text-white/55">
                  <span>
                    Zigbee limit:
                    <span class="font-mono-tech text-white/80">
                      {{ (aqaraIntervalMs / 1000).toFixed(1) }} s
                    </span>
                  </span>
                  <input
                    v-model.number="aqaraIntervalMs"
                    type="range"
                    min="1500"
                    max="4000"
                    step="100"
                    class="aether-slider mt-1"
                  />
                </label>
                <label class="flex flex-col gap-1.5 text-[11.5px] font-medium text-white/55">
                  <span>
                    Přechod:
                    <span class="font-mono-tech text-white/80">
                      {{ aqaraTransitionSecs.toFixed(1) }} s
                    </span>
                  </span>
                  <input
                    v-model.number="aqaraTransitionSecs"
                    type="range"
                    min="0.5"
                    max="3.5"
                    step="0.1"
                    class="aether-slider mt-1"
                  />
                </label>
              </div>

              <div class="flex justify-end">
                <button
                  type="button"
                  :disabled="busy"
                  @click="handleTestHa"
                  class="aether-control px-3.5 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-40"
                >
                  Otestovat WebSocket
                </button>
              </div>
            </div>

            <!-- HyperX Alloy Origins Native USB HID (no IP/port needed!) -->
            <div v-else-if="kind === 'hyperx'" key="hyperx" class="flex flex-col gap-3.5">
              <div class="rounded-[4px] bg-[var(--aether-bg)] border border-[var(--aether-rule)] px-4 py-3.5 flex items-center justify-between gap-3">
                <div class="flex items-center gap-3 min-w-0">
                  <div
                    class="w-9 h-9 rounded-xl flex items-center justify-center shrink-0"
                    :class="
                      hyperxDetection?.connected
                        ? 'bg-emerald-400/15 text-emerald-300'
                        : 'bg-white/[0.06] text-white/45'
                    "
                  >
                    <Usb class="w-4 h-4" :stroke-width="1.6" />
                  </div>
                  <div class="min-w-0">
                    <div class="flex items-center gap-2">
                      <span
                        class="w-2 h-2 rounded-full shrink-0"
                        :class="
                          hyperxDetection?.connected
                            ? 'bg-emerald-400 shadow-[0_0_8px_rgba(52,211,153,0.85)]'
                            : 'bg-white/30'
                        "
                      />
                      <span class="text-xs font-semibold text-white/95 truncate">
                        {{
                          hyperxChecking
                            ? "Hledám USB HID zařízení..."
                            : hyperxDetection?.connected
                              ? hyperxDetection.product_name || "HyperX Alloy Origins připojena"
                              : "Klávesnice nenalezena na USB"
                        }}
                      </span>
                    </div>
                    <p class="font-mono-tech text-[10.5px] text-white/45 mt-0.5 truncate">
                      {{
                        hyperxDetection?.connected
                          ? `VID ${formatHexId(hyperxDetection.vendor_id)} · PID ${formatHexId(hyperxDetection.product_id)} · ${hyperxDetection.key_columns} sloupců`
                          : "Připojte HyperX Alloy Origins (HP 0x03F0 / Kingston 0x0951)"
                      }}
                    </p>
                  </div>
                </div>

                <button
                  type="button"
                  :disabled="hyperxChecking"
                  @click="handleDetectHyperX"
                  class="aether-control px-3 py-1.5 text-xs font-medium flex items-center gap-1.5 shrink-0 cursor-pointer disabled:opacity-40"
                >
                  <RefreshCw
                    class="w-3.5 h-3.5"
                    :stroke-width="1.6"
                    :class="hyperxChecking ? 'animate-spin' : ''"
                  />
                  <span>Ověřit USB</span>
                </button>
              </div>

              <div class="grid grid-cols-2 gap-3.5">
                <label class="flex flex-col gap-1.5 text-[11.5px] font-medium text-white/55">
                  <span>
                    Cílové FPS:
                    <span class="font-mono-tech text-white/85">{{ hyperxFps }} FPS</span>
                  </span>
                  <input
                    v-model.number="hyperxFps"
                    type="range"
                    min="20"
                    max="60"
                    step="5"
                    class="aether-slider mt-1"
                  />
                </label>

                <label class="flex flex-col gap-1.5 text-[11.5px] font-medium text-white/55">
                  <span>
                    Šířka zón kláves:
                    <span class="font-mono-tech text-white/85">{{ hyperxColumns }} sloupců</span>
                  </span>
                  <input
                    v-model.number="hyperxColumns"
                    type="range"
                    min="14"
                    max="22"
                    step="1"
                    class="aether-slider mt-1"
                  />
                </label>
              </div>

              <p class="text-[11px] text-white/45 leading-relaxed">
                Po vypnutí synchronizace nebo zavření aplikace LumaFlow okamžitě uvolní USB HID
                handle a vrátí klávesnici původní onboard podsvícení bez konfliktu s HyperX NGENUITY.
              </p>
            </div>

            <!-- Trust GXT 160 Ture Native USB HID (no IP/port needed, rate-limited 1–15 FPS) -->
            <div v-else key="trust_gxt160" class="flex flex-col gap-3.5">
              <div class="rounded-[4px] bg-[var(--aether-bg)] border border-[var(--aether-rule)] px-4 py-3.5 flex items-center justify-between gap-3">
                <div class="flex items-center gap-3 min-w-0">
                  <div
                    class="w-9 h-9 rounded-xl flex items-center justify-center shrink-0"
                    :class="
                      trustDetection?.connected
                        ? 'bg-emerald-400/15 text-emerald-300'
                        : 'bg-white/[0.06] text-white/45'
                    "
                  >
                    <Usb class="w-4 h-4" :stroke-width="1.6" />
                  </div>
                  <div class="min-w-0">
                    <div class="flex items-center gap-2">
                      <span
                        class="w-2 h-2 rounded-full shrink-0"
                        :class="
                          trustDetection?.connected
                            ? 'bg-emerald-400 shadow-[0_0_8px_rgba(52,211,153,0.85)]'
                            : 'bg-white/30'
                        "
                      />
                      <span class="text-xs font-semibold text-white/95 truncate">
                        {{
                          trustChecking
                            ? "Hledám USB HID myš..."
                            : trustDetection?.connected
                              ? trustDetection.product_name || "Trust GXT 160 Ture připojena"
                              : "Myš Trust GXT 160 nenalezena na USB"
                        }}
                      </span>
                    </div>
                    <p class="font-mono-tech text-[10.5px] text-white/45 mt-0.5 truncate">
                      {{
                        trustDetection?.connected
                          ? `VID ${formatHexId(trustDetection.vendor_id)} · PID ${formatHexId(trustDetection.product_id)} · Usage ${formatHexId(trustDetection.usage_page)}`
                          : "Připojte Trust GXT 160 Ture přes USB (vendor HID rozhraní)"
                      }}
                    </p>
                  </div>
                </div>

                <button
                  type="button"
                  :disabled="trustChecking"
                  @click="handleDetectTrustGxt160"
                  class="aether-control px-3 py-1.5 text-xs font-medium flex items-center gap-1.5 shrink-0 cursor-pointer disabled:opacity-40"
                >
                  <RefreshCw
                    class="w-3.5 h-3.5"
                    :stroke-width="1.6"
                    :class="trustChecking ? 'animate-spin' : ''"
                  />
                  <span>Ověřit USB</span>
                </button>
              </div>

              <label class="flex flex-col gap-1.5 text-[11.5px] font-medium text-white/55">
                <span>
                  Maximální obnovovací frekvence (ochrana paměti myši):
                  <span class="font-mono-tech text-white/85">
                    {{ trustFps }} FPS · min. {{ trustMinIntervalMs }} ms
                  </span>
                </span>
                <input
                  v-model.number="trustFps"
                  type="range"
                  min="1"
                  max="15"
                  step="1"
                  class="aether-slider mt-1"
                />
              </label>

              <p class="text-[11px] text-white/45 leading-relaxed">
                Omezeno na bezpečný rozsah 1–15 FPS s delta-checkem (neposílá duplicitní pakety),
                aby nedocházelo k opotřebení interní paměti myši ani k zasekávání kurzoru. Po
                vypnutí synchronizace LumaFlow okamžitě uvolní USB HID handly.
              </p>
            </div>
          </Transition>

          <p
            v-if="feedbackMessage"
            class="text-xs"
            :class="feedbackIsError ? 'text-rose-300/90' : 'text-emerald-300/90'"
          >
            {{ feedbackMessage }}
          </p>

          <!-- Footer -->
          <div class="flex items-center justify-end gap-2.5 pt-3 border-t border-[var(--aether-rule)]">
            <button
              type="button"
              @click="emit('close')"
              class="aether-control px-4 py-2 text-xs font-medium text-[var(--aether-text-secondary)] hover:text-[var(--aether-text-primary)] cursor-pointer"
            >
              {{ t("deviceModal.cancel") }}
            </button>
            <button
              type="button"
              @click="handleSubmit"
              class="bg-[var(--aether-text-primary)] text-[var(--aether-bg)] rounded-[4px] px-5 py-2 text-xs font-semibold hover:opacity-90 transition cursor-pointer"
            >
              {{ editingDevice ? t("deviceModal.save") : t("deviceModal.add") }}
            </button>
          </div>
        </div>
      </div>
    </Transition>
  </Teleport>
</template>
