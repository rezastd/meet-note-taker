# Folio by Za-Labs — Local-First Meeting Note Taker

Folio is a local-first, cross-platform desktop meeting note taker for **Windows** and **macOS**, built with **Tauri v2 (Rust)** and **React + TypeScript**. It captures your microphone and system audio simultaneously without bots, runs local or cloud transcription with multi-speaker diarization, and merges your rough meeting notes with the transcript using local or cloud LLMs.

---

## Features

- **Dual-Stream Audio Capture (Windows & macOS):** Records synchronized 16 kHz 16-bit stereo WAV (`Left = Mic / "You"`, `Right = System / "Remote"`).
  - **Windows:** Uses **WASAPI** capture and render loopback with silence padding to keep both channels strictly aligned.
  - **macOS:** Uses **CoreAudio (`cpal`)** for microphone capture and an in-process **ScreenCaptureKit** module (`src-tauri/macos/sck_audio.m`, compiled via `clang` in `src-tauri/build.rs`) for zero-driver system audio capture — or optional virtual loopback drivers (BlackHole, Loopback, Soundflower).
  - **Signal Quality & Resilience:** Stateful Blackman-windowed sinc resampling, an 80 Hz high-pass filter on microphone input, automatic mid-stream sample-rate adaptation and reconnect resilience for Bluetooth headset profile switches (HFP ↔ A2DP), and an automatic OS wake lock (`SetThreadExecutionState` on Windows, `caffeinate` on macOS) to prevent sleep during recordings.
- **Audio/Video File Import:** Pure-Rust decoding via **Symphonia** (WAV, MP3, FLAC, OGG, M4A, MP4) normalized to 16 kHz mono WAV — no `ffmpeg` installation required.
- **Local & Cloud Transcription + Multi-Speaker Diarization:**
  - **Local (`whisper.cpp` + `sherpa-onnx`):** Uses a persistent local `whisper-server` (with `whisper-cli` fallback) for fast live VAD captions and post-meeting VAD-segmented transcription (`<= 28 s` speech spans), hallucination filtering, optional custom vocabulary/context prompting, GPU acceleration (Apple Silicon Metal via Homebrew; NVIDIA CUDA/cuBLAS auto-detection on Windows with CPU fallback), 6 Whisper models (`whisper-small` up to full FP16 `whisper-large-v3`), and offline `sherpa-onnx` speaker diarization (`pyannote-segmentation-3-0` + `3dspeaker`).
  - **Google Gemini Audio:** Multimodal transcription and built-in speaker diarization via Gemini `generateContent`, automatically switching from inline base64 (`<= 12 MB`) to the resumable Gemini Files API for longer recordings (with remote file cleanup after inference).
  - **OpenAI-Compatible Audio APIs (OpenAI, Groq, custom):** Silence-aware chunking (~9–10 minute chunks safely under the 25 MB limit) with rolling prompt context and optional local `sherpa-onnx` diarization.
  - **Hybrid Live Captions:** Optionally force local Whisper for real-time captions while using a cloud STT provider for the final post-meeting pass.
- **Hybrid Notes, Live Auto-Notes & Templates:** Jot rough bullets during calls (`Enhanced`, `My notes`, and `Split` views), enable rolling **auto-updated live notes** during recording (default every 1 minute; configurable for 30s, 1m, 2m, or 3m), and synthesize notes with 5 built-in templates (`General Meeting`, `Daily Standup`, `1:1 Check-in`, `Client / Discovery Call`, `Technical Design Review`) or custom Markdown templates.
- **Local & Cloud LLMs + Ask AI:** Unified OpenAI-compatible client with `/models` discovery and SSE streaming supporting **Ollama**, **LM Studio**, **`llama-server`**, **OpenAI**, **Google Gemini**, **OpenRouter**, **Groq**, **DeepSeek**, and custom endpoints, plus scoped single-meeting **Ask AI** chat.
- **Multilingual Support:** Auto-detect / Match transcript plus **English**, **Bahasa Indonesia**, **Vietnamese**, **Spanish**, **French**, **German**, **Japanese**, **Korean**, and **Chinese**, with an optional vocabulary/context prompt for mixed-language or domain jargon (such as Bahasa Indonesia + English code-switching).
- **Playback, Meeting Detection, Search, Export & Privacy:**
  - Built-in loopback-only HTTP/1.1 Range server (`127.0.0.1`) for reliable `<audio>` playback and seeking in macOS WKWebView and Windows WebView2.
  - Non-intrusive background meeting detection for Zoom, Microsoft Teams, Discord, Slack, Webex, FaceTime (macOS), and browser calls (Windows).
  - SQLite **FTS5** instant search across titles, rough notes, enhanced notes, and transcripts.
  - Configurable audio retention (`keep_forever`, `30_days`, `7_days`, `after_transcription`), Markdown export with YAML frontmatter, and optional Obsidian vault auto-sync.

---

## Running on Windows

