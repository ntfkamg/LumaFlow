<script setup lang="ts">
import { computed } from "vue";
import {
  Disc3,
  Pause,
  Play,
  SkipBack,
  SkipForward,
  ChevronRight,
  Clock,
} from "lucide-vue-next";
import {
  moodLabel,
  rgbToCss,
  songPhaseLabel,
  type AiModelStatus,
  type MediaState,
  type MoodState,
  type ReccoBeatsStatus,
  type RgbColor,
} from "../types/lumaflow";

const props = defineProps<{
  media: MediaState;
  mood: MoodState;
  aiModelStatus: AiModelStatus;
  reccobeatsStatus: ReccoBeatsStatus;
  accentColor: RgbColor;
}>();

const emit = defineEmits<{
  (e: "media-action", action: "play_pause" | "next" | "previous"): void;
  (e: "pick-swatch", color: RgbColor): void;
  (e: "open-ai-modal"): void;
}>();

const trackKey = computed(() => `${props.media.title}|${props.media.artist}`);

const swatches = computed(() => {
  const src =
    props.media.dominant_palette.length > 0
      ? props.media.dominant_palette
      : props.mood.palette;
  return src.slice(0, 5);
});

const aiLabel = computed(() => {
  if (props.aiModelStatus.state === "downloading") {
    return `Stahování ${Math.round(props.aiModelStatus.progress_percent)}%`;
  }
  if (props.mood.engine_source === "reccobeats") {
    return props.reccobeatsStatus.state === "cached"
      ? "ReccoBeats API (cached)"
      : "ReccoBeats API";
  }
  return props.mood.engine_source === "onnx" ? "ONNX AI" : "Heuristic AI";
});

const reccoLimitWarning = computed<string | null>(() => {
  const st = props.reccobeatsStatus;
  if (st.state === "rate_limited") {
    return (
      st.message ||
      `ReccoBeats API: paused to prevent overload (too many skips) — using local AI fallback (retry in ${st.retry_after_secs}s).`
    );
  }
  if (st.state === "cooldown_429") {
    return (
      st.message ||
      `ReccoBeats API: rate limit reached (429) — using local AI fallback (retry in ${st.retry_after_secs}s).`
    );
  }
  return null;
});

const reccoSourceNote = computed<string | null>(() => {
  if (reccoLimitWarning.value || props.mood.is_override) return null;
  if (props.mood.engine_source === "reccobeats") {
    return props.reccobeatsStatus.state === "cached"
      ? "Mood source: ReccoBeats API (cached)"
      : "Mood source: ReccoBeats API";
  }
  return null;
});
</script>

