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

// High-frequency countdown state driven locally by 60 FPS rAF
const displayCounter = ref("10");
const displayMillis = ref("000");
const showMillis = ref(false);
const isShowPhase = ref(false);
const pulseAmount = ref(0);
const finalScale = ref(1);
const bgTintOpacity = ref(0);
const activeAccentCss = ref("rgb(255, 196, 92)");
const peakColorCss = ref("rgb(255, 255, 255)");

// Monotonic wall-clock offset synced from backend `now_ms`
let hostOffsetMs =
  props.initialStatus && props.initialStatus.now_ms > 0
    ? props.initialStatus.now_ms - performance.now()
    : 0;

// Editorial geometric canvas engine state (DPR <= 1.5, ZERO shadowBlur)
interface SquareParticle {
  x: number;
  y: number;
  vx: number;
  vy: number;
  size: number;
  color: string;
  life: number;
  maxLife: number;
  drag: number;
  gravity: number;
  splits: boolean;
  didSplit: boolean;
  trail: Array<[number, number]>;
}

interface FireworkRocket {
  x: number;
  y: number;
  vx: number;
  vy: number;
  targetY: number;
  scale: number;
  color: string;
  age: number;
  maxAge: number;
  trail: Array<[number, number]>;
}

interface BurstFrame {
  x: number;
  y: number;
  radius: number;
  maxRadius: number;
  color: string;
  life: number;
  maxLife: number;
}

