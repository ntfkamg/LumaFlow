<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { useI18n } from "../i18n/useI18n";
import type { AppConfig, AppSnapshot, ZeroHourPreset, ZeroHourStatus } from "../types/lumaflow";

const { t, initLocale } = useI18n();

const props = defineProps<{
  initialStatus?: ZeroHourStatus;
}>();

const canvasRef = ref<HTMLCanvasElement | null>(null);

const status = ref<ZeroHourStatus>(
  props.initialStatus
    ? { ...props.initialStatus }
    : {
        state: "idle",
        enabled: false,
        is_test: false,
        overlay_active: false,
        target_timestamp_ms: 0,
        now_ms: 0,
        seconds_remaining: 0,
        countdown_seconds: 10,
        show_duration_seconds: 60,
        show_elapsed_secs: 0,
        countdown_color: [255, 196, 92],
        countdown_peak_color: [255, 255, 255],
        preset: "new_year_fireworks",
      }
);

// Monotonic wall-clock offset synced from backend `now_ms`
let hostOffsetMs =
  props.initialStatus && props.initialStatus.now_ms > 0
    ? props.initialStatus.now_ms - performance.now()
    : 0;

function stopLoop() {
  if (rafId !== 0) {
    cancelAnimationFrame(rafId);
    rafId = 0;
  }
  lastFrameTs = 0;
  particles = [];
  cascadePieces = [];
  lastFireworkSpawn = -10;
  isShowPhase.value = false;
  pulseAmount.value = 0;
}

function ensureLoopState() {
  if (status.value.overlay_active) {
    if (rafId === 0) {
      resizeCanvas();
      lastFrameTs = 0;
      rafId = requestAnimationFrame(loop);
    }
  } else {
    stopLoop();
  }
}

function syncHostClock(st: ZeroHourStatus) {
  status.value = st;
  if (st.now_ms > 0) {
    hostOffsetMs = st.now_ms - performance.now();
  }
  ensureLoopState();
}

watch(
  () => props.initialStatus,
  (next) => {
    if (next) {
      syncHostClock(next);
    }
  }
);

function estimatedHostNowMs(): number {
  if (hostOffsetMs !== 0) {
    return performance.now() + hostOffsetMs;
  }
  return Date.now();
}

// High-frequency visual state updated via rAF (minimal reactive writes only when needed)
const displayCounter = ref("10");
const isShowPhase = ref(false);
const pulseAmount = ref(0);
const activeAccentCss = ref("rgb(255, 196, 92)");

function rgbArrToCss(rgb: [number, number, number], alpha = 1): string {
  return alpha >= 1
    ? `rgb(${rgb[0]}, ${rgb[1]}, ${rgb[2]})`
    : `rgba(${rgb[0]}, ${rgb[1]}, ${rgb[2]}, ${alpha})`;
}

function lerpRgb(
  a: [number, number, number],
  b: [number, number, number],
  u: number
): [number, number, number] {
  const t0 = Math.max(0, Math.min(1, u));
  return [
    Math.round(a[0] + (b[0] - a[0]) * t0),
    Math.round(a[1] + (b[1] - a[1]) * t0),
    Math.round(a[2] + (b[2] - a[2]) * t0),
  ];
}

function formatCountdown(secs: number): string {
  const s = Math.max(0, Math.floor(secs));
  if (s >= 60) {
    const mins = Math.floor(s / 60);
    const rem = s % 60;
    return `${String(mins).padStart(2, "0")}:${String(rem).padStart(2, "0")}`;
  }
  return String(s);
}

// Editorial geometric canvas engine (DPR <= 1.5, ZERO shadowBlur!)
interface SquareParticle {
  x: number;
  y: number;
  vx: number;
  vy: number;
  size: number;
  color: string;
  life: number;
  maxLife: number;
}

interface CascadePiece {
  x: number;
  y: number;
  vy: number;
  w: number;
  h: number;
  color: string;
  alpha: number;
}

const FIREWORK_COLORS = [
  "#ffd750",
  "#ff2d82",
  "#00ebff",
  "#ff691e",
  "#a555ff",
  "#32ff9b",
  "#f4f3ef",
];

const GOLD_COLORS = ["#f4f3ef", "#fff0c2", "#ffcf6b", "#e89b2d", "#c87d1c"];

