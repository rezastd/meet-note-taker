# Folio — Local-First Meeting Note Taker Specification

## 1. Product Vision & Overview
**Folio** is a local-first, cross-platform (Windows-first) desktop meeting note taker built with **Tauri v2 (Rust)** and **React + TypeScript**. It captures system audio and microphone streams without bots, transcribes and diarizes speakers locally or via 3rd-party OpenAI-compatible APIs, and merges rough handwritten notes with the transcript using local or cloud LLMs into clean, searchable Markdown notes.

---

## 2. Core Architecture & Tech Stack
- **Desktop Shell:** Tauri v2 (Rust backend, system tray + main window, native asset protocol for audio playback).
- **Frontend:** React 19 + TypeScript + Vite + Tailwind CSS v4 + Lucide icons + `react-markdown`.
- **Database:** SQLite (`rusqlite` bundled) with **FTS5** full-text search across meeting titles, rough notes, enhanced notes, and transcripts.
- **Audio Capture:** Windows **WASAPI** dual-stream capture (Render Loopback + Microphone Capture), written as synchronized 16 kHz 16-bit Stereo WAV (`Left = Mic / "You"`, `Right = System / "Remote"`). Cross-platform module boundaries ready for macOS CoreAudio / ScreenCaptureKit.
- **Audio Import:** Pure-Rust multi-format decoder via **Symphonia** (WAV, MP3, FLAC, OGG, M4A, MP4 audio tracks) normalized to 16 kHz mono WAV without requiring an external `ffmpeg` install.
- **Security & Privacy:** OS Keychain (`keyring`) for API keys; global and per-meeting **Strict Local-Only Mode** enforced in Rust (`enforce_network_policy`) blocking all non-localhost HTTP requests; subtle recording indicator in the window and system tray.

---

## 3. Audio & Meeting Detection Pipeline
1. **Dual-Stream Capture (`src-tauri/src/audio/capture.rs`):**
   - Captures microphone input and system loopback output concurrently on dedicated threads.
   - Handles WASAPI loopback silence gracefully by emitting zeroed frames when no system audio is playing so both channels stay strictly time-aligned.
   - Resamples both streams to 16 kHz mono float32 (`audio/resample.rs`), interleaves into 16 kHz stereo WAV, emits ~12 Hz `audio-level` events (`micLevel`, `systemLevel`, `elapsedSecs`), and pushes mono chunks through an energy-based `VadChunker` for live transcription.
2. **Meeting Detection (`src-tauri/src/audio/meeting_detect.rs`):**
   - Opt-in background monitor on Windows inspecting `HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone` for active (`LastUsedTimeStop == 0`) call apps (Zoom, Teams, Discord, Slack, Webex, or browsers).
   - Emits a subtle `meeting-detected` event and desktop notification with per-app cooldown.

---

## 4. Hybrid Transcription & Multi-Speaker Diarization
1. **Live Streaming Pass (`stt/pipeline.rs`):**
   - VAD-delimited speech chunks are transcribed in near real-time using either the local `whisper-cli` binary or the configured OpenAI-compatible Audio API.
   - Emits `transcript-segment` events live to the Transcript drawer (`pass = 'live'`).
2. **Post-Meeting High-Accuracy & Diarization Pass:**
   - Splits the stereo WAV into mono Mic (`"you"`) and System (`"remote"`) tracks (or uses the full mono track for imported files).
   - Runs high-accuracy transcription (`whisper-cli` or OpenAI-compatible Audio API with `verbose_json` timestamps).
   - Runs local multi-speaker diarization via managed **`sherpa-onnx`** (`pyannote-segmentation-3-0` + `3dspeaker` ONNX embeddings) on the remote/imported audio—no Python or Hugging Face token required.
   - `stt/align.rs` aligns transcript segments to diarized speaker turns by maximum temporal overlap (`remote_0` -> `Speaker 1`, `remote_1` -> `Speaker 2`, etc.) and merges chronologically with `"You"` segments from the mic channel.
   - Speakers are stored per-meeting in SQLite and can be renamed inline in the UI.
3. **Hardware Acceleration & Model Manager (`models/`):**
   - First-run onboarding wizard and in-app Model Manager detect NVIDIA GPU / VRAM via `nvidia-smi` (e.g., RTX 4050) and recommend appropriate Whisper GGML models (`whisper-small`, `whisper-medium`, `whisper-large-v3-turbo-q5_0`) plus diarization ONNX models and prebuilt runtime binaries (`whisper-cli`, `sherpa-onnx`), with CPU fallback.
4. **Languages:**
   - Multilingual auto-detect or manual language override per meeting; configurable summary output language.

---

## 5. Hybrid Note-Taking, Templates, Search & Ask AI
- **Granola-Style Hybrid Notes:** Write rough bullet notes during a meeting; post-meeting **Enhance notes** merges rough notes + diarized transcript using a selected Markdown template while keeping original rough notes and enhanced notes independently accessible (`Enhanced`, `My notes`, `Split`).
- **Unified OpenAI-Compatible LLM Client (`llm/client.rs`):**
  - Supports local servers (**Ollama**, **LM Studio**, **`llama-server`**) and 3rd-party endpoints (**OpenAI**, **OpenRouter**, **Groq**, **DeepSeek**, **Together**, custom proxies) with live model discovery (`/models`) and SSE streaming (`llm-stream-chunk`).
- **Templates & Q&A:**
  - 5 built-in templates (`General Meeting`, `Daily Standup`, `1:1 Check-in`, `Client / Discovery Call`, `Technical Design Review`) plus user-created custom Markdown templates.
  - Instant cross-meeting FTS5 search (`meetings_fts`).
  - Scoped single-meeting **"Ask AI"** Q&A chat stored in `qa_messages`.

---

## 6. Storage, Retention & Export
- **Local Data:** `%APPDATA%/com.folio.meetnotetaker/` (SQLite DB, recordings folder, managed binaries/models).
- **Audio Retention:** Configurable policy (`keep_forever`, `30_days`, `7_days`, `after_transcription`).
- **Export & Obsidian Sync:** Clean Markdown export with YAML frontmatter (`title`, `date`, `duration`, `speakers`, `tags`, `local_only`), Enhanced Notes, Rough Notes, and Timestamped Transcript. Optional automatic sync to a configured local Obsidian vault folder.

---

## 7. Calm Editorial Design System
- **Light Theme:** `#FAF9F6` paper canvas, `#F1EFEA` sidebar, `#E3E0D8` hairline rules, `#1C2120` spruce-charcoal ink, `#5C6562` secondary ink, `#1F5E4B` botanical pine accent, `#C43E35` live recording indicator.
- **Dark Theme:** `#161918` canvas, `#1C201E` sidebar, `#2B302E` hairline rules, `#ECEAE4` ink, `#9AA39F` secondary ink, `#58A88D` sage-pine accent, `#E05A50` live recording indicator.
- **Typography:** `Newsreader` serif for meeting titles and headings, `Plus Jakarta Sans` / `Segoe UI Variable` for body and controls, `JetBrains Mono` strictly for timestamps (`04:12`), `68ch` max reading column width.
