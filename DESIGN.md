# Folio — Local-First Meeting Note Taker Specification

## 1. Product Vision & Overview
**Folio** is a local-first, cross-platform (**Windows** & **macOS**) desktop meeting note taker built with **Tauri v2 (Rust)** and **React + TypeScript**. It captures system audio and microphone streams simultaneously without bots, transcribes and diarizes speakers locally or via cloud APIs (Google Gemini or OpenAI-compatible audio endpoints), generates rolling live notes during calls, and merges rough handwritten notes with the transcript using local or cloud LLMs into clean, searchable Markdown notes.

---

## 2. Core Architecture & Tech Stack
- **Desktop Shell:** Tauri v2 (`src-tauri/src/lib.rs`), system tray (`main-tray` with show, toggle-recording, and quit actions), native asset protocol, and an embedded loopback-only HTTP/1.1 Range server (`audio/server.rs`) for reliable `<audio>` playback and seeking in WKWebView and WebView2.
- **Frontend:** React 19 + TypeScript + Vite + Tailwind CSS v4 + Lucide icons (`lucide-react`) + `react-markdown` + `remark-gfm`.
- **Database:** SQLite (`rusqlite` bundled, WAL mode, foreign keys enabled) in `src-tauri/src/db.rs` with tables `meetings`, `speakers`, `transcript_segments`, `templates`, `qa_messages`, `settings`, and **FTS5** full-text search (`meetings_fts`) indexing meeting titles, rough notes, enhanced notes, and transcript text.
- **Audio Capture:**
  - **Windows:** **WASAPI** dual-stream capture (Render Loopback + Microphone Capture).
  - **macOS:** **CoreAudio (`cpal`)** microphone capture paired with a compiled Swift **ScreenCaptureKit** helper (`src-tauri/macos/sck_audio.swift` -> `folio-sck-audio`) or optional virtual loopback devices (BlackHole, Loopback, Soundflower).
  - Both platforms write synchronized 16 kHz 16-bit Stereo WAV (`Left = Mic / "You"`, `Right = System / "Remote"`) and acquire an OS wake lock (`audio/wakelock.rs`) during active recording.
- **Audio Import:** Pure-Rust multi-format decoder via **Symphonia** (`audio/import.rs`) supporting WAV, MP3, FLAC, OGG, M4A, and MP4 audio tracks normalized to 16 kHz mono 16-bit WAV without requiring an external `ffmpeg` install.
- **Security & Privacy:** OS Keychain (`keyring`, service `folio-meeting-notes`) for API keys (`stt_api_key`, `llm_api_key`); global and per-meeting **Strict Local-Only Mode** enforced in Rust (`security::enforce_network_policy`) blocking all non-loopback HTTP/HTTPS requests; subtle recording indicator in the window and system tray.

---

## 3. Audio, Playback & Meeting Detection Pipeline
1. **Dual-Stream Capture (`src-tauri/src/audio/capture.rs`):**
   - **Windows (WASAPI):** Captures microphone input and render loopback concurrently on dedicated threads. Handles silent WASAPI loopback streams by emitting zeroed frames so both channels stay strictly time-aligned.
   - **macOS (CoreAudio + ScreenCaptureKit):**
     - Microphone capture uses `cpal` and automatically reconnects on stream errors, >2.5 s stream stalls (e.g., Bluetooth HFP ↔ A2DP profile switches), or system default input device changes (when following the default mic). Emits `audio-capture-warning` after repeated failures.
     - System audio capture uses the embedded `folio-sck-audio` binary (compiled during build via `swiftc` in `src-tauri/build.rs`), which streams framed mono Float32 PCM packets over stdout (`[b"FOLA", sample_rate: u32 LE, sample_count: u32 LE, samples: [f32 LE; sample_count]]`) parsed by `FolaPacketParser` into a `DynamicResampler` that re-initializes cleanly across sample-rate changes. Detects TCC permission denial (exit code `2` / `SCK_PERMISSION_DENIED`) and automatically restarts up to 8 times on unexpected exits. Alternatively, users can select a virtual loopback device (`BlackHole`, `Loopback`, `Soundflower`).
   - **Stereo Mixer:** `spawn_stereo_mixer` interleaves mic (Left) and system (Right) 16 kHz channels into a 16-bit Stereo WAV, emits ~12.5 Hz (every 80 ms) `audio-level` events (`micLevel`, `systemLevel`, `elapsedSecs`), and feeds independent mic and system `VadChunker` instances.