let particles: SquareParticle[] = [];
let cascadePieces: CascadePiece[] = [];
let lastFireworkSpawn = -10;
let lastFrameTs = 0;
let rafId = 0;

function spawnFireworkBurst(w: number, h: number) {
  const cx = w * (0.14 + Math.random() * 0.72);
  const cy = h * (0.14 + Math.random() * 0.56);
  const color = FIREWORK_COLORS[Math.floor(Math.random() * FIREWORK_COLORS.length)];
  const accent = "#f4f3ef";
  const count = 42 + Math.floor(Math.random() * 24);

  for (let i = 0; i < count; i++) {
    const angle = (i / count) * Math.PI * 2 + (Math.random() - 0.5) * 0.14;
    const ring = i % 3 === 0 ? 0.55 : 1.0;
    const speed = (140 + Math.random() * 280) * ring;
    particles.push({
      x: cx,
      y: cy,
      vx: Math.cos(angle) * speed,
      vy: Math.sin(angle) * speed,
      size: 3 + Math.floor(Math.random() * 6), // crisp 3–8 px squares
      color: i % 5 === 0 ? accent : color,
      life: 0,
      maxLife: 0.95 + Math.random() * 0.85,
    });
  }
}

function ensureCascadePieces(w: number, h: number) {
  const target = 95;
  while (cascadePieces.length < target) {
    const isLine = Math.random() > 0.55;
    cascadePieces.push({
      x: Math.random() * w,
      y: Math.random() * h - h,
      vy: 90 + Math.random() * 210,
      w: isLine ? 1.5 : 3 + Math.floor(Math.random() * 6),
      h: isLine ? 22 + Math.random() * 44 : 3 + Math.floor(Math.random() * 6),
      color: GOLD_COLORS[Math.floor(Math.random() * GOLD_COLORS.length)],
      alpha: 0.35 + Math.random() * 0.65,
    });
  }
}

