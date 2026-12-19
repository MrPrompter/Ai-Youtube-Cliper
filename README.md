<div align="center">

# <img src="public/logo.png" width="40" align="absmiddle" alt="AI YouTube Cliper" /> AI YouTube Cliper

**Local-first, GPU-accelerated desktop studio for turning YouTube VODs, livestreams, and local recordings into ready-to-post clips on Windows.**

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Platform: Windows](https://img.shields.io/badge/Platform-Windows%2010%2F11-0078D4.svg)](#prerequisites)
[![GPU: NVENC / AMF / CUDA](https://img.shields.io/badge/GPU-NVENC%20%2F%20AMF%20%2F%20CUDA-76B900.svg)](#prerequisites)
[![Local-First](https://img.shields.io/badge/Privacy-Local--First-10B981.svg)](#why-local-first)

</div>

Built with **Tauri v2 + Rust + React + Python**, **AI YouTube Cliper** ingests YouTube streams/VODs and local audio or video files, generates streaming **English**, **Hinglish**, and **Hindi** transcripts, isolates streamer microphone commentary from in-game NPCs and cutscenes, scores highlight moments, lets you trim clips without duration caps, and exports GPU-encoded videos (`16:9`, `9:16`, `9:16 with Cam` with custom webcam crop, and `1:1`).

Designed from the ground up to stay within **<= 7 GB VRAM** and bounded host RAM by running GPU stages sequentially and unloading models cleanly between stages.

---

## Preview

![AI YouTube Cliper — Start Tab](assets/screenshots/start.png)

*Start tab: ingest YouTube URLs or local audio/video, pick your Whisper model and transcription language, and monitor live progress.*

---

## Why Local-First?

| Feature | AI YouTube Cliper (Local) | Typical Cloud Clippers |
| :--- | :--- | :--- |
| **Price** | Free & open source ([MIT](LICENSE)) | Monthly subscriptions or minute caps |
| **Privacy / Data** | 100% local on your Windows PC | Media uploaded to third-party servers |
| **Watermarks** | None | Often applied on free or starter tiers |
| **Webcam Crop** | Free-form 4-corner/4-edge crop & split-canvas (`9:16 with Cam`) | Fixed templates or limited framing |
| **Hinglish / Hindi** | Dedicated **English**, **Hinglish** (Roman), and **Hindi** (Devanagari) modes | Often English-only or prone to translation drift |
| **GPU Acceleration** | Local CUDA/DirectML Whisper + `h264_nvenc` / `h264_amf` export | Shared cloud queues |

---

## Key Capabilities

### 1. Streaming Transcription & English / Hinglish / Hindi Support
- **Sequential Whisper GPU Pipeline** (`workers/transcribe_worker.py`): Streams word- and segment-level timestamps in real time via `faster-whisper` (`CTranslate2`) across `large-v3-turbo` (default, ~6 GB VRAM), `large-v3` (~7 GB VRAM), and `small` (~2 GB VRAM), with fallbacks for `whisper-cli`, `optimum.onnxruntime`, and PyTorch Whisper.
- **English, Hinglish & Hindi Modes**: Uses dedicated prompts—Roman-script Hinglish prompt + Devanagari-to-Roman transliteration in **Hinglish** mode, and Devanagari prompt in **Hindi** mode—to prevent English translation drift and keep clip titles readable.
- **Cancellable Execution**: Stop active downloads, acoustic analysis, or transcription at any time with immediate process-tree termination and GPU memory cleanup.

### 2. Streamer Voice Isolation & Acoustic Peak Detection
- **Chunked Acoustic Peak Analysis** (`workers/peak_analyzer.py`, `src-tauri/src/core/audio_dsp.rs`): Computes stereo mid/side energy and speech-band FFT features on CUDA/ROCm, DirectML, or CPU within a strict **<= 512 MB RAM** ceiling.
- **Lightweight Voiceprint Brain** (`workers/speaker_brain.py`): Runs after Whisper unloads (**< 0.4 GB VRAM**, no Hugging Face token required) using a ~25 MB WeSpeaker ResNet34 ONNX model (`wespeaker_en_voxceleb_resnet34_LM.onnx`) combined with stereo Mono-Center L/R correlation. Persists channel voiceprints in `library/voiceprints/<channel_id>.json` to filter out in-game NPC dialogue and cutscenes.

### 3. Highlight Scoring, Unlimited Trimming & GPU Export
- **Quality-Gated Highlight Scorer** (`src-tauri/src/core/clip_scorer.rs`): Combines transcript hooks/arcs with acoustic spikes; `Find More Clips` enforces quality thresholds and transitions smoothly to `Custom Clips` when top candidates are exhausted.
- **Non-Destructive Unlimited Trimming** (`src/components/ClipCard.tsx`): No 60-second cap on `Start Trim` or `End Trim` sliders—controls span the full `[0, totalDuration]` media bounds with `-5s`/`+5s` nudges and `+30s` / `+1m` / `+2m` quick-extend buttons.
- **GPU-Only Hardware Export & Caption Studio** (`src-tauri/src/core/clip_exporter.rs`, `src/components/WebcamCropModal.tsx`, `src/components/CaptionPreviewModal.tsx`): Semaphore-bounded parallel FFmpeg hardware encoding (`h264_nvenc` / `h264_amf`) in `16:9`, `9:16`, `9:16 with Cam`, and `1:1`. Includes a free-form 4-corner/4-edge webcam crop selector with split-canvas height control (`yuv420p`, even dimensions, zero stretching) and an interactive caption preview/styling modal (editable cues, font size, bold, colors, background box, and vertical position).

### 4. Portable Library, Local Media Server & Auto Tool Setup
- **Fast Native Audio Download & Local Media Server** (`src-tauri/src/core/downloader.rs`, `src-tauri/src/media_server.rs`): Uses single-pass native `yt-dlp` (`--http-chunk-size 10M`, `--write-info-json`, automatic HTTP retry fallback) with live speed/ETA telemetry—avoiding YouTube throttling and double extraction round-trips. Serves cached audio (`/audio`) with byte-range seeking and cached YouTube thumbnails (`/thumb?id=...`).
- **Portable Session Library** (`src-tauri/src/core/library.rs`): Saves sessions under `library/<session_folder>/` (`meta.json`, `transcript.json`, `clips.json`, `custom_clips.json`, `thumbnail.jpg`, `audio.*`) so duplicate URLs or files reload instantly.
- **Silent Automatic External Tool Setup** (`src-tauri/src/core/bin_manager.rs`): Checks `<install_dir>/bin/` (falling back to `app_data_dir()/bin/` if needed) and `PATH` for `ffmpeg.exe`, `ffprobe.exe`, and `yt-dlp.exe`. Missing tools are downloaded automatically on launch with atomic `.part` verification and injected into child process `PATH`.
- **Dual Themes & Layouts**: Switch between **Vibe Mode** (aurora glass) and **Dark Mode** (`#09090B`), and between **Top Bar** and fixed **Left Corner List** layouts, styled with self-hosted `Inter` (`public/fonts/Inter.ttf`).

---

## Tabs

| Tab | Purpose |
| :--- | :--- |
| **Start** | URL / drag-and-drop / file ingestion (`+` Upload Audio or Video), model & language selector, live progress telemetry. |
| **Clips** | Carousel of auto-scored clips with selection, review badges, `Find More Clips`, language `Reprocess Audio`, trimming, Caption toggle + live preview studio, and `Clip It` export. |
| **Custom Clips** | Per-session manual clip studio (`custom_clips.json`) with timestamp parser, `.txt` import, and full `ClipCard` parity. |
| **Transcript** | Interactive & plain-text transcript viewer with click-to-seek audio, search, and `.txt` / `.srt` export. |
| **Storage** | Disk usage breakdown, `Reveal Folder`, cached YouTube thumbnails, and session `Load` / `Unload` / `Delete`. |
| **Settings** | Theme & layout toggles, thumbnail toggle, `Update App` (`MrRuster/Ai-Youtube-Clipper` releases + `yt-dlp`), `Verify Engine`, `Copy Diagnostics`, live CMD log feed, and detected issues. |

Global shortcuts (when not typing in an input):
- `Space` — Play / pause loaded audio
- `Left` / `Right` — Navigate clips in carousel views

---

## Prerequisites

- **OS**: Windows 10 / 11 (x64) with Microsoft Edge WebView2 Runtime
- **GPU**: <= 7 GB VRAM budget (NVIDIA CUDA recommended for `float16` Whisper + `h264_nvenc`; AMD DirectML / `h264_amf` and CPU `int8` fallbacks supported for transcription/analysis)
- **Runtimes & Toolchains**:
  - **Node.js 20+**
  - **Rust** toolchain (2024 edition)
  - **Python 3.11+** with packages from [`requirements.txt`](requirements.txt)
- **External CLI Tools** (`ffmpeg.exe`, `ffprobe.exe`, `yt-dlp.exe`): Auto-downloaded silently into portable `bin/` on app launch if not already on `PATH`.

---

## Getting Started (Development)

### 1. Install Dependencies
```powershell
npm install
pip install -r requirements.txt
```
> **GPU tip:** For NVIDIA CUDA acceleration in `peak_analyzer.py` / fallback Whisper paths, install PyTorch with CUDA enabled (e.g., `pip install torch --index-url https://download.pytorch.org/whl/cu124`) and optionally `onnxruntime-gpu`.

### 2. Run in Dev Mode
Double-click **`launch.bat`** in the repository root, or run from PowerShell:
```powershell
npm run tauri dev
```

---

## Verification & Production Build

- **Frontend typecheck & bundle**:
  ```powershell
  npm run build
  ```
- **Rust unit tests**:
  ```powershell
  cargo test --manifest-path src-tauri\Cargo.toml
  ```
- **Python syntax check**:
  ```powershell
  python -m py_compile workers\transcribe_worker.py workers\peak_analyzer.py workers\speaker_brain.py
  ```
- **Production Windows NSIS installer (`.exe`)**:
  Bundling is enabled (`"bundle": { "active": true, "targets": ["nsis"] }` in `src-tauri/tauri.conf.json`). Build the setup `.exe` with:
  ```powershell
  npm run tauri build
  ```
  Output: `src-tauri\target\release\bundle\nsis\AI-YouTube-Clipper_<version>_x64-setup.exe`

---

## Architecture Overview

- `src-tauri/src/` — Rust Tauri v2 backend (`lib.rs`, `models.rs`, `logger.rs`, `media_server.rs`, and `core/`: `downloader.rs`, `bin_manager.rs`, `whisper_worker.rs`, `audio_dsp.rs`, `clip_scorer.rs`, `clip_exporter.rs`, `exporter.rs`, `library.rs`)
- `src/` — React + TypeScript + Tailwind CSS + Framer Motion UI (`App.tsx`, `types.ts`, `components/`, `hooks/`, `utils/`)
- `workers/` — Python GPU/ONNX workers (`transcribe_worker.py`, `peak_analyzer.py`, `speaker_brain.py`)

---

## Credits & Open-Source Attributions

- **License**: **AI YouTube Cliper** is licensed under the **MIT License** — see [`LICENSE`](LICENSE).
- **WeSpeaker ResNet34 ONNX (`wespeaker_en_voxceleb_resnet34_LM.onnx`)**: Speaker embedding model created by **WeSpeaker** (`wenet-e2e/wespeaker`) and packaged in ONNX format by **`k2-fsa/sherpa-onnx`** (`https://github.com/k2-fsa/sherpa-onnx`). Pretrained weights are downloaded on demand and used unmodified under **CC BY 4.0** (`https://creativecommons.org/licenses/by/4.0/`) and **Apache-2.0** (`https://www.apache.org/licenses/LICENSE-2.0`). Upstream authors do not endorse or sponsor this project.
- **Full Third-Party Notices**: All Rust crates, npm packages, Python libraries, external CLI tools (`FFmpeg` / `FFprobe`, `yt-dlp`), Whisper models, and the `Inter` typeface are documented in [`THIRD_PARTY_NOTICES.txt`](THIRD_PARTY_NOTICES.txt).
