<script setup lang="ts">
import { computed, ref, watch } from "vue";
import {
  Check,
  ChevronDown,
  Cpu,
  Lightbulb,
  Link2,
  RefreshCw,
  Wifi,
  X,
} from "lucide-vue-next";
import { useDevices } from "../composables/useDevices";
import type {
  DeviceConfig,
  HueEntertainmentArea,
} from "../types/lumaflow";

const props = defineProps<{
  open: boolean;
  editingDevice: DeviceConfig | null;
}>();

const emit = defineEmits<{
  (e: "close"): void;
  (e: "save", device: DeviceConfig): void;
}>();

type DriverKind = "wled" | "hue" | "aqara";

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
    protocol: "Hue Entertainment DTLS",
    icon: Lightbulb,
  },
  {
    id: "aqara",
    title: "Aqara",
    protocol: "Home Assistant WebSocket",
    icon: Wifi,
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

const busy = ref(false);
const feedbackMessage = ref<string | null>(null);
const feedbackIsError = ref(false);
const { pairHueBridge, listHueEntertainmentAreas, testHomeAssistant } = useDevices();

const selectedHueAreaLabel = computed(() => {
  const found = hueAreas.value.find((a) => a.id === hueAreaId.value);
  return found ? `${found.name} (${found.channel_count} ch)` : "Vyberte Entertainment Area";
});

function resetForm(dev: DeviceConfig | null) {
  feedbackMessage.value = null;
  feedbackIsError.value = false;
  hueAreas.value = [];
  hueDropdownOpen.value = false;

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
        : "Aqara Žárovka";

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
        : {
            kind: "aqara" as const,
            ha_url: aqaraHaUrl.value.trim(),
            access_token: aqaraToken.value.trim(),
            entity_id: aqaraEntityId.value.trim(),
            min_interval_ms: Math.max(1500, Number(aqaraIntervalMs.value) || 1800),
            transition_secs: Math.max(0.4, Math.min(5, Number(aqaraTransitionSecs.value) || 1.5)),
          };

  const payload: DeviceConfig = {
    id: id.value,
    name: name.value.trim() || defaultName,
    zone: zone.value.trim() || "Main Room",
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
        class="fixed inset-0 z-50 flex items-center justify-center bg-black/65 backdrop-blur-md p-4 font-ui"
        @click.self="emit('close')"
      >
        <div
          class="modal-sheet glass-popover w-full max-w-xl rounded-[28px] p-7 flex flex-col gap-5 max-h-[90vh] overflow-y-auto glass-scroll"
        >
          <!-- Header -->
          <div class="flex items-center justify-between">
            <div>
              <h2 class="font-display text-lg font-bold text-white tracking-tight">
                {{ editingDevice ? "Upravit světlo" : "Přidat světlo" }}
              </h2>
              <p class="text-xs text-white/45 mt-0.5">
                Zvolte světelnou platformu a síťové připojení
              </p>
            </div>
            <button
              type="button"
              @click="emit('close')"
              class="w-8 h-8 rounded-full glass-control flex items-center justify-center text-white/55 hover:text-white cursor-pointer"
            >
              <X class="w-4 h-4" :stroke-width="1.6" />
            </button>
          </div>

          <!-- Custom Liquid Glass Card Selector for Device Platform -->
          <div class="grid grid-cols-1 sm:grid-cols-3 gap-2.5">
            <button
              v-for="opt in platformOptions"
              :key="opt.id"
              type="button"
              @click="kind = opt.id"
              class="relative rounded-2xl p-3.5 flex flex-col items-start gap-2.5 text-left transition-all duration-200 cursor-pointer"
              :class="
                kind === opt.id
                  ? 'bg-white/14 text-white ring-1 ring-white/30 shadow-lg'
                  : 'bg-white/[0.04] text-white/65 hover:bg-white/[0.08] hover:text-white'
              "
            >
              <div class="w-full flex items-center justify-between">
                <div
                  class="w-8 h-8 rounded-xl flex items-center justify-center transition-colors"
                  :class="kind === opt.id ? 'bg-white text-zinc-950' : 'bg-white/[0.07] text-white/75'"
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
                <span class="text-[13px] font-semibold block leading-snug">{{ opt.title }}</span>
                <span class="font-mono-tech text-[10px] text-white/45 block mt-0.5">
                  {{ opt.protocol }}
                </span>
              </div>
            </button>
          </div>

          <!-- Name & Zone -->
          <div class="grid grid-cols-2 gap-3.5">
            <label class="flex flex-col gap-1.5 text-[11.5px] font-medium text-white/55">
              <span>Název</span>
              <input
                v-model="name"
                type="text"
                placeholder="např. Monitor LED"
                class="glass-input rounded-2xl px-3.5 py-2.5 text-xs text-white"
              />
            </label>
            <label class="flex flex-col gap-1.5 text-[11.5px] font-medium text-white/55">
              <span>Zóna</span>
              <input
                v-model="zone"
                type="text"
                placeholder="např. Pracovna"
                class="glass-input rounded-2xl px-3.5 py-2.5 text-xs text-white"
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
                  class="glass-input rounded-2xl px-3.5 py-2.5 text-xs text-white font-mono-tech"
                />
              </label>
              <label class="flex flex-col gap-1.5 text-[11.5px] font-medium text-white/55">
                <span>DDP Port</span>
                <input
                  v-model.number="wledPort"
                  type="number"
                  class="glass-input rounded-2xl px-3.5 py-2.5 text-xs text-white font-mono-tech"
                />
              </label>
              <label class="flex flex-col gap-1.5 text-[11.5px] font-medium text-white/55">
                <span>Počet LED</span>
                <input
                  v-model.number="wledLedCount"
                  type="number"
                  min="1"
                  max="2000"
                  class="glass-input rounded-2xl px-3.5 py-2.5 text-xs text-white font-mono-tech"
                />
              </label>
              <label class="flex flex-col gap-1.5 text-[11.5px] font-medium text-white/55">
                <span>FPS (10–60)</span>
                <input
                  v-model.number="wledFps"
                  type="number"
                  min="10"
                  max="60"
                  class="glass-input rounded-2xl px-3.5 py-2.5 text-xs text-white font-mono-tech"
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
                    class="glass-input rounded-2xl px-3.5 py-2.5 text-xs text-white font-mono-tech"
                  />
                </label>
                <button
                  type="button"
                  :disabled="busy"
                  @click="handlePairHue"
                  class="bg-white text-zinc-950 rounded-full px-4 py-2.5 text-xs font-semibold flex items-center gap-1.5 disabled:opacity-40 cursor-pointer"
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
                    class="glass-input rounded-2xl px-3.5 py-2.5 text-xs text-white font-mono-tech"
                  />
                </label>
                <label class="flex flex-col gap-1.5 text-[11.5px] font-medium text-white/55">
                  <span>DTLS ClientKey</span>
                  <input
                    v-model="hueClientKey"
                    type="password"
                    class="glass-input rounded-2xl px-3.5 py-2.5 text-xs text-white font-mono-tech"
                  />
                </label>
              </div>

              <div class="flex items-end gap-2.5">
                <div class="flex flex-col gap-1.5 text-[11.5px] font-medium text-white/55 flex-1 relative">
                  <span>Entertainment Area</span>

                  <!-- Custom Liquid Glass Dropdown for Hue Areas -->
                  <div v-if="hueAreas.length > 0" class="relative">
                    <button
                      type="button"
                      @click="hueDropdownOpen = !hueDropdownOpen"
                      class="glass-input w-full rounded-2xl px-3.5 py-2.5 text-xs text-white flex items-center justify-between gap-2 cursor-pointer"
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
                        class="glass-popover absolute left-0 right-0 mt-1.5 rounded-2xl p-1.5 z-50 flex flex-col gap-0.5"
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
                    class="glass-input rounded-2xl px-3.5 py-2.5 text-xs text-white font-mono-tech"
                  />
                </div>

                <button
                  type="button"
                  :disabled="busy || !hueUsername"
                  @click="handleFetchHueAreas"
                  class="glass-control rounded-full px-3.5 py-2.5 text-xs font-medium text-white/80 hover:text-white flex items-center gap-1.5 disabled:opacity-35 cursor-pointer"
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
            <div v-else key="aqara" class="flex flex-col gap-3.5">
              <div class="grid grid-cols-2 gap-3.5">
                <label class="flex flex-col gap-1.5 text-[11.5px] font-medium text-white/55">
                  <span>Home Assistant URL</span>
                  <input
                    v-model="aqaraHaUrl"
                    type="text"
                    placeholder="http://homeassistant.local:8123"
                    class="glass-input rounded-2xl px-3.5 py-2.5 text-xs text-white font-mono-tech"
                  />
                </label>
                <label class="flex flex-col gap-1.5 text-[11.5px] font-medium text-white/55">
                  <span>Entity ID</span>
                  <input
                    v-model="aqaraEntityId"
                    type="text"
                    placeholder="light.aqara_bulb"
                    class="glass-input rounded-2xl px-3.5 py-2.5 text-xs text-white font-mono-tech"
                  />
                </label>
              </div>

              <label class="flex flex-col gap-1.5 text-[11.5px] font-medium text-white/55">
                <span>Long-Lived Access Token</span>
                <input
                  v-model="aqaraToken"
                  type="password"
                  class="glass-input rounded-2xl px-3.5 py-2.5 text-xs text-white font-mono-tech"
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
                    class="apple-slider mt-1"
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
                    class="apple-slider mt-1"
                  />
                </label>
              </div>

              <div class="flex justify-end">
                <button
                  type="button"
                  :disabled="busy"
                  @click="handleTestHa"
                  class="glass-control rounded-full px-4 py-1.5 text-xs font-medium text-white/80 hover:text-white cursor-pointer disabled:opacity-40"
                >
                  Otestovat WebSocket
                </button>
              </div>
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
          <div class="flex items-center justify-end gap-2.5 pt-2 border-t border-white/[0.07]">
            <button
              type="button"
              @click="emit('close')"
              class="glass-control rounded-full px-4 py-2 text-xs font-medium text-white/70 hover:text-white cursor-pointer"
            >
              Zrušit
            </button>
            <button
              type="button"
              @click="handleSubmit"
              class="bg-white text-zinc-950 rounded-full px-5 py-2 text-xs font-semibold hover:opacity-90 active:scale-95 transition cursor-pointer"
            >
              {{ editingDevice ? "Uložit změny" : "Přidat světlo" }}
            </button>
          </div>
        </div>
      </div>
    </Transition>
  </Teleport>
</template>