2. **DSP & VAD (`src-tauri/src/audio/resample.rs`):**
   - Stateful Blackman-windowed sinc FIR `AudioResampler` prevents aliasing and chunk-boundary clicks.
   - First-order IIR `HighPassFilter` (80 Hz cutoff) removes DC offset and low-frequency rumble on microphone input.
   - Adaptive `VadChunker` for live streaming transcription: 300 ms pre-roll ring buffer, adaptive noise floor with hysteresis, 650 ms hangover, soft pause-seeking cut after 8 s, and hard 12 s cap splitting at the lowest-energy frame with a 200 ms overlap.
   - `extract_speech_spans` extracts non-silent speech spans (`<= 28 s`) for post-meeting local Whisper transcription so long silences do not trigger hallucinations.
3. **Recording Wake Lock (`src-tauri/src/audio/wakelock.rs`):**
   - Prevents system and display sleep while recording is active via `SetThreadExecutionState` (`ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED`) on Windows and `/usr/bin/caffeinate -i -d -w <pid>` on macOS.
4. **Localhost Audio Playback Server (`src-tauri/src/audio/server.rs`):**
   - Binds an ephemeral loopback-only TCP listener (`127.0.0.1:0`) secured with a per-session UUID path token (`/audio/<token>/<meeting_id>.wav`).
   - Implements `GET`, `HEAD`, `OPTIONS`, `Accept-Ranges: bytes`, and RFC 7233 single-range `206 Partial Content` / `416 Range Not Satisfiable` responses so WKWebView (macOS) and WebView2 (Windows) can play and seek WAV recordings reliably.
5. **Meeting Detection (`src-tauri/src/audio/meeting_detect.rs`):**
   - Opt-in background monitor polling every 5 s with a 10-minute (600 s) per-app cooldown while not already recording:
     - **Windows:** Inspects `HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone\NonPackaged` for active (`LastUsedTimeStart > 0` and `LastUsedTimeStop == 0`) call apps (Zoom, Microsoft Teams, Discord, Slack, Webex, Google Meet, Chrome, Edge, Firefox).
     - **macOS:** Checks active audio hardware/coreaudiod assertions via `ioreg -r -c IOAudioEngine` and `pmset -g assertions`, cross-referenced with running processes (`ps -axo comm`) for Zoom, Microsoft Teams, Discord, Slack, Webex, and FaceTime.
   - Emits `meeting-detected` (`appName`, `detectedAt`) to trigger the in-app detection banner.

---

## 4. Hybrid Transcription & Multi-Speaker Diarization
1. **Live Streaming Pass (`stt/pipeline.rs`, `stt/whisper_server.rs`):**
   - Consumes VAD-delimited speech chunks from mic and system channels in near real-time.
   - When local live STT is active (`live_stt_use_local = true`, `stt_provider = "local"`, or Strict Local-Only Mode), starts a persistent local `whisper-server` on an ephemeral `127.0.0.1` port (`WhisperServerHandle`) so the GPU/CPU model stays warm across chunks, falling back to `whisper-cli` if needed; otherwise routes chunks to the configured cloud STT provider.
   - Applies queue backpressure control, per-channel rolling 160-character prompt context combined with the user's `stt_prompt` vocabulary, persists `pass = 'live'` segments (`is_final = false`), and emits `transcript-segment` and `live-stt-status` events.
