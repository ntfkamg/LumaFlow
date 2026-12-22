<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from "vue";
import type { AudioTelemetry, LightMode, RgbColor, SongPhase } from "../types/lumaflow";

const props = defineProps<{
  primaryColor: RgbColor;
  secondaryColor: RgbColor;
  activeMode: LightMode;
  songPhase: SongPhase;
}>();

const canvasEl = ref<HTMLCanvasElement | null>(null);

// Strictly non-reactive mutable state for 60 FPS rendering (zero Vue reactivity overhead)
let latestTelemetry: AudioTelemetry = {
  bands: [0, 0, 0, 0],
  spectrum: new Array(64).fill(0),
  rms: 0,
  raw_rms: 0,
  peak: 0,
  beat: false,
  beat_intensity: 0,
  is_silent: true,
  spectral_centroid_hz: 0,
  sample_rate: 48000,
  device_name: "",
  capture_mode: "system",
  status_note: null,
  active: false,
};

const BIN_COUNT = 64;
const MAX_DPR = 1.5;
const smoothed = new Float32Array(BIN_COUNT);
const peakDecay = new Float32Array(BIN_COUNT);
const smoothedBands = new Float32Array(4);
const pointX = new Float32Array(BIN_COUNT);
const pointY = new Float32Array(BIN_COUNT);

// Smoothly interpolated single curated accent color
const accent = [56, 189, 248];
let beatPunch = 0;
let idlePhase = 0;
let rafId = 0;
let currentDpr = 1;
let resizeObserver: ResizeObserver | null = null;

// Cached CanvasGradient instances to avoid allocating gradients every frame
let cachedBarGrad: CanvasGradient | null = null;
let cachedAreaGrad: CanvasGradient | null = null;
let cachedGradKey = "";

function pushTelemetry(frame: AudioTelemetry) {
  latestTelemetry = frame;
  if (frame.beat) {
    beatPunch = Math.min(1, beatPunch + 0.4 + frame.beat_intensity * 0.5);
  }
}

defineExpose({ pushTelemetry });

function resizeCanvas() {
  const canvas = canvasEl.value;
  if (!canvas) return;
  const rect = canvas.getBoundingClientRect();
  currentDpr = Math.min(window.devicePixelRatio || 1, MAX_DPR);
  const w = Math.max(1, Math.floor(rect.width * currentDpr));
  const h = Math.max(1, Math.floor(rect.height * currentDpr));
  if (canvas.width !== w || canvas.height !== h) {
    canvas.width = w;
    canvas.height = h;
    cachedGradKey = "";
  }
}

function getGradients(
  ctx: CanvasRenderingContext2D,
  topPad: number,
  baselineY: number,
  r: number,
  g: number,
  b: number
): { bar: CanvasGradient; area: CanvasGradient } {
  // Quantize RGB slightly (step 4) so steady playback reuses cached GPU gradients
  const qr = r & ~3;
  const qg = g & ~3;
  const qb = b & ~3;
  const key = `${topPad | 0}:${baselineY | 0}:${qr},${qg},${qb}`;

  if (key !== cachedGradKey || !cachedBarGrad || !cachedAreaGrad) {
    const bar = ctx.createLinearGradient(0, topPad, 0, baselineY);
    bar.addColorStop(0, `rgba(${r}, ${g}, ${b}, 0.92)`);
    bar.addColorStop(0.55, `rgba(${r}, ${g}, ${b}, 0.42)`);
    bar.addColorStop(1, `rgba(${r}, ${g}, ${b}, 0.08)`);

    const area = ctx.createLinearGradient(0, topPad, 0, baselineY);
    area.addColorStop(0, `rgba(${r}, ${g}, ${b}, 0.14)`);
    area.addColorStop(1, "rgba(8, 9, 12, 0)");

    cachedBarGrad = bar;
    cachedAreaGrad = area;
    cachedGradKey = key;
  }

  return { bar: cachedBarGrad, area: cachedAreaGrad };
}

