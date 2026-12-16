# Folio — Local-First Meeting Note Taker

Folio is a local-first desktop meeting note taker built with **Tauri v2 (Rust)** and **React + TypeScript**. It captures your microphone and system audio simultaneously without bots, runs local or 3rd-party transcription with multi-speaker diarization, and merges your rough meeting notes with the transcript using local or cloud LLMs.

---

## Features
- **Dual-Stream Audio Capture:** Records synchronized 16 kHz stereo WAV (`Left = Mic / "You"`, `Right = System / "Remote"`) on both **Windows (WASAPI)** and **macOS (CoreAudio + ScreenCaptureKit)**.
- **Audio/Video File Import:** Pure-Rust decoding via Symphonia (WAV, MP3, FLAC, OGG, M4A, MP4) — no `ffmpeg` installation required.
- **Hybrid Transcription & Day-1 Diarization:** Live VAD-chunked streaming pass plus post-meeting high-accuracy transcription (`whisper.cpp` or OpenAI-compatible Audio API) and local `sherpa-onnx` speaker diarization (`pyannote-segmentation-3-0` + `3dspeaker`).
- **Granola-Style Hybrid Notes & Templates:** Jot rough bullets during calls, then merge rough notes + diarized transcript into structured Markdown using built-in or custom templates.
- **Local & Cloud LLMs + Ask AI:** Connects to **Ollama**, **LM Studio**, **`llama-server`**, **OpenAI**, **OpenRouter**, **Groq**, **DeepSeek**, or any OpenAI-compatible endpoint.
- **Search, Export & Privacy:** SQLite FTS5 instant search, OS Keychain (`keyring`) API key storage, global and per-meeting **Strict Local-Only Mode** (hard-blocks non-localhost network calls), Markdown export, and optional Obsidian vault auto-sync.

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

In Folio's **Models** manager, click **Install** on the Whisper runtime, Whisper model(s), and `sherpa-onnx` diarization runtime/models.

---

## Running on macOS (macOS 13+ / Apple Silicon & Intel)

Prerequisites:
- Xcode Command Line Tools (`xcode-select --install`)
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
2. Grant **Screen & System Audio Recording** permission (`NSScreenCaptureUsageDescription`) so Folio's `ScreenCaptureKit` helper can capture system meeting audio without virtual audio drivers. *(Alternatively, select BlackHole / Loopback in **Settings → Audio & Detection**.)*

---

## Privacy & Strict Local-Only Mode
- API keys are stored in the **OS Keychain** (Windows Credential Manager / macOS Keychain), never in SQLite.
- Enabling **Strict Local-Only Mode** (globally in Settings or per meeting) enforces a Rust-level network guard blocking all outbound HTTP calls except `localhost`, `127.0.0.1`, and `::1`.