2. **Post-Meeting High-Accuracy & Diarization Pass (`stt/pipeline.rs`):**
   - Splits the stereo WAV into mono Mic (`"you"`) and System (`"remote"`) tracks (or uses the mono track for imported files).
   - Supports three STT backends:
     - **Local (`stt/local_whisper.rs`, `stt/whisper_server.rs`):** Runs `extract_speech_spans` (`<= 28 s`), transcribes via persistent `whisper-server` or `whisper-cli` with tuned flags (`-bs 5 -et 2.4 -lpt -1.0 -mc 64`, automatic GPU -> `--no-gpu` -> untuned fallback), and applies `filter_whisper_hallucination` (stripping non-speech tags, prompt echoes, English/Indonesian subtitle outros, and n-gram repetition loops). Releases the Whisper server before running local `sherpa-onnx` diarization (`pyannote-segmentation-3-0` + `3dspeaker`, `--clustering.threshold=0.5`) so no Python or Hugging Face token is required.
     - **Google Gemini Audio (`stt/gemini.rs`):** Sends audio to Gemini `generateContent` with a structured JSON `responseSchema` (`start_sec`, `end_sec`, `speaker`, `text`) for simultaneous transcription and speaker diarization. Uses inline base64 for WAVs `<= 12 MB` and the resumable Gemini Files API for larger recordings, deleting the uploaded remote file after inference.
     - **OpenAI-Compatible Audio API (`stt/openai_compat.rs`):** Splits long WAV tracks into silence-aware chunks (9-minute target, +/- 30 s lowest-RMS cut search, 10-minute / ~19.2 MB hard cap under the 25 MB upload limit), skips pure-silence chunks, threads trailing prompt context across chunks, falls back from `verbose_json` to `json` if unsupported, and retries transient `429`/`5xx` errors. Pairs with optional local `sherpa-onnx` diarization.
   - `stt/align.rs` aligns transcript segments to diarized turns by maximum temporal overlap (`remote_0` -> `Speaker 1`, `remote_1` -> `Speaker 2`, etc., or Gemini-identified speaker names) and merges chronologically with `"You"` segments from the mic channel. Speakers are persisted per meeting in SQLite and can be renamed inline.
3. **Hardware Acceleration & Model Manager (`models/catalog.rs`, `models/manager.rs`):**
   - Detects NVIDIA GPU/VRAM via `nvidia-smi` and Apple Silicon (`macos` + `aarch64`) hardware to recommend the backend and default `stt_live_model` (`whisper-large-v3-turbo-q5_0` on >= 4 GB VRAM or Apple Silicon; `whisper-small` otherwise).
   - **Runtimes:** `runtime-whisper-cli` (installs `whisper-cpp` via Homebrew on macOS for Metal GPU, or selects the latest `ggml-org/whisper.cpp` Windows x64 CUDA/cuBLAS or CPU release zip with an in-app CPU-to-CUDA upgrade option) and `runtime-sherpa-onnx` (`k2-fsa/sherpa-onnx` macOS Universal2 / Windows x64 release).
   - **Whisper Models:** `whisper-small` (~466 MB), `whisper-medium` (~1460 MB), `whisper-large-v3-turbo-q5_0` (~574 MB), `whisper-large-v3-turbo-q8_0` (~874 MB), `whisper-large-v3-q5_0` (~1081 MB), and `whisper-large-v3` (~3095 MB FP16).
   - **Diarization Models:** `diarization-seg` (Pyannote Segmentation 3.0 ONNX) and `diarization-emb` (3D-Speaker Embedding ONNX).
4. **Languages (`src/lib/languages.ts`):**
   - Per-meeting and default audio language (`auto`, `en`, `id`, `vi`, `es`, `fr`, `de`, `ja`, `ko`, `zh`) and summary output language (`same` or any of the 9 supported languages), plus optional `stt_prompt` vocabulary hints for mixed-language/domain terms.

