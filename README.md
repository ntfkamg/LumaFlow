# LumaFlow

**LumaFlow** is a standalone, low-latency desktop music visualizer and smart lighting controller for Windows 11. Built with **Tauri v2 (Rust + Vue 3)** and styled with a translucent **Liquid Glass** aesthetic, it synchronizes your **WLED / Gledopto**, **Philips Hue**, **Aqara**, and **HyperX Alloy Origins** devices directly with Spotify and system audio—no cloud delays or browser extensions required.

![License](https://img.shields.io/badge/license-AGPL--3.0-blue.svg)
![Platform](https://img.shields.io/badge/platform-Windows%2011-0078D6.svg)
![Tauri](https://img.shields.io/badge/Tauri-v2-FFC131.svg)
![Vue](https://img.shields.io/badge/Vue-3-4FC08D.svg)
![Rust](https://img.shields.io/badge/Rust-Backend-orange.svg)

---

## ✨ Features

- **Low-Latency Audio Engine (WASAPI Loopback):** Captures system audio directly from Windows using Rust (`cpal` + `rustfft`) without needing a microphone or virtual audio cables.
- **Native Spotify Integration (Zero OAuth):** Reads track metadata, playback state, and album artwork in real time via Windows **System Media Transport Controls (SMTC)** and extracts dominant color palettes automatically.
- **AI Light Director & `SongPhase` Detection:** Tracks short-term vs. long-term energy, beat density, and spectral features every ~250 ms to classify track structure (`Intro`, `Verse`, `BuildUp`, `Drop`, `Breakdown`, `Outro`) and dynamically choreograph effects in `EffectStyle::Auto`. Includes local mood classification with **ONNX Runtime (`ort`)** support.
- **Smart HSV Palette Enrichment:** Automatically evaluates album cover hue spread and saturation. When artwork is monochromatic or washed out (< 45° hue spread), LumaFlow boosts saturation and generates complementary/triadic contrasts—especially in concert mode.
- **Concert-Grade `PAAAARTY` Mode:** High-contrast stage-lighting engine featuring symmetrical center bursts, dual BPM-synced sweep spotlights, and ~120–175 ms Gaussian blinder flashes on drops and strong beats.
- **Authentic Liquid Glass UI & 60 FPS Visualizer:** Frameless Windows 11 window utilizing native Acrylic vibrancy (`window-vibrancy`), layered refraction filters, ambient reactive backdrop orbs, and a hardware-accelerated HTML5 `<canvas>` spectrum (`SpectrumCanvas`) with optical glow, peak-decay columns, and beat bloom.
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
├── src/                      # Vue 3 + TypeScript + Tailwind CSS v4 frontend
│   ├── composables/          # State, audio telemetry, devices, party FX, updater
│   └── components/           # AmbientBackground, GlassDock, DeviceGrid, SpectrumCanvas
└── src-tauri/src/            # Rust backend (async Tokio tasks & dedicated threads)
    ├── audio.rs              # WASAPI Loopback capture, FFT, beat detection
    ├── spotify.rs            # Windows SMTC metadata & album palette extraction
    ├── color.rs              # Shared RGB/HSV math & smart palette enrichment
    ├── ai_engine.rs          # SongPhase Light Director & heuristic/ONNX mood engine
    ├── effects.rs            # Standard & PAAAARTY concert effect generators
    ├── state.rs              # Shared app state & mode management
    └── drivers/
        ├── wled.rs           # DDP UDP driver (port 4048)
        ├── hue.rs            # Hue Entertainment API v2 DTLS driver (port 2100)
        ├── aqara.rs          # Home Assistant WebSocket driver with debouncing
        └── hyperx.rs         # Native USB HID driver with clean onboard release
```

---

## 🤝 Requesting Support for New Devices

Want to see your lights, LED strips, or peripherals supported in LumaFlow? Open a **GitHub Issue** in this repository using the [Device Support Request](https://github.com/ntfkamg/LumaFlow/issues/new?template=device_request.md) template and include:

- **Brand & exact model** (e.g., *Corsair K70 RGB Pro*, *Nanoleaf Shapes*, *Govee H6199*).
- **Connection type & protocol** (USB HID, Wi-Fi/LAN API, Bluetooth, Zigbee via Home Assistant, etc.).
- **USB Vendor ID / Product ID** *(for USB peripherals — found in Windows Device Manager → Details → Hardware Ids)*.
- **Control docs / existing libraries** (links to official API docs, OpenRGB/SignalRGB references, or GitHub repos if available).
- **Layout details** (e.g., ANSI/ISO keyboard layout, number of LED zones/pixels).