Prerequisites:
- [Node.js](https://nodejs.org/) (v20+)
- [Rust](https://rustup.rs/) (`stable-x86_64-pc-windows-msvc`)
- Visual Studio 2022 Build Tools (Desktop development with C++ / Windows SDK)

Install dependencies and launch from PowerShell (with `vcvars64.bat` initialized):

```powershell
npm install
cmd /c 'call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" && cd /d "%CD%" && npm run tauri dev'
```

In Folio's **Models** manager, click **Install** on the Whisper runtime (automatically selects the NVIDIA CUDA/cuBLAS build when an NVIDIA GPU is detected, with CPU fallback and in-app CUDA upgrade support), Whisper model(s), and `sherpa-onnx` diarization runtime/models.

---

## Running on macOS (macOS 13+ / Apple Silicon & Intel)

Prerequisites:
- Xcode Command Line Tools (`xcode-select --install`) — provides `clang` and Apple SDK headers, which automatically compile `src-tauri/macos/sck_audio.m` during the Tauri/Cargo build
- [Node.js](https://nodejs.org/) (v20+)
- [Rust](https://rustup.rs/)
- [Homebrew](https://brew.sh/) (recommended for `whisper-cpp` with Apple Silicon Metal acceleration)

```bash
npm install
brew install whisper-cpp   # or click Install on whisper.cpp CLI Runtime inside Folio's Models modal
npm run tauri dev
```

### macOS Permissions
When starting your first live recording on macOS:
1. Grant **Microphone** permission when prompted (`NSMicrophoneUsageDescription`).
2. Grant **Screen & System Audio Recording** permission (`NSScreenCaptureUsageDescription`) so Folio's in-process `ScreenCaptureKit` module can capture system meeting audio without virtual audio drivers. *(Alternatively, select BlackHole / Loopback / Soundflower in **Settings → Audio & Detection**.)*

> **Note for macOS local builds:** Unsigned `.app` bundles fail macOS TCC validation (`-3801`). Use `npm run build:mac` (or `npm run install:mac` to also install to `/Applications`), which signs the bundle with your Keychain certificate (preferring `Folio Local Dev`, `Apple Development`, or `Developer ID Application`, or ad-hoc `-` fallback). If an older broken permission entry is stuck in **System Settings → Privacy & Security → Screen & System Audio Recording**, remove **Folio** using the `−` button (or run `tccutil reset ScreenCapture com.folio.meetnotetaker`), then re-add/enable it and restart the app. For permissions to persist automatically across local rebuilds, create a self-signed Code Signing certificate named `Folio Local Dev` in Keychain Access.

---

## Build, Typecheck & Tests

```bash
# TypeScript typecheck
npm run typecheck

# Frontend unit tests (Vitest + Testing Library, jsdom)
npm test

# Frontend production build
npm run build

# Full Tauri desktop bundle build
npm run tauri build

# Rust backend unit tests
cargo test --manifest-path src-tauri/Cargo.toml
```

Pull requests and pushes to `main` run all of the above in CI
(`.github/workflows/ci.yml`): frontend typecheck/tests/build on Ubuntu, and
Rust tests on macOS and Windows.

---

## Packaging & Releases

### Local Builds
Build native installers on the target OS:

- **Windows (`.exe` NSIS & `.msi`):**
  ```powershell
  npm install
  cmd /c 'call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" && cd /d "%CD%" && npm run tauri build'
  ```
- **macOS (`.app` & `.dmg`):**
  ```bash
  npm install
  npm run build:mac      # signs bundle (uses Keychain cert or ad-hoc "-")
  npm run install:mac    # builds, signs, verifies, and installs to /Applications
  # Or for a universal Apple Silicon + Intel build:
  rustup target add aarch64-apple-darwin x86_64-apple-darwin
  npm run build:mac -- --target universal-apple-darwin
  ```
  `src-tauri/build.rs` automatically compiles `macos/sck_audio.m` and statically links it into the main `folio` binary using `src-tauri/tauri.macos.conf.json`.

### GitHub Actions Releases
Pushing a `v*` tag (or manually triggering the **Release** workflow) builds Windows and Universal macOS installers via `.github/workflows/release.yml` and creates a draft GitHub release.

To enable macOS signing and notarization in CI, configure these repository secrets:
- `APPLE_CERTIFICATE` (base64-encoded `.p12`)
- `APPLE_CERTIFICATE_PASSWORD`
- `APPLE_SIGNING_IDENTITY` (e.g. `Developer ID Application: ...`)
- `APPLE_ID`
- `APPLE_PASSWORD` (app-specific password)
- `APPLE_TEAM_ID`

---

## Data Storage & Privacy

- **Local Data Directory:**
  - **Windows:** `%APPDATA%\com.folio.meetnotetaker\`
  - **macOS:** `~/Library/Application Support/com.folio.meetnotetaker/`
  - Contains `folio.db` (SQLite + FTS5), `recordings/` (16 kHz WAV files), and `models/` (downloaded Whisper & `sherpa-onnx` runtimes/weights).
- **OS Keychain:** API keys (`stt_api_key`, `llm_api_key`) are stored in the **OS Keychain** via `keyring` (Windows Credential Manager / macOS Keychain), never in SQLite.
- **Strict Local-Only Mode:** Enabling **Strict Local-Only Mode** (globally in **Settings** or per meeting) enforces a Rust-level network guard (`enforce_network_policy`) that blocks all outbound HTTP/HTTPS requests except `localhost`, `127.0.0.1`, and `::1`.

---

## Project Layout

```text
.
├── src/                      # React 19 + TypeScript + Tailwind CSS v4 frontend
│   ├── components/           # Workspace, sidebar, drawer, recording bar, modals, onboarding
│   ├── lib/                  # Tauri IPC wrappers and language catalogs
│   └── styles/               # Editorial design tokens and app styles
├── src-tauri/                # Tauri v2 Rust backend
│   ├── macos/sck_audio.m     # In-process ScreenCaptureKit system audio capture (compiled on macOS)
│   └── src/
│       ├── audio/            # Dual capture, DSP/VAD, Symphonia import, Range server, wakelock, meeting detection
│       ├── llm/              # OpenAI-compatible SSE client, prompt builders, rolling live notes
│       ├── models/           # Hardware detection, model/runtime catalog, downloader & resolver
│       └── stt/              # Live/final pipeline, whisper-server, whisper-cli, Gemini, OpenAI-compat, sherpa-onnx, aligner
├── DESIGN.md                 # Architecture and design specification
└── README.md
```

For architectural and pipeline details, see [DESIGN.md](./DESIGN.md).