function renderShowCanvas(
  ctx: CanvasRenderingContext2D,
  w: number,
  h: number,
  dt: number,
  preset: ZeroHourPreset,
  elapsed: number,
  duration: number
) {
  const progress = Math.max(0, Math.min(1, elapsed / Math.max(1, duration)));

  // Clean matte editorial base (#08090c)
  ctx.fillStyle = "#08090c";
  ctx.fillRect(0, 0, w, h);

  if (preset === "new_year_fireworks") {
    // Opening white editorial flash at 00:00
    if (elapsed < 0.42) {
      const a = Math.max(0, 1 - elapsed / 0.42) * 0.88;
      ctx.fillStyle = `rgba(244, 243, 239, ${a.toFixed(3)})`;
      ctx.fillRect(0, 0, w, h);
    }

    // Spawn geometric square bursts at crisp intervals
    if (elapsed - lastFireworkSpawn >= 0.48 && progress < 0.94) {
      lastFireworkSpawn = elapsed;
      spawnFireworkBurst(w, h);
      if (elapsed < 2.2) {
        spawnFireworkBurst(w, h);
      }
    }

    const nextParticles: SquareParticle[] = [];
    for (let i = 0; i < particles.length; i++) {
      const p = particles[i];
      p.life += dt;
      if (p.life >= p.maxLife) continue;

      p.vx *= Math.pow(0.24, dt);
      p.vy = p.vy * Math.pow(0.28, dt) + 95 * dt;
      p.x += p.vx * dt;
      p.y += p.vy * dt;

      const tNorm = p.life / p.maxLife;
      const alpha = Math.pow(1 - tNorm, 1.5);
      ctx.globalAlpha = alpha;
      ctx.fillStyle = p.color;
      const s = Math.max(2, p.size * (1 - tNorm * 0.35));
      ctx.fillRect(Math.round(p.x - s * 0.5), Math.round(p.y - s * 0.5), s, s);
      nextParticles.push(p);
    }
    ctx.globalAlpha = 1;
    particles = nextParticles;
  } else if (preset === "epic_burst") {
    const cx = w * 0.5;
    const cy = h * 0.5;
    const maxR = Math.hypot(cx, cy);
    const initialFlash = Math.exp(-elapsed * 2.6);

    if (initialFlash > 0.01) {
      ctx.fillStyle = `rgba(244, 243, 239, ${(initialFlash * 0.85).toFixed(3)})`;
      ctx.fillRect(0, 0, w, h);
    }

    // Expanding geometric square & circular shockwave rings from center
    const decay = Math.pow(1 - progress, 0.75);
    const colors = ["#ffdc78", "#ff642d", "#c341e1", "#38a5ff"];
    for (let ring = 0; ring < 5; ring++) {
      const cycle = ((elapsed * 0.42 + ring * 0.2) % 1.0);
      const radius = cycle * maxR * 1.05;
      const alpha = (1 - cycle) * decay * 0.75;
      if (alpha <= 0.01) continue;

      ctx.strokeStyle = colors[ring % colors.length];
      ctx.globalAlpha = alpha;
      ctx.lineWidth = ring === 0 ? 2.5 : 1.25;

      // Concentric crisp square frame + precision circle
      ctx.strokeRect(cx - radius, cy - radius, radius * 2, radius * 2);
      ctx.beginPath();
      ctx.arc(cx, cy, radius * 0.78, 0, Math.PI * 2);
      ctx.stroke();
    }

    // Precision editorial radial ticks
    ctx.strokeStyle = "#f4f3ef";
    ctx.globalAlpha = decay * 0.16;
    ctx.lineWidth = 1;
    const rays = 16;
    const inner = 70 + ((elapsed * 120) % 240);
    for (let i = 0; i < rays; i++) {
      const a = (i / rays) * Math.PI * 2 + elapsed * 0.12;
      ctx.beginPath();
      ctx.moveTo(cx + Math.cos(a) * inner, cy + Math.sin(a) * inner);
      ctx.lineTo(cx + Math.cos(a) * (inner + 120), cy + Math.sin(a) * (inner + 120));
      ctx.stroke();
    }
    ctx.globalAlpha = 1;
  } else if (preset === "golden_cascade") {
    ensureCascadePieces(w, h);
    const fadeOut = progress > 0.92 ? (1 - progress) / 0.08 : 1;

    // Subtle vertical editorial hairline grid
    ctx.strokeStyle = "rgba(255, 207, 107, 0.05)";
    ctx.lineWidth = 1;
    const cols = 12;
    for (let c = 1; c < cols; c++) {
      const gx = Math.round((w / cols) * c) + 0.5;
      ctx.beginPath();
      ctx.moveTo(gx, 0);
      ctx.lineTo(gx, h);
      ctx.stroke();
    }

    for (let i = 0; i < cascadePieces.length; i++) {
      const cp = cascadePieces[i];
      cp.y += cp.vy * dt;
      if (cp.y > h + 50) {
        cp.y = -40 - Math.random() * 80;
        cp.x = Math.random() * w;
      }
      ctx.globalAlpha = cp.alpha * fadeOut;
      ctx.fillStyle = cp.color;
      ctx.fillRect(Math.round(cp.x), Math.round(cp.y), cp.w, cp.h);
    }
    ctx.globalAlpha = 1;
  } else if (preset === "strobe_finale") {
    // Sharp geometric block flashes (first 8 s at ~9 Hz, then crisp rhythmic editorial tiles)
    const cols = 8;
    const rows = 5;
    const cellW = w / cols;
    const cellH = h / rows;

    if (elapsed < 8.0) {
      const step = Math.floor(elapsed * 9.0);
      const on = (elapsed * 9.0) % 1.0 < 0.36;
      if (on) {
        for (let r = 0; r < rows; r++) {
          for (let c = 0; c < cols; c++) {
            const hash = ((step * 31 + r * 17 + c * 13) % 7);
            if ((r + c + step) % 2 === 0) {
              ctx.fillStyle = step % 3 === 0 ? "#f4f3ef" : FIREWORK_COLORS[hash];
              ctx.fillRect(c * cellW + 2, r * cellH + 2, cellW - 4, cellH - 4);
            }
          }
        }
      }
    } else {
      const beat = Math.floor(elapsed * 2.2);
      const env = Math.pow(1 - ((elapsed * 2.2) % 1.0), 1.6);
      for (let r = 0; r < rows; r++) {
        for (let c = 0; c < cols; c++) {
          if ((r * 3 + c + beat) % 3 === 0) {
            ctx.globalAlpha = 0.25 + env * 0.72;
            ctx.fillStyle = FIREWORK_COLORS[(beat + r + c) % FIREWORK_COLORS.length];
            ctx.fillRect(c * cellW + 3, r * cellH + 3, cellW - 6, cellH - 6);
          }
        }
      }
      ctx.globalAlpha = 1;
    }
  }
}