---

## 5. Hybrid Note-Taking, Live Notes, Templates, Search & Ask AI
- **Granola-Style Hybrid Notes:** Write rough bullet notes during a meeting; post-meeting **Enhance notes** merges rough notes + diarized transcript using a selected Markdown template while keeping original rough notes and enhanced notes independently accessible (`Enhanced`, `My notes`, `Split`).
- **Rolling Live Notes (`llm/live_notes.rs`, `llm/prompts.rs`):** While a meeting is actively recording and `live_notes_enabled` is true, a background worker periodically synthesizes new live transcript segments, rough notes, and the prior live summary snapshot into `enhanced_notes` (default interval `60` seconds; configurable in UI for `30`, `60`, `120`, or `180` seconds, clamped backend-side to `15..=600` s). Skips unchanged `(segment_count, manual_notes_len)` fingerprints and emits `live-notes-status`, `live-notes-updated`, and `llm-stream-chunk`.
- **Unified OpenAI-Compatible LLM Client (`llm/client.rs`):**
  - Supports local servers (**Ollama**, **LM Studio**, **`llama-server`**) and cloud endpoints (**OpenAI**, **Google Gemini** via `/v1beta/openai`, **OpenRouter**, **Groq**, **DeepSeek**, custom proxies) with live model discovery (`/models`) and SSE streaming (`llm-stream-chunk`).
- **Templates, Search & Q&A:**
  - 5 built-in templates (`General Meeting`, `Daily Standup`, `1:1 Check-in`, `Client / Discovery Call`, `Technical Design Review`) plus user-created custom Markdown templates.
  - Instant cross-meeting FTS5 search (`meetings_fts`).
  - Scoped single-meeting **"Ask AI"** Q&A chat stored in `qa_messages`.

---

## 6. Storage, Retention & Export
- **Local Data Directory:**
  - **Windows:** `%APPDATA%\com.folio.meetnotetaker\`
  - **macOS:** `~/Library/Application Support/com.folio.meetnotetaker/`
  - Stores `folio.db` (SQLite), `recordings/` (`<meeting_id>.wav`), `models/` (`whisper/`, `diarization/`, `bin/whisper/`, `bin/sherpa/`), and `bin/folio-sck-audio` (macOS helper fallback extraction path).
- **Audio Retention:** Configurable policy applied on startup and/or after transcription (`keep_forever`, `30_days`, `7_days`, `after_transcription`).
- **Export & Obsidian Sync (`src-tauri/src/export.rs`):** Clean Markdown export with YAML frontmatter (`title`, `date`, `duration`, `local_only`, `speakers`, `tags`), Enhanced Notes, Rough Notes (`## My Rough Notes`), and Timestamped Transcript (`## Transcript`). Optional automatic sync on note updates/enhancements to a configured local Obsidian vault folder (`YYYY-MM-DD <sanitized-title>.md`).

---

## 7. Calm Editorial Design System
Configured in `src/styles/tokens.css` with `system`, `light`, and `dark` theme modes:
- **Light Theme:** `#FAF9F6` paper canvas, `#F1EFEA` sidebar, `#FFFFFF` elevated/surface, `#E3E0D8` hairline rules, `#1C2120` spruce-charcoal ink, `#5C6562` secondary ink, `#1F5E4B` botanical pine accent, `#C43E35` live recording indicator, `#9C6B19` warning accent.
- **Dark Theme:** `#161918` canvas, `#1C201E` sidebar, `#1F2422` surface, `#242A27` elevated, `#2B302E` hairline rules, `#ECEAE4` ink, `#9AA39F` secondary ink, `#58A88D` sage-pine accent, `#E05A50` live recording indicator, `#D4A14B` warning accent.
- **Typography:** `Newsreader` serif for meeting titles and headings, `Plus Jakarta Sans` / `Segoe UI Variable` for body and controls, `JetBrains Mono` strictly for timestamps (`04:12`), `68ch` max reading column width.

