<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { Check, ChevronDown, Palette, Waves, Zap } from "lucide-vue-next";
import { EFFECT_OPTIONS, effectLabel, type EffectStyle, type MoodKind } from "../types/lumaflow";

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

const currentLabel = computed(() => effectLabel(props.modelValue));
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
      class="glass-control rounded-full px-4 py-2 flex items-center gap-2.5 text-[12.5px] font-medium text-white/92 cursor-pointer"
      title="Zvolit styl světelného efektu, zámek palety a zhasínání segmentů"
    >
      <Waves class="w-3.5 h-3.5 text-white/55 shrink-0" :stroke-width="1.6" />
      <span class="whitespace-nowrap">{{ currentLabel }}</span>

      <!-- Subtle active state micro-icons -->
      <span
        v-if="paletteOnly || blackoutEffective"
        class="flex items-center gap-1.5 pl-2 border-l border-white/10 text-white/60"
      >
        <Palette
          v-if="paletteOnly"
          class="w-3.5 h-3.5"
          :stroke-width="1.6"
          title="Jen z palety obalu alba"
        />
        <Zap
          v-if="blackoutEffective"
          class="w-3.5 h-3.5"
          :stroke-width="1.6"
          title="Dynamický kontrast a zhasínání zón"
        />
      </span>

      <ChevronDown
        class="w-3.5 h-3.5 text-white/45 transition-transform duration-200"
        :stroke-width="1.6"
        :class="open ? 'rotate-180' : ''"
      />
    </button>

    <Transition name="popover-fade">
      <div
        v-if="open"
        class="glass-popover absolute left-1/2 -translate-x-1/2 mt-2.5 w-84 rounded-[20px] p-2 z-40"
      >
        <div class="px-3 pt-1 pb-2 text-[10.5px] font-medium uppercase tracking-widest text-white/35">
          Styl efektu
        </div>

        <div class="max-h-64 overflow-y-auto glass-scroll flex flex-col gap-0.5">
          <button
            v-for="opt in EFFECT_OPTIONS"
            :key="opt.id"
            type="button"
            @click="selectEffect(opt.id)"
            class="w-full rounded-xl px-3 py-2 flex items-center justify-between gap-3 text-left transition-colors cursor-pointer"
            :class="
              modelValue === opt.id
                ? 'bg-white/12 text-white'
                : 'text-white/75 hover:bg-white/[0.06] hover:text-white'
            "
          >
            <div class="min-w-0">
              <span class="text-[12.5px] font-medium block truncate">{{ opt.label }}</span>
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

        <!-- Minimalist Toggles: Palette Lock & Optical Segment Blackout -->
        <div class="mt-2 pt-2 border-t border-white/[0.07] flex flex-col gap-0.5">
          <button
            type="button"
            role="switch"
            :aria-checked="paletteOnly"
            @click="emit('update:paletteOnly', !paletteOnly)"
            class="w-full rounded-2xl px-3 py-2.5 flex items-center justify-between gap-3 text-left hover:bg-white/[0.06] transition-colors cursor-pointer"
          >
            <div class="flex items-center gap-2.5 min-w-0">
              <Palette class="w-4 h-4 text-white/60 shrink-0" :stroke-width="1.6" />
              <div class="min-w-0">
                <span class="text-[12.5px] font-medium text-white/90 block">Jen z palety</span>
                <span class="text-[11px] text-white/40 block truncate">
                  Pouze barvy obalu alba, bez duhy
                </span>
              </div>
            </div>
            <span
              class="w-9 h-5 rounded-full p-0.5 transition-colors duration-200 flex items-center shrink-0"
              :class="paletteOnly ? 'bg-white' : 'bg-white/15'"
            >
              <span
                class="w-4 h-4 rounded-full transition-transform duration-200"
                :class="paletteOnly ? 'translate-x-4 bg-zinc-950' : 'translate-x-0 bg-white/75'"
              />
            </span>
          </button>

          <button
            type="button"
            role="switch"
            :aria-checked="blackoutEffective"
            :disabled="isFocusMood"
            @click="emit('update:beatBlackout', !beatBlackout)"
            class="w-full rounded-2xl px-3 py-2.5 flex items-center justify-between gap-3 text-left hover:bg-white/[0.06] disabled:opacity-45 transition-colors cursor-pointer"
          >
            <div class="flex items-center gap-2.5 min-w-0">
              <Zap class="w-4 h-4 text-white/60 shrink-0" :stroke-width="1.6" />
              <div class="min-w-0">
                <div class="flex items-center gap-1.5">
                  <span class="text-[12.5px] font-medium text-white/90">Zhasínat segmenty</span>
                  <span
                    v-if="autoBlackoutMood && !beatBlackout"
                    class="font-mono-tech text-[10px] text-white/45"
                  >
                    Auto
                  </span>
                  <span
                    v-else-if="isFocusMood"
                    class="text-[10px] text-white/40"
                  >
                    (vypnuto ve Focus)
                  </span>
                </div>
                <span class="text-[11px] text-white/40 block truncate">
                  Optický kontrast & tmavá údolí do beatu
                </span>
              </div>
            </div>
            <span
              class="w-9 h-5 rounded-full p-0.5 transition-colors duration-200 flex items-center shrink-0"
              :class="blackoutEffective ? 'bg-white' : 'bg-white/15'"
            >
              <span
                class="w-4 h-4 rounded-full transition-transform duration-200"
                :class="
                  blackoutEffective ? 'translate-x-4 bg-zinc-950' : 'translate-x-0 bg-white/75'
                "
              />
            </span>
          </button>
        </div>
      </div>
    </Transition>
  </div>
</template>
