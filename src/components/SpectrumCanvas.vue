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
const smoothed = new Float32Array(BIN_COUNT);
const peakDecay = new Float32Array(BIN_COUNT);
const smoothedBands = new Float32Array(4);

// Smoothly morphed 2-color gradient (1 primary -> 1 secondary)
const c1 = [56, 189, 248];
const c2 = [129, 140, 248];

let beatBloom = 0;
let idlePhase = 0;
let rafId = 0;
let resizeObserver: ResizeObserver | null = null;

function pushTelemetry(frame: AudioTelemetry) {
  latestTelemetry = frame;
  if (frame.beat) {
    beatBloom = Math.min(1, beatBloom + 0.45 + frame.beat_intensity * 0.55);
  }
}

defineExpose({ pushTelemetry });

function lerpColors() {
  const a = 0.045;
  c1[0] += (props.primaryColor.r - c1[0]) * a;
  c1[1] += (props.primaryColor.g - c1[1]) * a;
  c1[2] += (props.primaryColor.b - c1[2]) * a;

  c2[0] += (props.secondaryColor.r - c2[0]) * a;
  c2[1] += (props.secondaryColor.g - c2[1]) * a;
  c2[2] += (props.secondaryColor.b - c2[2]) * a;
}

function mixColor(t: number): [number, number, number] {
  const k = Math.max(0, Math.min(1, t));
  return [
    Math.round(c1[0] + (c2[0] - c1[0]) * k),
    Math.round(c1[1] + (c2[1] - c1[1]) * k),
    Math.round(c1[2] + (c2[2] - c1[2]) * k),
  ];
}

function traceSmoothCurve(
  ctx: CanvasRenderingContext2D,
  points: Array<{ x: number; y: number }>
) {
  ctx.moveTo(points[0].x, points[0].y);
  for (let i = 1; i < points.length - 1; i++) {
    const midX = (points[i].x + points[i + 1].x) * 0.5;
    const midY = (points[i].y + points[i + 1].y) * 0.5;
    ctx.quadraticCurveTo(points[i].x, points[i].y, midX, midY);
  }
  const last = points[points.length - 1];
  ctx.lineTo(last.x, last.y);
}

function resizeCanvas() {
  const canvas = canvasEl.value;
  if (!canvas) return;
  const rect = canvas.getBoundingClientRect();
  const dpr = Math.min(window.devicePixelRatio || 1, 2);
  const w = Math.max(1, Math.floor(rect.width * dpr));
  const h = Math.max(1, Math.floor(rect.height * dpr));
  if (canvas.width !== w || canvas.height !== h) {
    canvas.width = w;
    canvas.height = h;
  }
}