---

## 8. Codebase Architecture Overview
- **`src-tauri/src/`:**
  - `lib.rs`: Tauri app setup, system tray, `AppState`, and IPC command handlers.
  - `db.rs`: SQLite schema initialization, FTS5 indexing, CRUD, settings, and retention cleanup.
  - `security.rs`: Keychain credential access (`keyring`) and `enforce_network_policy` guard.
  - `export.rs`: Markdown + YAML frontmatter renderer and Obsidian vault sync.
  - `error.rs`: Unified `AppError` / `AppResult` types.
  - `audio/`: `capture.rs` (WASAPI / CoreAudio + ScreenCaptureKit), `resample.rs` (sinc resampler, HPF, VAD, speech spans), `import.rs` (Symphonia), `server.rs` (HTTP Range playback server), `wakelock.rs`, and `meeting_detect.rs`.
  - `stt/`: `pipeline.rs`, `whisper_server.rs`, `local_whisper.rs`, `gemini.rs`, `openai_compat.rs`, `diarization.rs`, and `align.rs`.
  - `llm/`: `client.rs`, `prompts.rs`, and `live_notes.rs`.
  - `models/`: `catalog.rs` and `manager.rs`.
- **`src-tauri/macos/sck_audio.swift`:** Standalone Swift ScreenCaptureKit audio capture helper compiled by `src-tauri/build.rs` on macOS.
- **`src/`:** `App.tsx`, `types.ts`, `lib/tauri.ts`, `lib/languages.ts`, `styles/tokens.css`, `styles/app.css`, and `components/` (`Sidebar.tsx`, `MeetingWorkspace.tsx`, `RightDrawer.tsx`, `RecordingBar.tsx`, `SettingsModal.tsx`, `ModelManagerModal.tsx`, `OnboardingWizard.tsx`, `MeetingDetectedBanner.tsx`).

---

## 9. Audio Import — Decision Record (Draft)

> **Status: Draft.** This section records the grilling interview for "add audio import feature". It becomes Final only on explicit user acceptance. Unresolved questions stay marked until settled.

### 9.1 Current state (verified in code, 2026-12-21)

Audio/video file import already exists end-to-end; it is not a greenfield feature:

- **Decoder:** `src-tauri/src/audio/import.rs` — `decode_audio_to_16k_mono_wav()` uses Symphonia (`features = ["all"]`) to decode WAV, MP3, FLAC, OGG, M4A, and MP4 audio tracks, downmixing to mono and resampling to 16 kHz 16-bit WAV with no `ffmpeg` dependency. Unit test covers 48 kHz stereo WAV → 16 kHz mono.
- **Command:** `import_audio_file` in `src-tauri/src/lib.rs` creates a meeting with `source_type = "import"`, title from the file stem, decodes to `recordings/<meeting_id>.wav`, sets status `transcribing`, and spawns the same post-meeting transcription pipeline used for live recordings.
- **UI:** `api.importAudioFile()` in `src/lib/tauri.ts` + `handleImportAudio` in `src/useMeetingActions.ts` (Tauri dialog, single file, extensions `wav/mp3/m4a/flac/ogg/mp4/webm`), wired to buttons in `Sidebar.tsx` and `EmptyWorkspace.tsx`.

Known gaps in the current implementation (candidates for enhancement, not yet decided):

- Single-file only: no multi-select, no drag-and-drop, no batch queue.
- No decode progress or cancel: decode is awaited inline before the meeting opens, with no importing state in the UI.
- No pre-flight validation (size/duration) and no duplicate-file detection.
- If decoding fails after the meeting row is created, an orphan meeting with no audio can remain.
- Stereo imports are downmixed to mono, so per-channel speaker separation (Mic/Remote) is lost; diarization carries speaker identity instead.

### 9.2 Settled decisions