function resizeCanvas() {
  const canvas = canvasRef.value;
  if (!canvas) return;
  const dpr = Math.min(window.devicePixelRatio || 1, 1.5);
  canvas.width = Math.max(1, Math.floor(window.innerWidth * dpr));
  canvas.height = Math.max(1, Math.floor(window.innerHeight * dpr));
}

function loop(ts: number) {
  if (!status.value.overlay_active) {
    stopLoop();
    return;
  }
  rafId = requestAnimationFrame(loop);
  if (document.hidden) return;

  const dt = lastFrameTs > 0 ? Math.min(0.05, Math.max(0.004, (ts - lastFrameTs) / 1000)) : 0.016;
  lastFrameTs = ts;

  const st = status.value;
  const nowMs = estimatedHostNowMs();
  const targetMs = st.target_timestamp_ms;

  if (targetMs > 0 && nowMs < targetMs) {
    // Countdown phase (including pre-countdown overlay lead window)
    if (isShowPhase.value) {
      isShowPhase.value = false;
      particles = [];
      cascadePieces = [];
      lastFireworkSpawn = -10;
    }

    const remMs = Math.max(1, targetMs - nowMs);
    const secsLeft = Math.ceil(remMs / 1000);
    displayCounter.value = formatCountdown(secsLeft);

    // Sync exact pulse curve with hardware T-n flashes when inside `countdown_seconds`
    const inHardwareCountdown = secsLeft <= Math.max(3, st.countdown_seconds);
    if (inHardwareCountdown) {
      const tickStart = targetMs - secsLeft * 1000;
      const inSecT = Math.max(0, Math.min(1, (nowMs - tickStart) / 1000));
      let env = 0;
      if (inSecT < 0.06) {
        const u = inSecT / 0.06;
        env = u * u * (3 - 2 * u);
      } else if (inSecT < 0.62) {
        const u = (inSecT - 0.06) / 0.56;
        env = Math.pow(1 - u, 2.4);
      }
      const prog = Math.max(
        0,
        Math.min(1, (st.countdown_seconds - secsLeft) / Math.max(1, st.countdown_seconds - 1))
      );
      pulseAmount.value = env * (0.35 + 0.65 * prog);

      const peakBlend = secsLeft === 1 ? 1 : secsLeft === 2 ? 0.65 : secsLeft === 3 ? 0.32 : 0;
      const col = lerpRgb(st.countdown_color, st.countdown_peak_color, peakBlend);
      activeAccentCss.value = rgbArrToCss(col);
    } else {
      pulseAmount.value = 0;
      activeAccentCss.value = rgbArrToCss(st.countdown_color);
    }
  } else if (targetMs > 0) {
    // Celebration Show phase (at and after 00:00)
    isShowPhase.value = true;
    const elapsed = Math.max(0, (nowMs - targetMs) / 1000);
    const dur = Math.max(5, st.show_duration_seconds);
    const remShow = Math.max(0, Math.ceil(dur - elapsed));
    displayCounter.value = remShow > 0 ? "00:00" : "00:00";
    pulseAmount.value = 0;

    const canvas = canvasRef.value;
    if (canvas) {
      const ctx = canvas.getContext("2d", { alpha: false });
      if (ctx) {
        const dpr = Math.min(window.devicePixelRatio || 1, 1.5);
        ctx.save();
        ctx.scale(dpr, dpr);
        renderShowCanvas(
          ctx,
          window.innerWidth,
          window.innerHeight,
          dt,
          st.preset,
          elapsed,
          dur
        );
        ctx.restore();
      }
    }
  }
}

async function handleDismiss() {
  try {
    await invoke("dismiss_zero_hour_overlay");
  } catch (err) {
    console.warn("dismiss_zero_hour_overlay failed:", err);
  }
}

function handleKeyDown(ev: KeyboardEvent) {
  if (ev.key === "Escape") {
    ev.preventDefault();
    void handleDismiss();
  }
}

const unlisteners: UnlistenFn[] = [];

const counterStyle = computed(() => {
  const p = pulseAmount.value;
  return {
    transform: `scale(${(1 + p * 0.045).toFixed(4)})`,
    color: p > 0.15 ? activeAccentCss.value : "var(--aether-text-primary)",
  };
});