function renderLoop() {
  const canvas = canvasEl.value;
  if (canvas) {
    const ctx = canvas.getContext("2d");
    if (ctx) {
      const dpr = Math.min(window.devicePixelRatio || 1, 2);
      const width = canvas.width / dpr;
      const height = canvas.height / dpr;

      lerpColors();
      const dropBoost = props.songPhase === "drop" ? 0.35 : 0.0;
      beatBloom = Math.max(dropBoost, beatBloom * 0.89 - 0.008);
      idlePhase = (idlePhase + 0.018) % (Math.PI * 2);

      ctx.save();
      ctx.scale(dpr, dpr);
      ctx.clearRect(0, 0, width, height);

      const padX = 12;
      const topPad = 24;
      const footerH = 30;
      const baselineY = Math.max(topPad + 48, height - footerH - 12);
      const maxH = baselineY - topPad;
      const usableW = Math.max(10, width - padX * 2);

      const bins = latestTelemetry.spectrum;
      const points: Array<{ x: number; y: number }> = [];

      // Update smoothed curve + peak-decay trails
      for (let i = 0; i < BIN_COUNT; i++) {
        const raw = bins[i] ?? 0;
        const idle =
          latestTelemetry.rms < 0.008
            ? 0.025 + 0.014 * Math.sin(idlePhase + i * 0.16)
            : 0;
        const isBassRegion = i < 16;
        const modeScale = props.activeMode === "bass_only" && !isBassRegion ? 0.16 : 1.0;
        const target = Math.max(raw * modeScale, idle);

        const prev = smoothed[i];
        const next = target > prev ? prev + (target - prev) * 0.48 : prev + (target - prev) * 0.15;
        smoothed[i] = next;

        if (next > peakDecay[i]) {
          peakDecay[i] = next;
        } else {
          peakDecay[i] = Math.max(next, peakDecay[i] - 0.0072);
        }

        const t = i / (BIN_COUNT - 1);
        const x = padX + t * usableW;
        const y = baselineY - Math.max(2, next * maxH);
        points.push({ x, y });
      }

      const [pr, pg, pb] = [Math.round(c1[0]), Math.round(c1[1]), Math.round(c1[2])];
      const [sr, sg, sb] = [Math.round(c2[0]), Math.round(c2[1]), Math.round(c2[2])];

      // 1. Subtle Beat Bloom radial mist radiating from the bass horizon
      const mistAlpha = Math.min(0.26, 0.05 + beatBloom * 0.16 + latestTelemetry.rms * 0.09);
      if (mistAlpha > 0.02) {
        const mist = ctx.createRadialGradient(
          width * 0.34,
          baselineY,
          10,
          width * 0.45,
          baselineY,
          width * 0.58
        );
        mist.addColorStop(0, `rgba(${pr}, ${pg}, ${pb}, ${mistAlpha})`);
        mist.addColorStop(0.55, `rgba(${sr}, ${sg}, ${sb}, ${mistAlpha * 0.45})`);
        mist.addColorStop(1, "rgba(0, 0, 0, 0)");
        ctx.fillStyle = mist;
        ctx.fillRect(0, topPad, width, baselineY - topPad);
      }

      // 2. Thin Semi-Transparent Peak-Decay Columns behind the curve
      ctx.lineCap = "round";
      for (let i = 0; i < BIN_COUNT; i++) {
        const pt = points[i];
        const peakY = baselineY - Math.max(2, peakDecay[i] * maxH);
        const [r, g, b] = mixColor(i / (BIN_COUNT - 1));
        const isBassRegion = i < 16;
        const dim = props.activeMode === "bass_only" && !isBassRegion ? 0.18 : 1.0;

        // Translucent peak-decay trail bar (2px slim editorial column)
        const colGrad = ctx.createLinearGradient(pt.x, peakY, pt.x, baselineY);
        colGrad.addColorStop(0, `rgba(${r}, ${g}, ${b}, ${0.26 * dim})`);
        colGrad.addColorStop(0.65, `rgba(${r}, ${g}, ${b}, ${0.09 * dim})`);
        colGrad.addColorStop(1, `rgba(${r}, ${g}, ${b}, 0.01)`);

        ctx.strokeStyle = colGrad;
        ctx.lineWidth = 2;
        ctx.beginPath();
        ctx.moveTo(pt.x, peakY);
        ctx.lineTo(pt.x, baselineY);
        ctx.stroke();

        // Crisp floating micro-peak cap above the curve
        if (peakDecay[i] > smoothed[i] + 0.025 && peakDecay[i] > 0.08) {
          ctx.fillStyle = `rgba(255, 255, 255, ${0.42 * dim})`;
          ctx.fillRect(pt.x - 1, peakY - 1, 2, 1.5);
        }
      }

      // 3. Rich Multi-Layered Vertical Gradient Fill under the main Bezier curve
      if (points.length > 2) {
        ctx.beginPath();
        ctx.moveTo(points[0].x, baselineY);
        ctx.lineTo(points[0].x, points[0].y);
        for (let i = 1; i < points.length - 1; i++) {
          const midX = (points[i].x + points[i + 1].x) * 0.5;
          const midY = (points[i].y + points[i + 1].y) * 0.5;
          ctx.quadraticCurveTo(points[i].x, points[i].y, midX, midY);
        }
        const last = points[points.length - 1];
        ctx.lineTo(last.x, last.y);
        ctx.lineTo(last.x, baselineY);
        ctx.closePath();

        const [mr, mg, mb] = mixColor(0.45);
        const areaGrad = ctx.createLinearGradient(0, topPad, 0, baselineY);
        areaGrad.addColorStop(0, `rgba(${pr}, ${pg}, ${pb}, ${0.38 + beatBloom * 0.14})`);
        areaGrad.addColorStop(0.38, `rgba(${mr}, ${mg}, ${mb}, ${0.20 + beatBloom * 0.08})`);
        areaGrad.addColorStop(0.78, `rgba(${sr}, ${sg}, ${sb}, 0.06)`);
        areaGrad.addColorStop(1, "rgba(0, 0, 0, 0)");
        ctx.fillStyle = areaGrad;
        ctx.fill();
      }

      // 4. Optical / Neon Wide Soft Halo Stroke underneath main curve (expands on Beat Bloom)
      if (points.length > 2) {
        const strokeGrad = ctx.createLinearGradient(padX, 0, width - padX, 0);
        strokeGrad.addColorStop(0, `rgba(${pr}, ${pg}, ${pb}, 0.96)`);
        strokeGrad.addColorStop(0.5, "rgba(255, 255, 255, 0.92)");
        strokeGrad.addColorStop(1, `rgba(${sr}, ${sg}, ${sb}, 0.96)`);

        // Soft wide outer optical bloom
        ctx.save();
        ctx.beginPath();
        traceSmoothCurve(ctx, points);
        ctx.strokeStyle = strokeGrad;
        ctx.globalAlpha = 0.24 + beatBloom * 0.24;
        ctx.lineWidth = 5.5 + beatBloom * 4.5;
        ctx.filter = "blur(5px)";
        ctx.stroke();
        ctx.restore();

        // Crisp luminous foreground curve with reactive neon shadowBlur
        ctx.save();
        ctx.beginPath();
        traceSmoothCurve(ctx, points);
        ctx.strokeStyle = strokeGrad;
        ctx.lineWidth = 1.9 + beatBloom * 0.55;
        ctx.shadowColor = `rgba(${pr}, ${pg}, ${pb}, ${0.55 + beatBloom * 0.35})`;
        ctx.shadowBlur = 12 + beatBloom * 16;
        ctx.stroke();
        ctx.restore();
      }

      // Subtle luminous horizon hairline
      const lineGrad = ctx.createLinearGradient(padX, baselineY, width - padX, baselineY);
      lineGrad.addColorStop(0, `rgba(${pr}, ${pg}, ${pb}, ${0.06 + beatBloom * 0.22})`);
      lineGrad.addColorStop(0.5, `rgba(255, 255, 255, ${0.10 + beatBloom * 0.14})`);
      lineGrad.addColorStop(1, `rgba(${sr}, ${sg}, ${sb}, ${0.06 + beatBloom * 0.16})`);
      ctx.strokeStyle = lineGrad;
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(padX, baselineY + 0.5);
      ctx.lineTo(width - padX, baselineY + 0.5);
      ctx.stroke();

      // 5. Minimalist 4-Band Meters with Beat Bloom illumination on SUB & BASS
      const labels = ["SUB", "BASS", "MID", "HIGH"];
      const gap = 16;
      const cellW = (usableW - gap * 3) / 4;
      const yBase = height - footerH + 10;

      ctx.font = '500 9.5px "JetBrains Mono", "Inter", monospace';
      ctx.textBaseline = "middle";

      for (let b = 0; b < 4; b++) {
        const raw = latestTelemetry.bands[b] ?? 0;
        smoothedBands[b] += (raw - smoothedBands[b]) * (raw > smoothedBands[b] ? 0.48 : 0.16);
        const val = smoothedBands[b];
        const bx = padX + b * (cellW + gap);
        const active = props.activeMode !== "bass_only" || b < 2;
        const [r, g, bCol] = mixColor(b / 3);
        const isLowEnd = b < 2;
        const lowBloom = isLowEnd ? beatBloom : beatBloom * 0.25;

        ctx.fillStyle = active
          ? `rgba(255, 255, 255, ${0.46 + lowBloom * 0.36})`
          : "rgba(255, 255, 255, 0.18)";
        ctx.fillText(labels[b], bx, yBase);

        const barY = yBase + 9;
        ctx.fillStyle = "rgba(255, 255, 255, 0.08)";
        ctx.fillRect(bx, barY, cellW, 2.5);

        ctx.save();
        if (isLowEnd && lowBloom > 0.15 && active) {
          ctx.shadowColor = `rgba(${r}, ${g}, ${bCol}, ${0.65 * lowBloom})`;
          ctx.shadowBlur = 10 * lowBloom;
        }
        ctx.fillStyle = `rgba(${r}, ${g}, ${bCol}, ${active ? 0.88 + lowBloom * 0.12 : 0.22})`;
        ctx.fillRect(bx, barY, Math.max(2, cellW * val), 2.5);
        ctx.restore();
      }

      ctx.restore();
    }
  }

  rafId = requestAnimationFrame(renderLoop);
}

onMounted(() => {
  resizeCanvas();
  if (canvasEl.value) {
    resizeObserver = new ResizeObserver(() => resizeCanvas());
    resizeObserver.observe(canvasEl.value);
  }
  rafId = requestAnimationFrame(renderLoop);
});

onBeforeUnmount(() => {
  cancelAnimationFrame(rafId);
  resizeObserver?.disconnect();
});
</script>

<template>
  <div class="relative w-full h-full">
    <canvas ref="canvasEl" class="w-full h-full block" />
  </div>
</template>