- [x] **Q1 — Intent (settled): Verify and close.** The existing import is to be verified end-to-end; no enhancement or rebuild unless verification fails. A failure converts the work into a scoped fix for that failure only.

### 9.3 Unresolved decisions

- [ ] **Q2 — Verification depth:** Full format matrix (every dialog-offered format imported for real), code-level tests only, or one representative live import plus unit tests?
- [ ] **Q3 — Verification venue:** Automated decoder tests/fixtures run here, a manual in-app import by the user, or both?
- [ ] **Q4 — Done criteria:** What observable conditions close this (per-format decode → meeting → transcript evidence, existing test suites green, docs updated)?

### 9.4 Scope contract

_Not yet settled — to be fixed in writing once Q1–Q6 are answered and explicitly accepted by the user._

---

## 10. Notion Auto-Sync — Decision Record (Final)

> **Status: Final.** Accepted by the user on 2026-12-21 ("yes, accepted") after Q1–Q5 settled. Implementation still requires a separate explicit request.

### 10.1 Current state (verified in code, 2026-12-21)

Auto-sync already exists end-to-end; the report "I have to sync manually" therefore comes from a specific trigger/gate path, not a missing feature:

- **Per-target opt-in:** `SyncTarget.auto_sync` (`src-tauri/src/db.rs`, DB default `1`); Settings → Sync & Integrations checkbox "Auto-sync when notes update" defaults **on** for new targets (`src/components/settings/SyncTab.tsx`). Manual sync (`sync_meeting_now`) ignores the toggle but requires the target enabled + tag-filter match.
- **Engine:** `SyncManager::schedule_auto_sync` / `sync_meeting_auto` (`src-tauri/src/sync/mod.rs`) fire only when: target enabled **and** `auto_sync` on, tag filter matches, meeting status is not `recording`, enhanced notes non-empty. Strict-local / per-meeting `local_only` yields `skipped_local`; content-hash dedup skips unchanged notes; failures retry with backoff (max 5).
- **Trigger points today:** manual Enhance (`enhance_meeting_notes`, `src-tauri/src/lib.rs:857`); meeting edits to title/notes/tags or turning local-only off (`update_meeting`, 3 s debounce); speaker rename/merge (3 s debounce); stop-recording (`schedule_sync_if_notes_exist`) and the post-meeting automation that runs after auto-enhance + auto-title (`src-tauri/src/stt/pipeline.rs:996`) — this last path covers both recorded and imported meetings, since import spawns the same pipeline with a sync manager attached.
- **Known gaps (candidate causes of manual-only behaviour):**
  1. **Live notes during recording never auto-sync:** live-notes generation writes `enhanced_notes` mid-meeting, but the `status == "recording"` guard skips auto-sync; only manual sync works until recording stops and the final pass completes.
  2. **Manual retranscribe never auto-syncs:** `retranscribe_meeting` passes `sync_manager = None` and `allow_post_automation = false` (`src-tauri/src/lib.rs:770`).
  3. **Transcript-segment edits don't schedule sync** (`update_transcript_segment` syncs Obsidian only), so a Notion page can go stale after transcript/speaker fixes until another trigger fires.
  4. **User-side state the repo cannot show:** an existing target saved with Auto-sync off, a tag filter that doesn't match, or a local-only/strict-local meeting would each silently produce "manual only" behaviour.

### 10.2 Settled decisions

