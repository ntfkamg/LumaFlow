<<<<<<< HEAD
# Tauri + Vue + TypeScript

This template should help get you started developing with Vue 3 and TypeScript in Vite. The template uses Vue 3 `<script setup>` SFCs, check out the [script setup docs](https://v3.vuejs.org/api/sfc-script-setup.html#sfc-script-setup) to learn more.

## Recommended IDE Setup

- [VS Code](https://code.visualstudio.com/) + [Vue - Official](https://marketplace.visualstudio.com/items?itemName=Vue.volar) + [Tauri](https://marketplace.visualstudio.com/items?itemName=tauri-apps.tauri-vscode) + [rust-analyzer](https://marketplace.visualstudio.com/items?itemName=rust-lang.rust-analyzer)
=======
# LumaFlow

**LumaFlow** is a standalone, low-latency desktop music visualizer and smart lighting controller for Windows 11. Built with **Tauri v2 (Rust + Vue 3)** and styled with a translucent **Liquid Glass** aesthetic, it synchronizes your **WLED / Gledopto**, **Philips Hue**, and **Aqara** lights directly with Spotify and system audio—no cloud delays or browser extensions required.

![License](https://img.shields.io/badge/license-AGPL--3.0-blue.svg)
![Platform](https://img.shields.io/badge/platform-Windows%2011-0078D6.svg)
![Tauri](https://img.shields.io/badge/Tauri-v2-FFC131.svg)
![Vue](https://img.shields.io/badge/Vue-3-4FC08D.svg)
![Rust](https://img.shields.io/badge/Rust-Backend-orange.svg)

---

## ✨ Features

* **Low-Latency Audio Engine (WASAPI Loopback):** Captures system audio directly from Windows using Rust (`cpal` + `rustfft`) without needing a microphone or virtual audio cables.
* **Native Spotify Integration (Zero OAuth):** Reads track metadata, playback state, and album artwork in real time via Windows **System Media Transport Controls (SMTC)** and extracts dominant color palettes automatically.
* **Local AI Mood Detection:** Analyzes audio energy, spectral features, and tempo locally to classify track atmosphere (*Energetic, Chill, Dark, Euphoric, Aggressive*). Uses a fast deterministic heuristic classifier out of the box with support for **ONNX Runtime (`ort`)** models.
* **Three Core Lighting Modes** (per zone or global):
  * **Auto (AI Mood & Music):** Combines local mood detection and album art palettes for dynamic effects and transitions.
  * **Bass Only:** Lights react strictly to sub-bass and bass energy (20–150 Hz).
  * **Static:** Locks a solid color (manual picker or extracted from the current album cover).
* **Authentic Liquid Glass UI:** Frameless Windows 11 window utilizing native Acrylic vibrancy (`window-vibrancy`), layered SVG refraction filters, and a hardware-accelerated 60 FPS HTML5 `<canvas>` visualizer.

---

## 🔌 Supported Hardware & Protocols

To achieve responsive performance without flooding local networks, LumaFlow uses the optimal protocol for each device type:

| Brand / Device | Protocol | Rate / Latency | Notes |
| :--- | :--- | :--- | :--- |
| **WLED / Gledopto** | **DDP** (UDP `4048`) | Up to **60 FPS** (< 5 ms) | Stateless real-time RGB streaming |
| **Philips Hue** | **Entertainment API v2** (DTLS/UDP `2100`) | High-speed real-time | Requires one-time Bridge link-button pairing (`clientkey`) & Entertainment Area |
| **Aqara** | **Home Assistant WebSocket API** | Rate-limited (1 cmd / 1.5–2 s) | Designed for smooth ambient/mood lighting to prevent Zigbee network congestion |

---

## 🏗 Architecture

LumaFlow strictly separates the UI from real-time processing to prevent jitter and dropped frames:

```text
LumaFlow/
├── src/                      # Vue 3 + TypeScript + Tailwind CSS v4 frontend
│   └── ...                   # Liquid Glass UI, device controls & 60 FPS <canvas>
└── src-tauri/src/            # Rust backend (async Tokio tasks & dedicated threads)
    ├── audio.rs              # WASAPI Loopback capture, FFT, beat detection
    ├── spotify.rs            # Windows SMTC metadata & album palette extraction
    ├── ai_engine.rs          # Heuristic / ONNX mood classifier
    ├── effects.rs            # Lighting effect generators
    ├── state.rs              # Shared app state & mode management
    └── drivers/
        ├── wled.rs           # DDP UDP driver (port 4048)
        ├── hue.rs            # Hue Entertainment API v2 DTLS driver (port 2100)
        └── aqara.rs          # Home Assistant WebSocket driver with debouncing
>>>>>>> a6dfb204493bbdc4143b2b60985f0acad2923ae6
