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
  rgbToCss,
  songPhaseLabel,
  type AiModelStatus,
  type MediaState,
  type MoodState,
  type ReccoBeatsStatus,
  type RgbColor,
} from "../types/lumaflow";
import { useI18n } from "../i18n/useI18n";

const { t, tMood } = useI18n();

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
  (e: "open-profiles-modal"): void;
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
    return t("np.downloading", { pct: Math.round(props.aiModelStatus.progress_percent) });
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

const profileModeMeta = computed(() => {
  const mode = props.mood.profile_mode ?? "live";
  if (mode === "profile") {
    return {
      label: "PROFILE",
      title: t("np.profileTitle"),
      kind: "profile" as const,
    };
  }
  if (mode === "learning") {
    return {
      label: "LEARNING",
      title: t("np.learningTitle"),
      kind: "learning" as const,
    };
  }
  return {
    label: "LIVE",
    title: t("np.liveTitle"),
    kind: "live" as const,
  };
});
</script>

<template>
  <!-- Open Aether Editorial Now Playing Column (zero nested blur boxes, strong typographic hierarchy) -->
  <section class="party-stagger-item flex flex-col justify-between gap-5 py-0.5">
    <!-- Top Gallery Hero: Sharp Framed Album Cover + Large Print Track Typography -->
    <div class="flex items-start gap-5">
      <div class="relative shrink-0 w-[144px] h-[144px]">
        <Transition name="track-morph" mode="out-in">
          <div
            :key="trackKey"
            class="w-full h-full rounded-[4px] overflow-hidden bg-[var(--aether-surface-1)] border border-[var(--aether-rule-strong)] flex items-center justify-center"
          >
            <img
              v-if="media.thumbnail_data_url"
              :src="media.thumbnail_data_url"
              alt="Album Cover"
              class="w-full h-full object-cover"
            />
            <Disc3
              v-else
              class="w-9 h-9 text-[var(--aether-text-muted)]"
              :stroke-width="1.4"
            />
          </div>
        </Transition>
      </div>

      <div class="min-w-0 flex-1 flex flex-col justify-between h-[144px]">
        <Transition name="track-morph" mode="out-in">
          <div :key="trackKey" class="min-w-0">
            <div class="flex items-center gap-2">
              <span
                class="w-1.5 h-1.5 rounded-full shrink-0"
                :style="{ backgroundColor: media.is_playing ? 'var(--aether-accent)' : 'var(--aether-text-muted)' }"
              />
              <span class="aether-kicker">
                {{ media.has_session ? (media.is_playing ? t("np.nowPlaying") : t("np.paused")) : t("np.smtcReady") }}
              </span>
            </div>
            <h2
              class="aether-headline text-[22px] font-bold truncate mt-2"
              :title="media.title"
            >
              {{ media.title || t("np.nothingPlaying") }}
            </h2>
            <p class="font-ui text-[13px] text-[var(--aether-text-secondary)] truncate mt-1.5" :title="media.artist">
              {{ media.artist || t("np.waitingAudio") }}
            </p>
            <p
              v-if="media.album"
              class="font-ui text-[11px] text-[var(--aether-text-muted)] truncate mt-0.5"
              :title="media.album"
            >
              {{ media.album }}
            </p>
          </div>
        </Transition>

        <!-- Minimalist Editorial Transport Controls -->
        <div class="flex items-center gap-2">
          <button
            type="button"
            :disabled="!media.has_session"
            @click="emit('media-action', 'previous')"
            class="w-8 h-8 rounded-[4px] aether-control flex items-center justify-center text-[var(--aether-text-secondary)] hover:text-[var(--aether-text-primary)] disabled:opacity-25 cursor-pointer"
            :title="t('np.prevTrack')"
          >
            <SkipBack class="w-3.5 h-3.5" :stroke-width="1.5" />
          </button>
          <button
            type="button"
            :disabled="!media.has_session"
            @click="emit('media-action', 'play_pause')"
            class="w-10 h-8 rounded-[4px] bg-[var(--aether-text-primary)] text-[var(--aether-bg)] flex items-center justify-center hover:opacity-90 active:translate-y-[0.5px] disabled:opacity-30 transition cursor-pointer"
            :title="t('np.playPause')"
          >
            <Pause v-if="media.is_playing" class="w-3.5 h-3.5 fill-current" :stroke-width="1.5" />
            <Play v-else class="w-3.5 h-3.5 ml-0.5 fill-current" :stroke-width="1.5" />
          </button>
          <button
            type="button"
            :disabled="!media.has_session"
            @click="emit('media-action', 'next')"
            class="w-8 h-8 rounded-[4px] aether-control flex items-center justify-center text-[var(--aether-text-secondary)] hover:text-[var(--aether-text-primary)] disabled:opacity-25 cursor-pointer"
            :title="t('np.nextTrack')"
          >
            <SkipForward class="w-3.5 h-3.5" :stroke-width="1.5" />
          </button>
        </div>
      </div>
    </div>

    <!-- Bottom: Hairline Curated Palette Bar + Editorial Mood / Phase Readout -->
    <div class="flex flex-col gap-3 pt-4 border-t border-[var(--aether-rule)]">
      <div class="flex items-center justify-between gap-3">
        <span class="aether-kicker">{{ t("np.palette") }}</span>
        <div class="flex items-center gap-1.5">
          <button
            v-for="(color, idx) in swatches"
            :key="idx"
            type="button"
            @click="emit('pick-swatch', color)"
            class="w-6 h-2.5 rounded-[2px] border border-white/10 transition-transform duration-150 hover:-translate-y-0.5 cursor-pointer"
            :style="{ backgroundColor: rgbToCss(color) }"
            :title="t('np.useAsStatic')"
          />
        </div>
      </div>

      <!-- Clickable Editorial Mood & Phase Plate (left accent rule) -->
      <button
        type="button"
        @click="emit('open-ai-modal')"
        class="group w-full rounded-[4px] bg-[var(--aether-surface-1)] hover:bg-[var(--aether-surface-2)] border border-[var(--aether-rule)] hover:border-[var(--aether-rule-strong)] pl-3.5 pr-3 py-3 flex items-center justify-between gap-3 text-left transition-colors cursor-pointer relative overflow-hidden"
        :title="t('np.manageAi')"
      >
        <span
          class="absolute left-0 top-0 bottom-0 w-[2px]"
          :style="{ backgroundColor: 'var(--aether-accent)' }"
        />

        <div class="min-w-0 flex flex-col gap-0.5">
          <div class="flex items-center gap-2 min-w-0">
            <span class="aether-headline text-[16px] font-bold truncate">
              {{ tMood(mood.mood) }}
            </span>
            <span
              class="font-mono-tech text-[10px] tracking-[0.12em] px-1.5 py-0.5 rounded-[2px] border"
              :style="
                mood.song_phase === 'drop'
                  ? {
                      borderColor: 'var(--aether-accent-rule)',
                      backgroundColor: 'var(--aether-accent-soft)',
                      color: 'var(--aether-text-primary)',
                    }
                  : {
                      borderColor: 'var(--aether-rule)',
                      color: 'var(--aether-text-secondary)',
                    }
              "
              title="Aktuální fáze skladby rozpoznaná AI Light Directorem"
            >
              {{ songPhaseLabel(mood.song_phase) }}
            </span>

            <span
              role="button"
              tabindex="0"
              @click.stop="emit('open-profiles-modal')"
              @keydown.enter.stop="emit('open-profiles-modal')"
              class="font-mono-tech text-[9.5px] tracking-[0.12em] px-1.5 py-0.5 rounded-[2px] border transition-colors cursor-pointer"
              :class="
                profileModeMeta.kind === 'learning'
                  ? 'border-amber-400/35 bg-amber-500/10 text-amber-200/90'
                  : profileModeMeta.kind === 'profile'
                    ? 'text-[var(--aether-text-primary)]'
                    : 'border-[var(--aether-rule)] text-[var(--aether-text-muted)] hover:text-[var(--aether-text-secondary)]'
              "
              :style="
                profileModeMeta.kind === 'profile'
                  ? {
                      borderColor: 'var(--aether-accent-rule)',
                      backgroundColor: 'var(--aether-accent-soft)',
                    }
                  : undefined
              "
              :title="profileModeMeta.title"
            >
              {{ profileModeMeta.label }}
            </span>
          </div>
          <span class="font-ui text-[11px] text-[var(--aether-text-muted)] truncate">
            {{ aiLabel }}
          </span>
        </div>

        <div class="flex items-center gap-2.5 shrink-0 font-mono-tech">
          <span class="text-[11.5px] text-[var(--aether-text-secondary)]">
            {{ mood.estimated_bpm > 0 ? `${Math.round(mood.estimated_bpm)} BPM` : "— BPM" }}
          </span>
          <ChevronRight
            class="w-4 h-4 text-[var(--aether-text-muted)] group-hover:text-[var(--aether-text-primary)] group-hover:translate-x-0.5 transition"
            :stroke-width="1.5"
          />
        </div>
      </button>

      <!-- Transparent ReccoBeats API Fair-Use / Source Notice -->
      <Transition name="mode-fade" mode="out-in">
        <div
          v-if="reccoLimitWarning"
          key="recco-warn"
          class="rounded-[4px] bg-amber-500/10 border border-amber-400/25 px-3 py-1.5 flex items-center gap-2 text-[10.5px] font-ui text-amber-200/90 leading-snug"
        >
          <Clock class="w-3.5 h-3.5 text-amber-300/85 shrink-0" :stroke-width="1.5" />
          <span class="truncate" :title="reccoLimitWarning">{{ reccoLimitWarning }}</span>
        </div>
        <div
          v-else-if="reccoSourceNote"
          key="recco-ok"
          class="aether-kicker text-[9.5px] truncate"
        >
          {{ reccoSourceNote }}
        </div>
      </Transition>
    </div>
  </section>
</template>