const hairlineStyle = computed(() => {
  const p = pulseAmount.value;
  return {
    backgroundColor: activeAccentCss.value,
    opacity: (0.16 + p * 0.84).toFixed(3),
    transform: `scaleX(${(0.35 + p * 0.65).toFixed(3)})`,
  };
});

onMounted(async () => {
  resizeCanvas();
  window.addEventListener("resize", resizeCanvas);
  window.addEventListener("keydown", handleKeyDown);

  if (!props.initialStatus) {
    try {
      const snap = await invoke<AppSnapshot>("get_snapshot");
      await initLocale(snap.config.language);
      syncHostClock(snap.zero_hour_status);
    } catch (err) {
      console.warn("Overlay snapshot init failed:", err);
    }
  }

  unlisteners.push(
    await listen<ZeroHourStatus>("lumaflow://zero-hour-status", (e) => {
      syncHostClock(e.payload);
    }),
    await listen<AppConfig>("lumaflow://config-update", (e) => {
      void initLocale(e.payload.language);
    })
  );

  ensureLoopState();
});

onBeforeUnmount(() => {
  stopLoop();
  window.removeEventListener("resize", resizeCanvas);
  window.removeEventListener("keydown", handleKeyDown);
  while (unlisteners.length > 0) {
    unlisteners.pop()?.();
  }
});
</script>

<template>
  <Teleport to="body">
    <div class="fixed inset-0 z-[100] bg-[#08090c] text-[#f4f3ef] select-none overflow-hidden flex flex-col items-center justify-center">
    <!-- Lightweight Editorial Canvas (active during Show at 00:00, DPR <= 1.5, zero shadowBlur) -->
    <canvas
      ref="canvasRef"
      class="absolute inset-0 w-full h-full pointer-events-none transition-opacity duration-200"
      :class="isShowPhase ? 'opacity-100' : 'opacity-0'"
    />

    <!-- Subtle GPU-only Countdown Pulse Frame (no blur, pure opacity & hairline) -->
    <div
      v-if="!isShowPhase"
      class="absolute inset-8 pointer-events-none border transition-opacity duration-75"
      :style="{
        borderColor: activeAccentCss,
        opacity: (0.06 + pulseAmount * 0.42).toFixed(3),
      }"
    />

    <!-- Centerpiece: Giant Tabular-Nums Countdown (minimal, pure editorial) -->
    <div v-if="!isShowPhase" class="relative z-10 flex flex-col items-center justify-center gap-6 px-8">
      <div
        class="font-mono-tech font-bold leading-none tracking-[-0.04em] will-change-transform"
        style="font-size: clamp(7.5rem, 26vw, 22rem)"
        :style="counterStyle"
      >
        {{ displayCounter }}
      </div>

      <div
        class="h-[2px] w-64 will-change-transform"
        :style="hairlineStyle"
      />
    </div>

    <!-- Subtle 00:00 Editorial Stamp during Celebration Show -->
    <div
      v-else
      class="relative z-10 flex flex-col items-center gap-2 pointer-events-none px-6 py-4 bg-[#08090c]/65 border border-white/15 rounded-[4px]"
    >
      <span class="aether-kicker text-[11px] tracking-[0.22em] text-[#f4f3ef]/75">
        {{ t("zeroHour.overlayZeroLabel") }}
      </span>
      <span class="font-mono-tech text-5xl sm:text-7xl font-bold tracking-[-0.03em] text-[#f4f3ef]">
        00:00
      </span>
    </div>

    <!-- Single Discreet Dismiss Button at Bottom Center (closes overlay only, lights keep running) -->
    <button
      type="button"
      @click="handleDismiss"
      :title="t('zeroHour.overlayDismissTitle')"
      class="fixed bottom-8 left-1/2 -translate-x-1/2 z-20 px-4 py-2 rounded-[4px] bg-[#0f1117]/90 border border-white/15 text-[#9a9da6] hover:text-[#f4f3ef] hover:border-white/35 transition-colors flex items-center gap-2.5 text-xs font-ui cursor-pointer"
    >
      <span>{{ t("zeroHour.overlayDismiss") }}</span>
      <kbd class="font-mono-tech text-[10px] px-1.5 py-0.5 rounded-[2px] bg-white/[0.06] border border-white/10 text-[#9a9da6]">
        {{ t("zeroHour.overlayEscHint") }}
      </kbd>
    </button>
    </div>
  </Teleport>
</template>