<template>
  <section class="party-stagger-item glass-panel rounded-[20px] p-6 sm:p-7 flex flex-col justify-between gap-6">
    <!-- Top Editorial Hero: Large Framed Album Art + Track Typography & Clean Transport -->
    <div class="flex items-center gap-5">
      <div class="relative shrink-0 w-[152px] h-[152px]">
        <!-- Subtle soft ambient halo strictly behind cover -->
        <div
          class="absolute inset-2 rounded-2xl blur-2xl opacity-45 pointer-events-none transition-[background] duration-1000"
          :style="{ backgroundColor: rgbToCss(accentColor) }"
        />
        <Transition name="track-morph" mode="out-in">
          <div
            :key="trackKey"
            class="relative w-full h-full rounded-[14px] overflow-hidden bg-white/[0.04] ring-1 ring-white/10 shadow-[0_18px_36px_rgba(0,0,0,0.52)] flex items-center justify-center"
          >
            <img
              v-if="media.thumbnail_data_url"
              :src="media.thumbnail_data_url"
              alt="Album Cover"
              class="w-full h-full object-cover"
            />
            <Disc3
              v-else
              class="w-10 h-10 text-white/22"
              :stroke-width="1.4"
              :class="media.is_playing ? 'animate-spin' : ''"
            />
          </div>
        </Transition>
      </div>

      <div class="min-w-0 flex-1 flex flex-col justify-between h-[152px] py-1">
        <Transition name="track-morph" mode="out-in">
          <div :key="trackKey" class="min-w-0">
            <span class="font-ui text-[10.5px] font-medium uppercase tracking-[0.14em] text-white/35">
              {{ media.has_session ? (media.is_playing ? "Now Playing" : "Paused") : "SMTC Ready" }}
            </span>
            <h2
              class="font-display text-[20px] font-bold text-white/95 tracking-tight truncate leading-tight mt-1.5"
              :title="media.title"
            >
              {{ media.title || "Nic nehraje" }}
            </h2>
            <p class="font-ui text-[13px] text-white/55 truncate mt-1" :title="media.artist">
              {{ media.artist || "Čekám na Spotify nebo systémové audio" }}
            </p>
            <p
              v-if="media.album"
              class="font-ui text-[11px] text-white/32 truncate mt-0.5"
              :title="media.album"
            >
              {{ media.album }}
            </p>
          </div>
        </Transition>

        <!-- Clean Apple Music Monochrome Transport Controls -->
        <div class="flex items-center gap-2.5">
          <button
            type="button"
            :disabled="!media.has_session"
            @click="emit('media-action', 'previous')"
            class="w-9 h-9 rounded-full flex items-center justify-center text-white/60 hover:text-white hover:bg-white/10 disabled:opacity-25 transition cursor-pointer"
            title="Předchozí skladba"
          >
            <SkipBack class="w-4 h-4" :stroke-width="1.6" />
          </button>
          <button
            type="button"
            :disabled="!media.has_session"
            @click="emit('media-action', 'play_pause')"
            class="w-11 h-11 rounded-full bg-white text-zinc-950 flex items-center justify-center hover:scale-105 active:scale-95 disabled:opacity-30 transition cursor-pointer shadow-md"
            title="Přehrát / Pozastavit"
          >
            <Pause v-if="media.is_playing" class="w-4 h-4 fill-current" :stroke-width="1.6" />
            <Play v-else class="w-4 h-4 ml-0.5 fill-current" :stroke-width="1.6" />
          </button>
          <button
            type="button"
            :disabled="!media.has_session"
            @click="emit('media-action', 'next')"
            class="w-9 h-9 rounded-full flex items-center justify-center text-white/60 hover:text-white hover:bg-white/10 disabled:opacity-25 transition cursor-pointer"
            title="Další skladba"
          >
            <SkipForward class="w-4 h-4" :stroke-width="1.6" />
          </button>
        </div>
      </div>
    </div>

    <!-- Bottom: Minimal Palette Dots + Editorial Prominent Active Mood & AI Trigger -->
    <div class="flex flex-col gap-3.5">
      <div class="flex items-center justify-between">
        <span class="font-ui text-[11px] font-medium uppercase tracking-widest text-white/35">
          Paleta alba
        </span>
        <div class="flex items-center gap-2.5">
          <button
            v-for="(color, idx) in swatches"
            :key="idx"
            type="button"
            @click="emit('pick-swatch', color)"
            class="w-4 h-4 rounded-full transition-transform duration-200 hover:scale-125 active:scale-95 cursor-pointer"
            :style="{
              backgroundColor: rgbToCss(color),
              boxShadow: `0 0 10px ${rgbToCss(color, 0.45)}`,
            }"
            title="Použít jako statickou barvu"
          />
        </div>
      </div>

      <!-- Clickable Editorial Mood Display + AI Status Row -->
      <button
        type="button"
        @click="emit('open-ai-modal')"
        class="group w-full rounded-xl px-4 py-3 glass-control flex items-center justify-between gap-3 text-left cursor-pointer"
        title="Spravovat lokální AI model (.onnx)"
      >
        <div class="flex items-center gap-2.5 min-w-0">
          <span
            class="w-2 h-2 rounded-full shrink-0 transition-colors duration-700"
            :style="{
              backgroundColor: rgbToCss(accentColor),
              boxShadow: `0 0 8px ${rgbToCss(accentColor, 0.65)}`,
            }"
          />
          <span class="font-display text-[15px] font-bold text-white/95 truncate tracking-tight">
            {{ moodLabel(mood.mood) }}
          </span>
          <span class="text-white/20">·</span>
          <span class="font-ui text-[11.5px] font-medium text-white/50 truncate">
            {{ aiLabel }}
          </span>
        </div>

        <div class="flex items-center gap-2 shrink-0 text-[11px] font-mono-tech">
          <span
            class="px-2 py-0.5 rounded-full text-[9.5px] font-medium tracking-wider transition-colors duration-300"
            :class="
              mood.song_phase === 'drop'
                ? 'bg-white/18 text-white'
                : mood.song_phase === 'build_up'
                  ? 'bg-white/10 text-white/85'
                  : 'bg-white/[0.05] text-white/50'
            "
            title="Aktuální fáze skladby rozpoznaná AI Light Directorem"
          >
            {{ songPhaseLabel(mood.song_phase) }}
          </span>
          <span class="text-white/50">
            {{ mood.estimated_bpm > 0 ? `${Math.round(mood.estimated_bpm)} BPM` : "—" }}
          </span>
          <ChevronRight
            class="w-4 h-4 text-white/35 group-hover:text-white/85 group-hover:translate-x-0.5 transition"
            :stroke-width="1.6"
          />
        </div>
      </button>

      <!-- Transparent ReccoBeats API Fair-Use / Source Notice -->
      <Transition name="mode-fade" mode="out-in">
        <div
          v-if="reccoLimitWarning"
          key="recco-warn"
          class="rounded-xl bg-amber-500/10 border border-amber-400/20 px-3 py-1.5 flex items-center gap-2 text-[10.5px] font-ui text-amber-200/90 leading-snug"
        >
          <Clock class="w-3.5 h-3.5 text-amber-300/85 shrink-0" :stroke-width="1.6" />
          <span class="truncate" :title="reccoLimitWarning">{{ reccoLimitWarning }}</span>
        </div>
        <div
          v-else-if="reccoSourceNote"
          key="recco-ok"
          class="px-1 text-[10.5px] font-ui text-white/40 truncate"
        >
          {{ reccoSourceNote }}
        </div>
      </Transition>
    </div>
  </section>
</template>