- [x] **Q1 — Meaning of "auto sync after automatic notes are generated" (settled): A + C.** (A) After the meeting finishes, auto-sync to targets with Auto-sync on, closing trigger gaps (retranscribe, transcript edits) so it fires reliably; per-target toggle, tag filters, and local-only/strict-local protection stay in force. (C) Additionally, during recording, sync as live notes update. B (ignore the toggle) rejected.
- [x] **Q2 — User's generation path (settled): live notes during recording.** This is gap #1 (§10.1): live-notes writes land while `status == "recording"`, where auto-sync is currently refused, leaving manual sync as the only mid-meeting option. Whether Auto-sync is currently checked on the user's existing Notion target was not confirmed; implementation keeps the toggle (Q1), so verification must confirm the live-sync path with the toggle on.
- [x] **Q3 — Live-sync cadence during recording (settled): A — sync on every live-notes write.** Live-notes interval (30 s–3 m, default 1 m) is the cadence; content-hash dedup skips unchanged notes, so no separate coalescing timer. Final post-meeting sync (Q1-A) still runs after stop/final pass.
- [x] **Q4 — Failure behaviour (settled): A — keep current behaviour.** Background retry with backoff (30 s → 2 m → 10 m → 30 m → 1 h, max 5), state visible in the Sync popover, no new notification/toast surface.
- [x] **Q5 — Done criteria (settled): A — automated tests + suites green + one live in-app check by the user.** Rust tests prove the new triggering behaviour; `cargo test` and frontend typecheck/build green; user confirms on a real recording (live notes on, Auto-sync checked) that the Notion page updates mid-meeting and again after stop. Live Notion verification cannot be done from the repo (token lives in the user's app keychain).

### 10.3 Unresolved decisions

_None — Q1–Q5 settled; §10.4 accepted by the user on 2026-12-21._

### 10.4 Scope contract

**Goal:** notes generated automatically during a recording sync to Notion automatically — mid-meeting as live notes update, and a final sync after stop — with no manual step, for targets with Auto-sync on.

**In scope (artifact boundary):**

- `src-tauri/src/llm/live_notes.rs` + its spawn site in `src-tauri/src/lib.rs`: schedule auto-sync after each live-notes write that lands during recording.
- `src-tauri/src/sync/mod.rs`: allow the *auto* path during `recording` (manual/`force` semantics unchanged); existing gates stay — `enabled`, `auto_sync`, tag filter, non-empty notes, strict-local/local-only → `skipped_local`, content-hash dedup, in-flight guard, retry backoff.
- `src-tauri/src/lib.rs`: `retranscribe_meeting` passes the sync manager instead of `None`; `update_transcript_segment` schedules auto-sync (closes §10.1 gaps #2–#3). Post-meeting automation, stop-recording, Enhance, and meeting-edit triggers already schedule and are unchanged except as needed by the recording-guard relaxation.
- `src/components/workspace/SyncPopover.tsx`: copy that currently says auto-sync waits for recording to finish / sync live notes manually.
- Rust tests for the above in `src-tauri/src/sync/mod.rs` (and callers as needed).

**Out of scope:** removing/ignoring the per-target Auto-sync toggle (Q1-B rejected); a coalescing timer beyond the live-notes interval (Q3-B rejected); new failure notifications/toasts (Q4-B/C rejected); Notion API/payload changes; webhook behaviour changes; §9 audio-import decisions (separate interview, still Draft).

**Done means:**

- [ ] Automated Rust tests: recording-state live auto-sync fires for an Auto-sync target; toggle-off, tag-mismatch, and local-only targets still skip during recording; unchanged notes dedup; retranscribe and transcript-edit paths schedule a sync.
- [ ] `cargo test --manifest-path src-tauri/Cargo.toml` green; `npm run typecheck` and `npm run build` green.
- [ ] User live check: real recording, live notes on, Auto-sync checked on the Notion target — page updates mid-meeting and again after stop.
- [x] This section accepted → Final.

**Constraints / risks:** each mid-meeting sync rewrites the Notion page's blocks (existing page-target behaviour); in-flight guard + debounce prevent overlap, but collaborators may briefly see partial notes — inherent to Q1-C. Live-notes interval (≥30 s) bounds write frequency, well under Notion rate limits. Auto-sync checkbox state on the user's existing target is unconfirmed (Q2); the live check requires it on.

**Non-goals:** syncing meetings with no generated notes; syncing local-only meetings; guaranteeing delivery after max retries (surfaced in Sync popover per Q4).