function renderLoop() {
  rafId = 0;
  if (document.hidden) {
    return;
  }

  const canvas = canvasEl.value;
  if (canvas) {
    const ctx = canvas.getContext("2d", { alpha: true });
    if (ctx) {
      const width = canvas.width / currentDpr;
      const height = canvas.height / currentDpr;

      // Smooth curated accent transition
      accent[0] += (props.primaryColor.r - accent[0]) * 0.06;
      accent[1] += (props.primaryColor.g - accent[1]) * 0.06;
      accent[2] += (props.primaryColor.b - accent[2]) * 0.06;

      const dropFloor = props.songPhase === "drop" ? 0.28 : 0.0;
      beatPunch = Math.max(dropFloor, beatPunch * 0.88 - 0.01);
      idlePhase = (idlePhase + 0.014) % (Math.PI * 2);

      ctx.save();
      ctx.scale(currentDpr, currentDpr);
      ctx.clearRect(0, 0, width, height);

      const padLeft = 2;
      const padRight = 32;
      const topPad = 24;
      const footerH = 38;
      const baselineY = Math.max(topPad + 56, height - footerH - 12);
      const maxH = baselineY - topPad;
      const usableW = Math.max(16, width - padLeft - padRight);

      const r = Math.round(accent[0]);
      const g = Math.round(accent[1]);
      const b = Math.round(accent[2]);
      const { bar: barGrad, area: areaGrad } = getGradients(ctx, topPad, baselineY, r, g, b);

      // 1. Precision instrument horizontal reference hairlines (-6, -12, -24 dB)
      const gridLevels = [
        { frac: 0.25, label: "-24" },
        { frac: 0.50, label: "-12" },
        { frac: 0.75, label: "-6" },
      ];
      ctx.font = '400 9px "JetBrains Mono", monospace';
      ctx.textAlign = "right";
      ctx.textBaseline = "middle";
      ctx.strokeStyle = "rgba(255, 255, 255, 0.055)";
      ctx.lineWidth = 1;

      for (const gl of gridLevels) {
        const gy = Math.round(baselineY - maxH * gl.frac) + 0.5;
        ctx.beginPath();
        ctx.moveTo(padLeft, gy);
        ctx.lineTo(padLeft + usableW, gy);
        ctx.stroke();

        ctx.fillStyle = "rgba(154, 157, 166, 0.42)";
        ctx.fillText(gl.label, width - 2, gy);
      }

      // 2. Update smoothed FFT bins + peak-hold ticks
      const bins = latestTelemetry.spectrum;
      const isBassOnly = props.activeMode === "bass_only";
      const stepX = usableW / (BIN_COUNT - 1);
      const barW = Math.max(1.5, Math.min(3.0, stepX * 0.38));

      for (let i = 0; i < BIN_COUNT; i++) {
        const raw = bins[i] ?? 0;
        const idle =
          latestTelemetry.rms < 0.008
            ? 0.018 + 0.009 * Math.sin(idlePhase + i * 0.14)
            : 0;
        const activeBin = !isBassOnly || i < 16;
        const target = Math.max(raw * (activeBin ? 1.0 : 0.14), idle);

        const prev = smoothed[i];
        const next = target > prev ? prev + (target - prev) * 0.50 : prev + (target - prev) * 0.16;
        smoothed[i] = next;

        if (next > peakDecay[i]) {
          peakDecay[i] = next;
        } else {
          peakDecay[i] = Math.max(next, peakDecay[i] - 0.0068);
        }

        const x = padLeft + i * stepX;
        const y = baselineY - Math.max(1.5, next * maxH);
        pointX[i] = x;
        pointY[i] = y;
      }

      // 3. Subtle matte area fill under the crisp envelope (zero blur/shadow)
      ctx.beginPath();
      ctx.moveTo(pointX[0], baselineY);
      for (let i = 0; i < BIN_COUNT; i++) {
        ctx.lineTo(pointX[i], pointY[i]);
      }
      ctx.lineTo(pointX[BIN_COUNT - 1], baselineY);
      ctx.closePath();
      ctx.fillStyle = areaGrad;
      ctx.fill();

      // 4. Crisp precision instrument bars (shared gradient, ZERO shadowBlur / ctx.filter!)
      ctx.fillStyle = barGrad;
      for (let i = 0; i < BIN_COUNT; i++) {
        const activeBin = !isBassOnly || i < 16;
        if (!activeBin) continue;
        const h = Math.max(1.5, smoothed[i] * maxH);
        ctx.fillRect(pointX[i] - barW * 0.5, baselineY - h, barW, h);
      }

      // Muted non-bass bars when Bass Only is active
      if (isBassOnly) {
        ctx.fillStyle = "rgba(154, 157, 166, 0.18)";
        for (let i = 16; i < BIN_COUNT; i++) {
          const h = Math.max(1.5, smoothed[i] * maxH);
          ctx.fillRect(pointX[i] - barW * 0.5, baselineY - h, barW, h);
        }
      }

      // 5. Crisp off-white peak-hold hairlines (#f4f3ef)
      ctx.fillStyle = "rgba(244, 243, 239, 0.62)";
      for (let i = 0; i < BIN_COUNT; i++) {
        if (peakDecay[i] > smoothed[i] + 0.02 && peakDecay[i] > 0.06) {
          const py = baselineY - peakDecay[i] * maxH;
          ctx.fillRect(pointX[i] - barW * 0.5, py - 1.5, barW, 1.5);
        }
      }

      // 6. Precision 1.25px envelope hairline stroke (ZERO shadowBlur!)
      ctx.beginPath();
      ctx.moveTo(pointX[0], pointY[0]);
      for (let i = 1; i < BIN_COUNT; i++) {
        ctx.lineTo(pointX[i], pointY[i]);
      }
      ctx.strokeStyle = `rgba(244, 243, 239, ${0.58 + beatPunch * 0.28})`;
      ctx.lineWidth = 1.25;
      ctx.stroke();

      // Crisp 1px baseline hairline
      ctx.strokeStyle = "rgba(255, 255, 255, 0.14)";
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(padLeft, Math.round(baselineY) + 0.5);
      ctx.lineTo(padLeft + usableW, Math.round(baselineY) + 0.5);
      ctx.stroke();

      // 7. Editorial 4-Band Precision Readouts (SUB / BASS / MID / HIGH) with tabular-nums
      const labels = ["SUB", "BASS", "MID", "HIGH"];
      const gap = 18;
      const cellW = (usableW - gap * 3) / 4;
      const labelY = height - footerH + 14;
      const meterY = labelY + 11;

      ctx.font = '500 9.5px "JetBrains Mono", monospace';
      ctx.textBaseline = "middle";

      for (let idx = 0; idx < 4; idx++) {
        const raw = latestTelemetry.bands[idx] ?? 0;
        smoothedBands[idx] +=
          (raw - smoothedBands[idx]) * (raw > smoothedBands[idx] ? 0.5 : 0.16);
        const val = smoothedBands[idx];
        const bx = padLeft + idx * (cellW + gap);
        const active = !isBassOnly || idx < 2;

        ctx.textAlign = "left";
        ctx.fillStyle = active ? "rgba(244, 243, 239, 0.64)" : "rgba(94, 98, 110, 0.45)";
        ctx.fillText(labels[idx], bx, labelY);

        ctx.textAlign = "right";
        ctx.fillStyle = active ? "rgba(154, 157, 166, 0.72)" : "rgba(94, 98, 110, 0.35)";
        ctx.fillText(`${Math.round(val * 100)}%`, bx + cellW, labelY);

        // 2px hairline track + crisp fill (zero shadowBlur)
        ctx.fillStyle = "rgba(255, 255, 255, 0.08)";
        ctx.fillRect(bx, meterY, cellW, 2);

        const fillW = Math.max(0, cellW * val);
        if (fillW > 0.5) {
          ctx.fillStyle = active
            ? idx < 2
              ? `rgba(${r}, ${g}, ${b}, ${0.85 + beatPunch * 0.15})`
              : "rgba(244, 243, 239, 0.78)"
            : "rgba(154, 157, 166, 0.20)";
          ctx.fillRect(bx, meterY, fillW, 2);
        }
      }

      ctx.restore();
    }
  }

  rafId = requestAnimationFrame(renderLoop);
}

function startLoop() {
  if (!rafId && !document.hidden) {
    rafId = requestAnimationFrame(renderLoop);
  }
}

function stopLoop() {
  if (rafId) {
    cancelAnimationFrame(rafId);
    rafId = 0;
  }
}

function handleVisibilityChange() {
  if (document.hidden) {
    stopLoop();
  } else {
    resizeCanvas();
    startLoop();
  }
}

onMounted(() => {
  resizeCanvas();
  if (canvasEl.value) {
    resizeObserver = new ResizeObserver(() => resizeCanvas());
    resizeObserver.observe(canvasEl.value);
  }
  document.addEventListener("visibilitychange", handleVisibilityChange);
  startLoop();
});

onBeforeUnmount(() => {
  stopLoop();
  document.removeEventListener("visibilitychange", handleVisibilityChange);
  resizeObserver?.disconnect();
});
</script>

<template>
  <div class="relative w-full h-full">
    <canvas ref="canvasEl" class="w-full h-full block" />
  </div>
</template>
