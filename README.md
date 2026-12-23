# LumaFlow

**LumaFlow** is a standalone, low-latency desktop music visualizer and smart lighting controller for Windows 11. Built with **Tauri v2 (Rust + Vue 3)** and styled with the **Aether — Editorial / Art Design** aesthetic (a GPU-first dark layered UI with matte surfaces, 1px hairlines, and high-contrast typography), it synchronizes your **WLED / Gledopto**, **Philips Hue**, **Aqara**, and **HyperX Alloy Origins** devices directly with Spotify and system audio—no cloud delays or browser extensions required.

![License](https://img.shields.io/badge/license-AGPL--3.0-blue.svg)
![Platform](https://img.shields.io/badge/platform-Windows%2011-0078D6.svg)
![Tauri](https://img.shields.io/badge/Tauri-v2-FFC131.svg)
![Vue](https://img.shields.io/badge/Vue-3-4FC08D.svg)
![Rust](https://img.shields.io/badge/Rust-Backend-orange.svg)

---

## ✨ Features

- **Low-Latency Audio Engine (WASAPI Loopback):** Captures system audio directly from Windows using Rust (`cpal` + `rustfft`) without needing a microphone or virtual audio cables.
- **Native Spotify & Media Integration (Zero OAuth):** Reads track metadata, playback state, and album artwork in real time via Windows **System Media Transport Controls (SMTC)** and extracts dominant color palettes automatically.
- **Calibrated `SongPhase` Light Director:** Tracks short-term (~0.75 s), pre-drop (~3.0 s), and long-term (~12.5 s) energy windows, sub-bass/bass ratios (20–150 Hz), spectral slopes, and beat density every ~250 ms to classify track structure (`Intro`, `Verse`, `BuildUp`, `Drop`, `Breakdown`, `Outro`)—tuned even for loudness-compressed music. Includes optional **ReccoBeats API** track feature lookup with local caching and **ONNX Runtime (`ort`)** fallback with hysteresis (`MoodStabilizer`).
- **Predictive `.luma` Track Profiles (Opt-In):** Stores pure mathematical track timelines (UTF-8 JSON, `schema_version: 1`—**no audio, lyrics, cover art, or personal data**) in `%APPDATA%/LumaFlow/track_profiles.json`.
  - **Offline Reverse Segmentation & High-Precision Clock:** Records lightweight ~4 Hz raw metrics during playback (strictly opt-in via `auto_learn_enabled`, default `false`) and applies global percentile normalization and smoothing after the track finishes. Playback uses a monotonic `Instant`-based clock with sub-bass onset snapping for sub-300 ms drop boundary precision.
  - **Look-Ahead Playback:** Triggers `Drop` transitions ~400 ms ahead of the beat while live WASAPI audio drives micro-timing and brightness.
  - **SMTC Whitelist & Safety Guards:** Native players (`Spotify.exe`, `Tidal.exe`, `AppleMusic.exe`, `foobar2000.exe`, `vlc.exe`) are enabled by default; browsers (`chrome.exe`, `msedge.exe`, `brave.exe`, `firefox.exe`) are **opt-in** with quality notices. Recordings with seeks, < 60% coverage, or tracks outside 60 s–15 min are automatically discarded.
  - **Native Sharing (Export / Import):** Export individual profiles or your entire library as clean `.luma` files via native Windows dialogs to share with other users, or import community profiles directly.
- **Zero Hour Celebration Mode & Multi-Monitor Overlay:** Scheduled, absolute-priority lighting override for New Year's Eve, midnight countdowns, or custom events—complete with a configurable countdown pulse, celebration presets (`NewYearFireworks`, `EpicBurst`, `GoldenCascade`, `StrobeFinale`), post-show actions, and a 10 s test trigger.
  - **Pre-Created Multi-Monitor Fullscreen Overlay:** Uses borderless, pre-created hidden windows for secondary monitors (avoiding Windows WebView2 runtime deadlocks) toggled via `show()` / `hide()` to display a minimal Aether Editorial countdown across all connected screens simultaneously.
  - **60 FPS Millisecond Ramp & Finale Escalation:** Displays smooth `.000` milliseconds from `T-15 s`, scales up the countdown block with rhythmic per-second kicks and subtle background color breathing from `T-3 s` to `00:00`, and finishes with a GPU-light `<canvas>` editorial fireworks show (rockets, 1px shockwave frames, 3-ring tile bursts, and sub-bursts).
- **LAN Remote Control (Opt-In):** Control LumaFlow from your phone or another device on the local network via an embedded **Axum** HTTP/WebSocket server with opt-in **mDNS (`lumaflow.local`)** discovery, QR-code pairing, and PIN-based authentication.
- **Smart HSV Palette Enrichment:** Evaluates album cover hue spread and saturation. When artwork is monochromatic or washed out (< 45° hue spread), LumaFlow boosts saturation and generates complementary/triadic contrasts—especially in concert mode.
- **Concert-Grade `PAAAARTY` Mode:** High-contrast stage-lighting engine featuring symmetrical center bursts, dual BPM-synced sweep spotlights, and ~120–175 ms Gaussian blinder flashes on drops and strong beats.
- **Aether Editorial UI, i18n & GPU-First 60 FPS Visualizer:** Frameless Windows 11 window built for low GPU overhead—no chained `backdrop-filter: blur(...)`, no SVG refraction passes, and no per-frame `shadowBlur`. Features matte surfaces (`#08090c` / `#0f1117`), `tabular-nums` precision readouts, custom Aether DateTimePickers, full **Czech / English** localization (`src/i18n/`), a lightweight ambient gradient layer animated solely via `transform` and `opacity`, and a crisp `SpectrumCanvas` with cached gradients, DPR capped at `1.5`, and automatic `requestAnimationFrame` pausing when hidden.
- **Signed Auto-Updates:** Integrated Tauri v2 Updater with cryptographic signature verification fetching releases from GitHub Actions (`latest.json`).

---

## 🔌 Supported Hardware & Protocols

To achieve responsive performance without flooding local networks, LumaFlow uses the optimal protocol for each device type:

| Brand / Device | Protocol | Rate / Latency | Notes |
| :--- | :--- | :--- | :--- |
| **WLED / Gledopto** | **DDP** (UDP `4048`) | Up to **60 FPS** (< 5 ms) | Stateless real-time RGB streaming |
| **Philips Hue** | **Entertainment API v2** (DTLS/UDP `2100`) | High-speed real-time | Requires one-time Bridge link-button pairing (`clientkey`) & Entertainment Area |
| **Aqara** | **Home Assistant WebSocket API** | Rate-limited (1 cmd / 1.5–2 s) | Designed for smooth ambient/mood lighting to prevent Zigbee network congestion |
| **HyperX Alloy Origins** | **Native USB HID** (`hidapi`) | Up to **60 FPS** | No OpenRGB required; immediately releases the HID handle and restores onboard lighting when sync is turned off |

---

## 🏗 Architecture

LumaFlow strictly separates the UI from real-time processing to prevent jitter and dropped frames:

```text
LumaFlow/
├── src/                      # Vue 3 + TypeScript + Tailwind CSS v4 frontend (Aether Editorial UI)
│   ├── composables/          # State, audio telemetry, devices, party FX, updater
│   ├── i18n/                 # Czech & English localization (cs.ts, en.ts)
│   └── components/           # AmbientBackground, SpectrumCanvas, ZeroHourModal, ZeroHourOverlay, AetherDateTimePicker, NowPlayingCard, TrackProfilesModal, etc.
└── src-tauri/src/            # Rust backend (async Tokio tasks & dedicated threads)
    ├── audio.rs              # WASAPI Loopback capture, FFT, beat & onset detection
    ├── spotify.rs            # Windows SMTC metadata & album palette extraction
    ├── reccobeats.rs         # ReccoBeats API track-mood lookup & local cache
    ├── color.rs              # Shared RGB/HSV math & smart palette enrichment
    ├── ai_engine.rs          # Calibrated SongPhaseDirector, ONNX mood engine & MoodStabilizer
    ├── track_profile.rs      # .luma TrackProfile store, offline segmentation, look-ahead & SMTC whitelist
    ├── zero_hour.rs          # Zero Hour scheduler, celebration presets & overlay state
    ├── remote.rs             # Embedded Axum HTTP/WebSocket LAN remote, mDNS & PIN auth
    ├── effects.rs            # Standard & PAAAARTY concert effect generators
    ├── state.rs              # Shared app state & mode management
    └── drivers/
        ├── wled.rs           # DDP UDP driver (port 4048)
        ├── hue.rs            # Hue Entertainment API v2 DTLS driver (port 2100)
        ├── aqara.rs          # Home Assistant WebSocket driver with debouncing
        └── hyperx.rs         # Native USB HID driver with clean onboard release
```

---

## 🤝 Contributing & Proposing New Devices

Because we don't own every light strip, lamp, or RGB peripheral out there, **we have no way to personally test or verify drivers for hardware we don't have on hand**. Therefore, support for new devices is **purely a community-driven proposal/effort** — if you want to add your device, someone with access to the actual hardware will need to build and verify it.

You are very welcome to open a **Pull Request** (or use an **AI CLI** assistant to help scaffold a driver following the existing patterns in `src-tauri/src/drivers/`).

If you'd like to share a proposal or gather notes for anyone else who might want to pick it up, you can open a **GitHub Issue** using the [Device Support Request](https://github.com/ntfkamg/LumaFlow/issues/new?template=device_request.md) template and include:

- **Brand & exact model** (e.g., *Corsair K70 RGB Pro*, *Nanoleaf Shapes*, *Govee H6199*).
- **Connection type & protocol** (USB HID, Wi-Fi/LAN API, Bluetooth, Zigbee via Home Assistant, etc.).
- **USB Vendor ID / Product ID** *(for USB peripherals — found in Windows Device Manager → Details → Hardware Ids)*.
- **Control docs / existing libraries** (links to official API docs, OpenRGB/SignalRGB references, or GitHub repos if available).
- **Layout details** (e.g., ANSI/ISO keyboard layout, number of LED zones/pixels).

---

## 🙏 Acknowledgements

- **ReccoBeats API:** Used for optional initial track mood and audio feature lookup (with automatic local ONNX fallback when offline or unavailable).
- **Tauri**, **Vue 3**, **Axum**, **ONNX Runtime (`ort`)**, **`cpal`**, **`rustfft`**, and **`window-vibrancy`**, which power the core app.