interface ScheduledSalvo {
  triggerAt: number;
  nx: number; // normalized screen X (0..1)
  ny: number; // normalized screen Y (0..1)
  scale: number;
  directBurst: boolean;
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

const GOLD_COLORS = ["#f4f3ef", "#fff0c2", "#ffcf6b", "#e89b2d", "#c87d1c"];
const STROBE_PALETTE = ["#f4f3ef", "#ffcf6b", "#7dd3fc", "#ff6b4a", "#38bdf8", "#fff0c2"];

const MAX_PARTICLES = 760;

let particles: SquareParticle[] = [];
let rockets: FireworkRocket[] = [];
let burstFrames: BurstFrame[] = [];
let pendingSalvos: ScheduledSalvo[] = [];
let cascadePieces: CascadePiece[] = [];
let openingSalvoSeeded = false;
let nextChoreoAt = 0;
let choreoStep = 0;
let lastFrameTs = 0;
let rafId = 0;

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

function buildEditorialFireworkPalette(): string[] {
  const st = status.value;
  return [
    "#f4f3ef", // Pure editorial off-white
    "#ffcf6b", // Champagne gold
    "#fff0c2", // Pale warm ivory gold
    "#7dd3fc", // Cool ice blue
    "#38bdf8", // Crisp sky cyan
    rgbArrToCss(st.countdown_color), // User countdown accent
    rgbArrToCss(st.countdown_peak_color), // User peak accent
  ];
}

function clearCanvasSurface() {
  const canvas = canvasRef.value;
  if (!canvas) return;
  const ctx = canvas.getContext("2d", { alpha: false });
  if (!ctx) return;
  ctx.fillStyle = "#08090c";
  ctx.fillRect(0, 0, canvas.width, canvas.height);
}

function resetShowObjects() {
  particles = [];
  rockets = [];
  burstFrames = [];
  pendingSalvos = [];
  cascadePieces = [];
  openingSalvoSeeded = false;
  nextChoreoAt = 0;
  choreoStep = 0;
}

function stopLoop() {
  if (rafId !== 0) {
    cancelAnimationFrame(rafId);
    rafId = 0;
  }
  lastFrameTs = 0;
  resetShowObjects();
  clearCanvasSurface();
  isShowPhase.value = false;
  showMillis.value = false;
  pulseAmount.value = 0;
  finalScale.value = 1;
  bgTintOpacity.value = 0;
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
  peakColorCss.value = rgbArrToCss(st.countdown_peak_color);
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

function pushParticle(p: SquareParticle) {
  if (particles.length < MAX_PARTICLES) {
    particles.push(p);
  }
}

function spawnSubBurst(x: number, y: number, color: string) {
  const count = 8 + Math.floor(Math.random() * 4);
  for (let i = 0; i < count; i++) {
    const angle = (i / count) * Math.PI * 2 + (Math.random() - 0.5) * 0.25;
    const speed = 65 + Math.random() * 115;
    pushParticle({
      x,
      y,
      vx: Math.cos(angle) * speed,
      vy: Math.sin(angle) * speed,
      size: 2 + Math.floor(Math.random() * 3), // crisp 2–4 px secondary tiles
      color: i % 3 === 0 ? "#f4f3ef" : color,
      life: 0,
      maxLife: 0.48 + Math.random() * 0.36,
      drag: 0.16,
      gravity: 130,
      splits: false,
      didSplit: true,
      trail: [[x, y]],
    });
  }
}

function spawnLayeredBurst(cx: number, cy: number, scale: number, primaryColor?: string) {
  const palette = buildEditorialFireworkPalette();
  const mainColor = primaryColor ?? palette[Math.floor(Math.random() * palette.length)];
  const ring2Color = palette[(palette.indexOf(mainColor) + 2) % palette.length];
  const isGrand = scale >= 1.05;

  // Expanding geometric 1px square shockwave frame at burst epicenter
  burstFrames.push({
    x: cx,
    y: cy,
    radius: 6,
    maxRadius: 95 * scale,
    color: mainColor,
    life: 0,
    maxLife: 0.42,
  });

  // Layer 1: Outer geometric ring (larger crisp 4–7 px tiles, some split into sub-bursts)
  const outerCount = Math.round((28 + Math.random() * 12) * scale);
  for (let i = 0; i < outerCount; i++) {
    const angle = (i / outerCount) * Math.PI * 2 + (Math.random() - 0.5) * 0.08;
    const speed = (225 + Math.random() * 115) * scale;
    const willSplit = isGrand && i % 7 === 0;
    pushParticle({
      x: cx,
      y: cy,
      vx: Math.cos(angle) * speed,
      vy: Math.sin(angle) * speed,
      size: 4 + Math.floor(Math.random() * 4), // 4–7 px
      color: i % 6 === 0 ? "#f4f3ef" : mainColor,
      life: 0,
      maxLife: (1.15 + Math.random() * 0.55) * (isGrand ? 1.12 : 1.0),
      drag: 0.22,
      gravity: 112,
      splits: willSplit,
      didSplit: false,
      trail: [[cx, cy]],
    });
  }

  // Layer 2: Inner concentric ring (contrasting hue, medium speed, 3–5 px tiles)
  const midCount = Math.round((18 + Math.random() * 8) * scale);
  for (let i = 0; i < midCount; i++) {
    const angle = (i / midCount) * Math.PI * 2 + 0.16;
    const speed = (125 + Math.random() * 65) * scale;
    pushParticle({
      x: cx,
      y: cy,
      vx: Math.cos(angle) * speed,
      vy: Math.sin(angle) * speed,
      size: 3 + Math.floor(Math.random() * 3), // 3–5 px
      color: i % 4 === 0 ? "#fff0c2" : ring2Color,
      life: 0,
      maxLife: 0.92 + Math.random() * 0.45,
      drag: 0.28,
      gravity: 96,
      splits: false,
      didSplit: true,
      trail: [[cx, cy]],
    });
  }

  // Layer 3: High-contrast tight core sparks (2–4 px crisp white/gold tiles)
  const coreCount = Math.round(12 * scale);
  for (let i = 0; i < coreCount; i++) {
    const angle = Math.random() * Math.PI * 2;
    const speed = (38 + Math.random() * 68) * scale;
    pushParticle({
      x: cx,
      y: cy,
      vx: Math.cos(angle) * speed,
      vy: Math.sin(angle) * speed,
      size: 2 + Math.floor(Math.random() * 3),
      color: i % 2 === 0 ? "#f4f3ef" : "#ffcf6b",
      life: 0,
      maxLife: 0.58 + Math.random() * 0.34,
      drag: 0.35,
      gravity: 75,
      splits: false,
      didSplit: true,
      trail: [[cx, cy]],
    });
  }
}

function launchRocket(w: number, h: number, nx: number, ny: number, scale: number) {
  const palette = buildEditorialFireworkPalette();
  const color = palette[Math.floor(Math.random() * palette.length)];
  const targetX = w * nx;
  const targetY = h * ny;
  // Slight editorial diagonal launch from lower edge toward target focus
  const startX = targetX + (Math.random() - 0.5) * w * 0.14;
  const startY = h + 12;
  const flightSecs = 0.42 + Math.random() * 0.22;
  const gravity = 220;
  const vx = (targetX - startX) / flightSecs;
  const vy = (targetY - startY - 0.5 * gravity * flightSecs * flightSecs) / flightSecs;

  rockets.push({
    x: startX,
    y: startY,
    vx,
    vy,
    targetY,
    scale,
    color,
    age: 0,
    maxAge: flightSecs,
    trail: [[startX, startY]],
  });
}

function seedOpeningSalvo() {
  openingSalvoSeeded = true;
  // Rich staggered grand opening right at 00:00: immediate central grand burst + rapid staggered side & high bursts
  pendingSalvos.push(
    { triggerAt: 0.0, nx: 0.5, ny: 0.36, scale: 1.32, directBurst: true },
    { triggerAt: 0.14, nx: 0.25, ny: 0.32, scale: 0.95, directBurst: true },
    { triggerAt: 0.26, nx: 0.75, ny: 0.30, scale: 0.98, directBurst: true },
    { triggerAt: 0.44, nx: 0.38, ny: 0.22, scale: 1.12, directBurst: true },
    { triggerAt: 0.58, nx: 0.64, ny: 0.24, scale: 1.12, directBurst: true },
    { triggerAt: 0.82, nx: 0.50, ny: 0.26, scale: 1.28, directBurst: false },
    { triggerAt: 0.94, nx: 0.18, ny: 0.40, scale: 0.84, directBurst: false },
    { triggerAt: 1.06, nx: 0.82, ny: 0.38, scale: 0.84, directBurst: false }
  );
  nextChoreoAt = 1.65;
  choreoStep = 0;
}

function scheduleNextChoreographyBeat(elapsed: number) {
  const pattern = choreoStep % 4;
  choreoStep += 1;

  if (pattern === 0) {
    // Staggered side pair (left then right)
    pendingSalvos.push(
      { triggerAt: elapsed, nx: 0.22 + Math.random() * 0.10, ny: 0.24 + Math.random() * 0.20, scale: 0.85, directBurst: false },
      { triggerAt: elapsed + 0.18, nx: 0.68 + Math.random() * 0.10, ny: 0.22 + Math.random() * 0.22, scale: 0.88, directBurst: false }
    );
    nextChoreoAt = elapsed + 0.95;
  } else if (pattern === 1) {
    // Grand central burst with sub-bursts
    pendingSalvos.push({
      triggerAt: elapsed,
      nx: 0.44 + Math.random() * 0.12,
      ny: 0.22 + Math.random() * 0.16,
      scale: 1.26,
      directBurst: false,
    });
    nextChoreoAt = elapsed + 0.88;
  } else if (pattern === 2) {
    // Rapid 3-shot diagonal sweep across the display
    const leftToRight = Math.random() > 0.5;
    const xs = leftToRight ? [0.20, 0.50, 0.80] : [0.80, 0.50, 0.20];
    xs.forEach((nx, i) => {
      pendingSalvos.push({
        triggerAt: elapsed + i * 0.16,
        nx: nx + (Math.random() - 0.5) * 0.06,
        ny: 0.24 + Math.random() * 0.20,
        scale: i === 1 ? 1.1 : 0.82,
        directBurst: false,
      });
    });
    nextChoreoAt = elapsed + 1.15;
  } else {
    // High twin accent + central echo
    pendingSalvos.push(
      { triggerAt: elapsed, nx: 0.34, ny: 0.20 + Math.random() * 0.12, scale: 0.96, directBurst: false },
      { triggerAt: elapsed + 0.12, nx: 0.66, ny: 0.20 + Math.random() * 0.12, scale: 0.96, directBurst: false },
      { triggerAt: elapsed + 0.34, nx: 0.50, ny: 0.32, scale: 1.22, directBurst: false }
    );
    nextChoreoAt = elapsed + 1.25;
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
    // Soft opening white/champagne editorial flash right at 00:00
    if (elapsed < 0.38) {
      const a = Math.pow(Math.max(0, 1 - elapsed / 0.38), 1.8) * 0.58;
      ctx.fillStyle = `rgba(244, 243, 239, ${a.toFixed(3)})`;
      ctx.fillRect(0, 0, w, h);
    }

    if (!openingSalvoSeeded) {
      seedOpeningSalvo();
    }

    if (elapsed >= nextChoreoAt && progress < 0.93) {
      scheduleNextChoreographyBeat(elapsed);
    }

    // Fire any due staggered salvos
    if (pendingSalvos.length > 0) {
      const remaining: ScheduledSalvo[] = [];
      for (let i = 0; i < pendingSalvos.length; i++) {
        const s = pendingSalvos[i];
        if (elapsed >= s.triggerAt) {
          if (s.directBurst) {
            spawnLayeredBurst(w * s.nx, h * s.ny, s.scale);
          } else {
            launchRocket(w, h, s.nx, s.ny, s.scale);
          }
        } else {
          remaining.push(s);
        }
      }
      pendingSalvos = remaining;
    }

    // 1. Update & render ascending rockets with shrinking square trail
    const nextRockets: FireworkRocket[] = [];
    for (let i = 0; i < rockets.length; i++) {
      const rk = rockets[i];
      rk.age += dt;
      rk.vy += 220 * dt;
      rk.x += rk.vx * dt;
      rk.y += rk.vy * dt;

      rk.trail.push([rk.x, rk.y]);
      if (rk.trail.length > 7) {
        rk.trail.shift();
      }

      // Draw shrinking editorial tile trail
      const tLen = rk.trail.length;
      ctx.fillStyle = rk.color;
      for (let k = 0; k < tLen; k++) {
        const ratio = (k + 1) / tLen;
        const sq = Math.max(1.5, 4.2 * ratio);
        ctx.globalAlpha = ratio * 0.85;
        ctx.fillRect(
          Math.round(rk.trail[k][0] - sq * 0.5),
          Math.round(rk.trail[k][1] - sq * 0.5),
          sq,
          sq
        );
      }

      if (rk.age >= rk.maxAge || rk.y <= rk.targetY) {
        spawnLayeredBurst(rk.x, rk.y, rk.scale, rk.color);
      } else {
        nextRockets.push(rk);
      }
    }
    rockets = nextRockets;

    // 2. Update & render crisp 1px geometric epicenter frames
    const nextFrames: BurstFrame[] = [];
    ctx.lineWidth = 1;
    for (let i = 0; i < burstFrames.length; i++) {
      const bf = burstFrames[i];
      bf.life += dt;
      if (bf.life >= bf.maxLife) continue;
      const u = bf.life / bf.maxLife;
      const eased = 1 - Math.pow(1 - u, 3);
      bf.radius = 6 + bf.maxRadius * eased;
      ctx.globalAlpha = (1 - u) * 0.42;
      ctx.strokeStyle = bf.color;
      ctx.strokeRect(
        Math.round(bf.x - bf.radius) + 0.5,
        Math.round(bf.y - bf.radius) + 0.5,
        Math.round(bf.radius * 2),
        Math.round(bf.radius * 2)
      );
      nextFrames.push(bf);
    }
    burstFrames = nextFrames;

    // 3. Update & render square tile particles with trails, air drag, gravity & secondary sub-bursts
    const nextParticles: SquareParticle[] = [];
    const subBurstQueue: Array<[number, number, string]> = [];

    for (let i = 0; i < particles.length; i++) {
      const p = particles[i];
      p.life += dt;
      if (p.life >= p.maxLife) continue;

      const dragFactor = Math.pow(p.drag, dt);
      p.vx *= dragFactor;
      p.vy = p.vy * dragFactor + p.gravity * dt;
      p.x += p.vx * dt;
      p.y += p.vy * dt;

      p.trail.push([p.x, p.y]);
      if (p.trail.length > 5) {
        p.trail.shift();
      }

      const tNorm = p.life / p.maxLife;
      if (p.splits && !p.didSplit && tNorm >= 0.58) {
        p.didSplit = true;
        subBurstQueue.push([p.x, p.y, p.color]);
      }

      const headAlpha = Math.pow(1 - tNorm, 1.45);
      const headSize = Math.max(2, p.size * (1 - tNorm * 0.32));
      ctx.fillStyle = p.color;

      // Short geometric trail of shrinking squares behind the particle
      const trLen = p.trail.length;
      for (let k = 0; k < trLen - 1; k++) {
        const ratio = (k + 1) / trLen;
        const ts = Math.max(1.5, headSize * (0.4 + 0.5 * ratio));
        ctx.globalAlpha = headAlpha * ratio * 0.34;
        ctx.fillRect(
          Math.round(p.trail[k][0] - ts * 0.5),
          Math.round(p.trail[k][1] - ts * 0.5),
          ts,
          ts
        );
      }

      // Main crisp tile head
      ctx.globalAlpha = headAlpha;
      ctx.fillRect(
        Math.round(p.x - headSize * 0.5),
        Math.round(p.y - headSize * 0.5),
        headSize,
        headSize
      );

      nextParticles.push(p);
    }
    ctx.globalAlpha = 1;
    particles = nextParticles;

    for (let i = 0; i < subBurstQueue.length; i++) {
      const [sx, sy, sc] = subBurstQueue[i];
      spawnSubBurst(sx, sy, sc);
    }
  } else if (preset === "epic_burst") {
    const cx = w * 0.5;
    const cy = h * 0.5;
    const maxR = Math.hypot(cx, cy);
    const initialFlash = Math.exp(-elapsed * 2.6);

    if (initialFlash > 0.01) {
      ctx.fillStyle = `rgba(244, 243, 239, ${(initialFlash * 0.85).toFixed(3)})`;
      ctx.fillRect(0, 0, w, h);
    }

    const decay = Math.pow(1 - progress, 0.75);
    const colors = ["#ffdc78", "#ff642d", "#7dd3fc", "#38a5ff"];
    for (let ring = 0; ring < 5; ring++) {
      const cycle = (elapsed * 0.42 + ring * 0.2) % 1.0;
      const radius = cycle * maxR * 1.05;
      const alpha = (1 - cycle) * decay * 0.75;
      if (alpha <= 0.01) continue;

      ctx.strokeStyle = colors[ring % colors.length];
      ctx.globalAlpha = alpha;
      ctx.lineWidth = ring === 0 ? 2.5 : 1.25;

      ctx.strokeRect(cx - radius, cy - radius, radius * 2, radius * 2);
      ctx.beginPath();
      ctx.arc(cx, cy, radius * 0.78, 0, Math.PI * 2);
      ctx.stroke();
    }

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
            const hash = (step * 31 + r * 17 + c * 13) % STROBE_PALETTE.length;
            if ((r + c + step) % 2 === 0) {
              ctx.fillStyle = step % 3 === 0 ? "#f4f3ef" : STROBE_PALETTE[hash];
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
            ctx.fillStyle = STROBE_PALETTE[(beat + r + c) % STROBE_PALETTE.length];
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
      resetShowObjects();
      clearCanvasSurface();
    }

    const remMs = Math.max(1, targetMs - nowMs);
    const secsCeil = Math.ceil(remMs / 1000);

    // Milliseconds appear smoothly at 60 FPS once <= 15 s remain
    if (remMs <= 15_000) {
      const wholeSecs = Math.floor(remMs / 1000);
      const msPart = Math.floor(remMs % 1000);
      showMillis.value = true;
      displayCounter.value = String(wholeSecs).padStart(2, "0");
      displayMillis.value = String(msPart).padStart(3, "0");
    } else {
      showMillis.value = false;
      displayCounter.value = formatCountdown(secsCeil);
    }

    // Sync exact pulse curve with hardware T-n flashes when inside `countdown_seconds`
    const inHardwareCountdown = secsCeil <= Math.max(3, st.countdown_seconds);
    let currentPulse = 0;
    if (inHardwareCountdown) {
      const tickStart = targetMs - secsCeil * 1000;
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
        Math.min(1, (st.countdown_seconds - secsCeil) / Math.max(1, st.countdown_seconds - 1))
      );
      currentPulse = env * (0.35 + 0.65 * prog);
      pulseAmount.value = currentPulse;

      const peakBlend = secsCeil === 1 ? 1 : secsCeil === 2 ? 0.65 : secsCeil === 3 ? 0.32 : 0;
      const col = lerpRgb(st.countdown_color, st.countdown_peak_color, peakBlend);
      activeAccentCss.value = rgbArrToCss(col);
    } else {
      pulseAmount.value = 0;
      activeAccentCss.value = rgbArrToCss(st.countdown_color);
    }

    // Final 3-second gradation (T-3 -> 00:00): smooth 1.15-1.30x typography scale + per-second kick + subtle 6-14% bg tint
    if (remMs <= 3_000) {
      const urgency = Math.max(0, Math.min(1, (3_000 - remMs) / 3_000));
      const elapsedInSec = ((3_000 - remMs) % 1000) / 1000; // 0.0 right at 3.000, 2.000, 1.000
      let kick = 0;
      if (elapsedInSec < 0.045) {
        kick = elapsedInSec / 0.045;
      } else if (elapsedInSec < 0.45) {
        const u = (elapsedInSec - 0.045) / 0.405;
        kick = Math.pow(1 - u, 2.2);
      }
      finalScale.value = 1.12 + urgency * 0.12 + kick * 0.08;
      bgTintOpacity.value = Math.max(
        0.06,
        Math.min(0.14, 0.06 + urgency * 0.03 + Math.max(currentPulse, kick) * 0.05)
      );
    } else {
      finalScale.value = 1 + currentPulse * 0.045;
      bgTintOpacity.value = 0;
    }
  } else if (targetMs > 0) {
    // Celebration Show phase (at and after 00:00)
    isShowPhase.value = true;
    showMillis.value = false;
    const elapsed = Math.max(0, (nowMs - targetMs) / 1000);
    const dur = Math.max(5, st.show_duration_seconds);
    displayCounter.value = "00:00";
    pulseAmount.value = 0;
    finalScale.value = 1;
    bgTintOpacity.value = 0;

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
  // Immediately halt rAF loop & clear canvas locally before notifying backend
  status.value = { ...status.value, overlay_active: false };
  stopLoop();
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

const counterBlockStyle = computed(() => {
  const p = pulseAmount.value;
  return {
    transform: `scale(${finalScale.value.toFixed(4)})`,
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

const bgTintStyle = computed(() => ({
  backgroundColor: peakColorCss.value,
  opacity: bgTintOpacity.value.toFixed(3),
}));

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
  } else {
    peakColorCss.value = rgbArrToCss(props.initialStatus.countdown_peak_color);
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
      <!-- Subtle Final-3s Editorial Background Tint (6-14% opacity over #08090c, zero blur) -->
      <div
        v-if="!isShowPhase && bgTintOpacity > 0"
        class="absolute inset-0 pointer-events-none"
        :style="bgTintStyle"
      />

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

      <!-- Centerpiece: Giant Tabular-Nums Countdown + 60 FPS Milliseconds from T-15 s -->
      <div v-if="!isShowPhase" class="relative z-10 flex flex-col items-center justify-center gap-6 px-8">
        <div
          class="flex items-baseline justify-center font-mono-tech font-bold leading-none tracking-[-0.04em] will-change-transform"
          :style="counterBlockStyle"
        >
          <span style="font-size: clamp(7rem, 23vw, 20rem)">
            {{ displayCounter }}
          </span>
          <span
            v-if="showMillis"
            class="font-mono-tech font-medium tracking-[-0.02em] opacity-60 ml-1"
            style="font-size: clamp(2.1rem, 6.2vw, 5.4rem); min-width: 3.4ch"
          >
            .{{ displayMillis }}
          </span>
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
