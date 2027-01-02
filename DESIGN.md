# Folio — Local-First Meeting Note Taker Specification

## 1. Product Vision & Overview
**Folio** is a local-first, cross-platform (**Windows** & **macOS**) desktop meeting note taker built with **Tauri v2 (Rust)** and **React + TypeScript**. It captures system audio and microphone streams simultaneously without bots, transcribes and diarizes speakers locally or via cloud APIs (Google Gemini or OpenAI-compatible audio endpoints), generates rolling live notes during calls, and merges rough handwritten notes with the transcript using local or cloud LLMs into clean, searchable Markdown notes.

---

## 2. Core Architecture & Tech Stack
- **Desktop Shell:** Tauri v2 (`src-tauri/src/lib.rs`), system tray (`main-tray` with show, toggle-recording, and quit actions), an always-on-top frameless transparent secondary Mini Call Pill window (`label: "call-pill"`, `src-tauri/src/call_pill.rs`, `src-tauri/capabilities/call-pill.json`), native asset protocol, and an embedded loopback-only HTTP/1.1 Range server (`audio/server.rs`) for reliable `<audio>` playback and seeking in WKWebView and WebView2.
- **Frontend:** React 19 + TypeScript + Vite (code-split via `manualChunks` and `React.lazy` for modals/secondary views) + Tailwind CSS v4 + Lucide icons (`lucide-react`) + `react-markdown` + `remark-gfm`.
- **Database:** SQLite (`rusqlite` bundled, WAL mode with bounded read-only connection pool `MAX_READERS = 4`, foreign keys enabled) modularized in `src-tauri/src/db/` (schema v10) with tables `meetings` (with nullable `folder_id` FK `ON DELETE SET NULL` and `is_pinned` indexed by `idx_meetings_pinned`), `meeting_note_revisions` (capped at 20 snapshots per meeting with dedup and `"before_restore"` backups), `folders` (with nullable `default_template_id` FK `ON DELETE SET NULL`), `glossary_terms`, `speakers` (with `suggested_speaker_name`, `suggested_confidence`, `voice_embedding`), `voice_profiles`, `transcript_segments`, `templates`, `qa_messages`, `action_items`, `calendar_events`, `chunks` (with `embedding_model`, `embedding_dim`, plus `chunks_fts`), `sync_targets`, `meeting_sync_states`, `meeting_bookmarks`, `settings`, and **FTS5** full-text search (`meetings_fts`) indexing meeting titles, rough notes, enhanced notes, tags, and transcript text.
- **Audio Capture:**
  - **Windows:** **WASAPI** dual-stream capture (Render Loopback + Microphone Capture).
  - **macOS:** **CoreAudio (`cpal`)** microphone capture paired with a compiled Objective-C **ScreenCaptureKit** helper (`src-tauri/macos/sck_audio.m` -> `folio-sck-audio`, compiled via `clang` in `src-tauri/build.rs`) or optional virtual loopback devices (BlackHole, Loopback, Soundflower).
  - Both platforms write synchronized 16 kHz 16-bit Stereo WAV (`Left = Mic / "You"`, `Right = System / "Remote"`) and acquire an OS wake lock (`audio/wakelock.rs`) during active recording.
- **Audio Import:** Pure-Rust multi-format decoder via **Symphonia 0.6** + **symphonia-opus 0.1** (`audio/import.rs`) supporting WAV, MP3, FLAC, OGG, Opus, M4A, MP4, WebM, and MKV audio tracks normalized to 16 kHz mono 16-bit WAV with decode-before-insert, progress events, cancellation, multi-file pick, and drag-and-drop sequential GPU-safe batch queue—zero external `ffmpeg` install required.
- **Security & Privacy:** OS Keychain (`keyring`, service `folio-meeting-notes`) for API keys and OAuth secrets/tokens (`stt_api_key`, `llm_api_key`, `calendar_ics_url`, `calendar_google_tokens`, `calendar_google_client_secret`, `calendar_ms_tokens`, sync secrets); global and per-meeting **Strict Local-Only Mode** enforced in Rust (`security::enforce_network_policy`) blocking all non-loopback HTTP/HTTPS requests (including remote embeddings and calendar OAuth sync); comprehensive IPC path hardening (`security::validate_readable_import_path`, `security::validate_directory_setting`, backup write/read validation with exclusive `create_new(true)` temp files and symlink-safe atomic replacement, Rust-managed `pick_backup_folder` and derived backup filenames, Obsidian vault containment checks, and Rust-owned Save dialogs for exports); local-only speaker voiceprints stored exclusively in SQLite; subtle recording indicator in the window and system tray; local-only daily OS due-date reminders (`reminders.rs`); customizable cross-platform global shortcuts (`shortcuts.rs`, `tauri-plugin-global-shortcut` v2).

---

## 3. Audio, Playback & Meeting Detection Pipeline
1. **Dual-Stream Capture (`src-tauri/src/audio/capture.rs`):**
   - **Windows (WASAPI):** Captures microphone input and render loopback concurrently on dedicated threads. Handles silent WASAPI loopback streams by emitting zeroed frames so both channels stay strictly time-aligned.
   - **macOS (CoreAudio + ScreenCaptureKit):**
     - Microphone capture uses `cpal` and automatically reconnects on stream errors, >2.5 s stream stalls (e.g., Bluetooth HFP ↔ A2DP profile switches), or system default input device changes (when following the default mic). Emits `audio-capture-warning` after repeated failures.
     - System audio capture uses the embedded `folio-sck-audio` binary (compiled from `src-tauri/macos/sck_audio.m` during build via `clang` in `src-tauri/build.rs`), which streams framed mono Float32 PCM packets over stdout (`[b"FOLA", sample_rate: u32 LE, sample_count: u32 LE, samples: [f32 LE; sample_count]]`) parsed by `FolaPacketParser` into a `DynamicResampler` that re-initializes cleanly across sample-rate changes. Detects TCC permission denial (exit code `2` / `SCK_PERMISSION_DENIED`) and automatically restarts up to 8 times on unexpected exits. Alternatively, users can select a virtual loopback device (`BlackHole`, `Loopback`, `Soundflower`).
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
   - Paired with `AudioPlayerBar.tsx`: direct `<select>` playback speed control (`0.5×`–`2×`, persisted in `localStorage`), keyboard shortcuts (`[`, `]`, `Space`, `←`, `→`), `aria-valuetext`, inline `★` playback bookmark button beside the speed selector, `★` bookmark timeline pins, and a zero-decode coalesced speaker-colored speech timeline behind the native `<input type="range">` scrubber.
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
   - `stt/align.rs` aligns transcript segments to diarized turns by maximum temporal overlap (`remote_0` -> `Speaker 1`, `remote_1` -> `Speaker 2`, etc., or Gemini-identified speaker names) and merges chronologically with `"You"` segments from the mic channel. Speakers are persisted per meeting in SQLite, can be renamed inline, and display **talk-time percentages**, a proportional talk-ratio bar (`role="img"` + text `aria-label`), and a one-click **Copy** timestamped transcript button in `SpeakerControls.tsx`.
   - `stt/voiceprints.rs` dynamically loads `libsherpa-onnx-c-api` (`libloading`) with `3dspeaker_speech_eres2net_base_sv_zh-cn_3dspeaker_16k.onnx` to extract L2-normalized voice embeddings from clean non-overlapping turns (`>= 1.5 s`, fallback `>= 0.5 s` totaling `>= 1.5 s`), enrolling opt-in centroids on rename and auto-labeling (`>= 0.72`, margin `>= 0.08`) or surfacing 1-click suggestion chips (`0.55..0.72`, margin `>= 0.05`) across meetings. Voiceprints remain strictly local in SQLite and can be deleted individually or all at once in Settings → Privacy.
3. **Hardware Acceleration & Model Manager (`models/catalog.rs`, `models/manager.rs`):**
   - Detects NVIDIA GPU/VRAM via `nvidia-smi` and Apple Silicon (`macos` + `aarch64`) hardware to recommend the backend and default `stt_live_model` (`whisper-large-v3-turbo-q5_0` on >= 4 GB VRAM or Apple Silicon; `whisper-small` otherwise).
   - **Runtimes:** `runtime-whisper-cli` (installs `whisper-cpp` via Homebrew on macOS for Metal GPU, or selects the latest `ggml-org/whisper.cpp` Windows x64 CUDA/cuBLAS or CPU release zip with an in-app CPU-to-CUDA upgrade option) and `runtime-sherpa-onnx` (`k2-fsa/sherpa-onnx` macOS Universal2 / Windows x64 shared library release).
   - **Whisper Models:** `whisper-small` (~466 MB), `whisper-medium` (~1460 MB), `whisper-large-v3-turbo-q5_0` (~574 MB), `whisper-large-v3-turbo-q8_0` (~874 MB), `whisper-large-v3-q5_0` (~1081 MB), and `whisper-large-v3` (~3095 MB FP16).
   - **Diarization Models:** `diarization-seg` (Pyannote Segmentation 3.0 ONNX) and `diarization-emb` (3D-Speaker Embedding ONNX, reused for local speaker voiceprints).
   - **Offline Embedding Models:** `embed-multilingual-e5-small` (~236 MB F16 safetensors from `hale03/multilingual-e5-small-f16` with fallback to `intfloat/multilingual-e5-small`) executed on CPU via pure-Rust Candle (`llm/local_embed.rs`, `tokenizers` with pure-Rust `fancy-regex`).
4. **Languages & Custom Glossary (`src/lib/languages.ts`, `src-tauri/src/db/glossary.rs`):**
   - Per-meeting and default audio language (`auto`, `en`, `id`, `vi`, `es`, `fr`, `de`, `ja`, `ko`, `zh`) and summary output language (`same` or any of the 9 supported languages), plus optional `stt_prompt` vocabulary hints for mixed-language/domain terms.
   - Custom term glossary (`glossary_terms`): Unicode-safe char-index longest-first word-boundary replacer (optional case sensitivity) woven into live/post-meeting STT prompts (bounded ≤ 240 chars via `merge_glossary_into_prompt`), applied during transcription in `stt/pipeline.rs`, managed in `Settings → Transcription` (`GlossarySection.tsx`), and re-applicable retroactively via **Apply glossary** (`apply_glossary_to_meeting`).

---

## 5. Hybrid Note-Taking, Live Notes, Templates, Search & Ask AI
- **Granola-Style Hybrid Notes & Revision History:** Write rough bullet notes during a meeting inside the lightweight `EditorialMarkdownEditor` (auto-growing textarea, inline formatting toolbar, `Cmd/Ctrl+B`/`I`/`Shift+K`/`Shift+L`, smart list continuation, `Tab`/`Shift+Tab` indent/outdent, IME composition safety, and `Edit`/`Preview` toggle with clickable `[MM:SS]` chips); post-meeting **Enhance notes** snapshots prior non-empty `enhanced_notes` into `meeting_note_revisions` (deduplicated, capped at 20, restorable via `NoteHistoryPanel.tsx` with a `"before_restore"` safety snapshot) before merging rough notes + diarized transcript using a selected Markdown template. Original rough notes and enhanced notes remain independently accessible (`Enhanced`, `My notes`, `Split`).
- **Rolling Live Notes (`llm/live_notes.rs`, `llm/prompts.rs`):** While a meeting is actively recording and `live_notes_enabled` is true, a background worker periodically synthesizes new live transcript segments, rough notes, and the prior live summary snapshot into `enhanced_notes` (default interval `60` seconds; configurable in UI for `30`, `60`, `120`, or `180` seconds, clamped backend-side to `15..=600` s). Skips unchanged `(segment_count, manual_notes_len)` fingerprints and emits `live-notes-status`, `live-notes-updated`, and `llm-stream-chunk`.
- **Unified OpenAI-Compatible LLM Client (`llm/client.rs`):**
  - Supports local servers (**Ollama**, **LM Studio**, **`llama-server`**) and cloud endpoints (**OpenAI**, **Google Gemini** via `/v1beta/openai`, **OpenRouter**, **Groq**, **DeepSeek**, custom proxies) with live model discovery (`/models`) and SSE streaming (`llm-stream-chunk`).
- **Templates, Search & Q&A:**
  - 5 built-in templates (`General Meeting`, `Daily Standup`, `1:1 Check-in`, `Client / Discovery Call`, `Technical Design Review`) plus user-created custom Markdown templates. Built-in templates are immutable in `db/meetings.rs::upsert_template` and offer a `<details>` prompt viewer + **Duplicate** action in `TemplatesTab.tsx`; custom templates support full create/edit/delete.
  - Instant cross-meeting FTS5 search (`meetings_fts`), **Pinned meetings** (`meetings.is_pinned` + `idx_meetings_pinned`, sorted first in a `Pinned` sidebar group), **multi-select bulk actions** (`SidebarBulkBar.tsx` with bulk move-to-folder, bulk tagging, batch `.zip` export, and confirmed bulk delete protecting active recordings), color-coded **Folders/Series** (`folders` table + `meetings.folder_id` + optional `default_template_id` inherited by `create_meeting`, one-click folder `.zip` export, Unfiled bucket, inline sidebar CRUD, workspace picker, Command Palette quick actions), and hybrid semantic search (`library_qa.rs`): fuses BM25 + cosine vectors with strict `(embedding_model, embedding_dim)` isolation, controlled by `embedding_backend` (`"auto"` preferring local Candle `embed-multilingual-e5-small`, `"local"`, `"provider"`, `"off"`) plus one-click `"Re-index meetings"` emitting `reindex-progress`.
  - Key-moments bookmark manager (`KeyMomentsSection.tsx` in `TranscriptTab.tsx`) supporting timestamp jump-seeking, inline label edits (`update_meeting_bookmark`), and deletion.
  - One-click idempotent **meeting prep notes** from upcoming calendar events (`create_meeting_from_calendar_event` / `calendar::create_or_open_meeting_from_calendar_event`), surfaced in `EmptyWorkspace.tsx`, a collapsible `<details>` `Upcoming` section in `Sidebar.tsx`, and `CommandPalette.tsx`, pre-filling scheduled time, attendees, location, prior related meeting context/open action items, and inherited folder/template defaults.
  - Scoped single-meeting **"Ask AI"** Q&A chat stored in `qa_messages` and cross-meeting **"Ask Library AI"** with collapsible `LibraryFilter` controls (`folder_id` including `"__unfiled__"`, `tag`, `from_date`, `to_date`). Privacy boundaries (`local_only` / `strict_local_only`) and scope filters are both enforced **before** top-k truncation.

---

## 6. Storage, Retention & Export
- **Local Data Directory:**
  - **Windows:** `%APPDATA%\com.folio.meetnotetaker\`
  - **macOS:** `~/Library/Application Support/com.folio.meetnotetaker/`
  - Stores `folio.db` (SQLite), `recordings/` (`<meeting_id>.wav`), `models/` (`whisper/`, `diarization/`, `embeddings/`, `bin/whisper/`, `bin/sherpa/`), and `bin/folio-sck-audio` (macOS helper fallback extraction path).
- **Audio Retention:** Configurable policy applied on startup and/or after transcription (`keep_forever`, `30_days`, `7_days`, `after_transcription`).
- **Export, Backups & Obsidian Sync (`src-tauri/src/export.rs`, `src-tauri/src/backup.rs`):** Clean Markdown export with YAML frontmatter (`title`, `date`, `duration`, `local_only`, `speakers`, `tags`), Enhanced Notes, Rough Notes (`## My Rough Notes`), and Timestamped Transcript (`## Transcript`); self-contained offline Editorial HTML export (`render_meeting_html`, strict HTML escaping and safe `http`/`https` link validation, embedded Calm Editorial light paper & `@media print` CSS, zero external CDN requests); native **Print / Save as PDF…** portal sheet (`MeetingPrintSheet.tsx` via `window.print()`); timestamped transcript exports (`.srt`, `.vtt` with `-->` sanitized to `->`, and `.txt`) via `export_meeting_transcript`; and hardened batch **`.zip` archive export** (`export_meetings_bundle` / `write_validated_meetings_zip`) bundling Markdown or Editorial HTML files with case-insensitively deduplicated `YYYY-MM-DD <sanitized-title>.<md|html>` filenames. All five file-export IPC commands (`export_meeting_markdown`, `export_meeting_html`, `export_meeting_transcript`, `export_meeting_audio`, `export_meetings_bundle`) open native Save dialogs directly in Rust (`tauri_plugin_dialog::DialogExt`) rather than accepting raw webview `target_path` strings, and write/copy strictly through `validate_export_target_path` + `create_new(true)` sibling temp files with symlink rejection, extension allowlists, and atomic rename (`rename_export_temp` with Windows overwrite parity). Backups use Rust-picked `pick_backup_folder` + Rust-derived archive filenames, exclusive temp files, and symlink-safe atomic replacement (with Windows overwrite parity). Optional automatic sync on note updates/enhancements to a configured local Obsidian vault folder (`YYYY-MM-DD <sanitized-title>.md`) enforces canonical vault containment and symlink rejection.

---

## 7. Calm Editorial Design System
Configured in `src/styles/tokens.css` with `system`, `light`, and `dark` theme modes:
- **Light Theme:** `#FAF9F6` paper canvas, `#F1EFEA` sidebar, `#FFFFFF` elevated/surface, `#E3E0D8` hairline rules, `#1C2120` spruce-charcoal ink, `#5C6562` secondary ink, `#1F5E4B` botanical pine accent, `#C43E35` live recording indicator, `#9C6B19` warning accent.
- **Dark Theme:** `#161918` canvas, `#1C201E` sidebar, `#1F2422` surface, `#242A27` elevated, `#2B302E` hairline rules, `#ECEAE4` ink, `#9AA39F` secondary ink, `#58A88D` sage-pine accent, `#E05A50` live recording indicator, `#D4A14B` warning accent.
- **Typography:** `Newsreader` serif for meeting titles and headings, `Plus Jakarta Sans` / `Segoe UI Variable` for body and controls, `JetBrains Mono` strictly for timestamps (`04:12`), `68ch` max reading column width.

---

## 8. Codebase Architecture Overview
- **`src-tauri/src/`:**
  - `lib.rs`: Tauri app setup, system tray, `AppState`, reminder/shortcut/call-pill initialization, 6 h calendar sync loop (ICS + OAuth), and IPC registration.
  - `calendar.rs` & `calendar_oauth.rs`: ICS file/subscription sync, attendee speaker hints, idempotent prep-note creation (`format_prep_notes`, `create_or_open_meeting_from_calendar_event`), plus Google Calendar API v3 & Microsoft Graph `/me/calendarView` OAuth 2.0 Authorization Code + PKCE (S256) sync with loopback `127.0.0.1:0` listener, OS keychain tokens, auto-refresh, and source reconciliation.
  - `call_pill.rs`: Secondary always-on-top Mini Call Pill window lifecycle, positioning, visibility policy, and quick-jot resizing (paired with `src-tauri/capabilities/call-pill.json`).
  - `commands/`: modular IPC handlers (`mod.rs`, `meetings.rs`, `recording.rs`, `llm.rs`, `actions_calendar.rs`, `system.rs`).
  - `db/`: SQLite schema v10, WAL read-pool (`mod.rs`), `migrations.rs`, `settings.rs`, `meetings.rs` (pinning & transactional bulk ops), `revisions.rs`, `folders.rs`, `glossary.rs`, `voice_profiles.rs`, `action_items.rs`, `calendar.rs`, `chunks.rs`, `sync.rs`, `bookmarks.rs`, and `tests.rs`.
  - `security.rs`: Keychain credential access (`keyring`), `enforce_network_policy`, `validate_readable_import_path`, and `validate_directory_setting`.
  - `backup.rs`: Encrypted/plain backup archive creation, inspection, restore, and scheduled auto-backup with path validation and symlink-safe atomic writes.
  - `export.rs`: Markdown + YAML frontmatter renderer (excluding `dropped` action items), self-contained Editorial HTML renderer (`render_meeting_html`), `.srt`/`.vtt`/`.txt` transcript exporters (`render_transcript_srt`, `render_transcript_vtt`, `render_transcript_txt`), batch `.zip` archive exporter (`write_validated_meetings_zip`), `rename_export_temp`, and hardened Obsidian vault sync.
  - `reminders.rs`: Consolidated daily local OS due-date reminder evaluator and background worker.
  - `shortcuts.rs`: Cross-platform global OS hotkey registration and handler (`tauri-plugin-global-shortcut` v2).
  - `error.rs`: Unified `AppError` / `AppResult` types.
  - `audio/`: `capture.rs` (WASAPI / CoreAudio + ScreenCaptureKit, `CaptureReaderConfig`, `as_chunks`), `resample.rs` (sinc resampler, HPF, VAD, speech spans), `import.rs` (`symphonia 0.6` + `symphonia-opus 0.1`), `server.rs` (HTTP Range playback server), `wakelock.rs`, and `meeting_detect.rs`.
  - `stt/`: `pipeline.rs` (live & post-meeting glossary prompt enrichment and auto-replace), `whisper_server.rs`, `local_whisper.rs`, `gemini.rs`, `openai_compat.rs`, `diarization.rs`, `voiceprints.rs` (offline speaker memory via `libloading` over `sherpa-onnx`), and `align.rs`.
  - `llm/`: `client.rs`, `prompts.rs`, `live_notes.rs`, `local_embed.rs` (pure-Rust Candle Multilingual E5 Small), and `library_qa.rs` (hybrid BM25 + embeddings, strict model/dim isolation, `LibraryFilter` pre-truncation scoping + privacy filtering, debounced `ChunkRebuildManager`, `reindex_all_meetings`).
  - `sync/`: `mod.rs`, `notion.rs`, `notion_blocks.rs` (native `to_do` blocks + section deduplication), and `webhook.rs`.
  - `models/`: `catalog.rs` and `manager.rs`.
- **`src-tauri/macos/sck_audio.m`:** Standalone Objective-C ScreenCaptureKit audio capture helper compiled via `clang` by `src-tauri/build.rs` on macOS.
- **`src/`:** `App.tsx` (lazy-loads modals & secondary views via `React.lazy` + `Suspense`), `types/index.ts`, `lib/tauri.ts`, `lib/languages.ts`, `lib/markdownEditor.ts`, `useAppBootstrap.ts`, `useMeetingActions.ts`, `useLlmActions.ts`, `useAudioImportQueue.ts`, `useMeetingExports.ts`, `useTauriEvents.ts`, `styles/tokens.css`, `styles/app.css` (includes `.folio-timeline-range` slider styles and `.folio-native-dialog` rules), and `components/` (`Sidebar.tsx`, `SidebarBulkBar.tsx`, `SidebarFolders.tsx`, `ShortcutsModal.tsx` native `<dialog>` cheatsheet, `MeetingWorkspace.tsx`, `ActionItemsWorkspace.tsx`, `CallPillApp.tsx`, `CommandPalette.tsx`, `RightDrawer.tsx`, `RecordingBar.tsx`, `AudioPlayerBar.tsx`, `SettingsModal.tsx`, `ModelManagerModal.tsx`, `OnboardingWizard.tsx`, `MeetingDetectedBanner.tsx`, `drawer/AskAiTab.tsx`, `drawer/KeyMomentsSection.tsx`, `drawer/SpeakerControls.tsx`, `settings/PrivacyTab.tsx`, `settings/TemplatesTab.tsx`, `settings/SttSection.tsx`, `settings/GlossarySection.tsx`, `settings/LlmSection.tsx`, `settings/CalendarTab.tsx`, and `workspace/` including `EditorialMarkdownEditor.tsx`, `ExportMenu.tsx`, `MeetingPrintSheet.tsx`, `NoteHistoryPanel.tsx`, `WorkspaceMetadata.tsx`).

---

## 9. Audio Import — Decision Record (Implemented, Wave 1 `W1-1`)

> **Status: Implemented (Wave 1 `W1-1`).** See `docs/p2-p3-specs.md` for Wave 1–3 specifications, `docs/wave-4-specs.md` for Wave 4 specifications, `docs/wave-5-specs.md` for Wave 5 specifications, and `docs/wave-6-specs.md` for Wave 6 specifications.

### 9.1 Shipped implementation
- **Decoder (`src-tauri/src/audio/import.rs`):** Pure-Rust `symphonia 0.6` + `symphonia-opus 0.1` (`OpusDecoder` registered at `Tier::Fallback`) decoding WAV, MP3, FLAC, OGG, Opus, M4A, MP4, WebM, and MKV tracks to 16 kHz mono 16-bit WAV with zero external `ffmpeg` install required.
- **Decode-before-insert (`src-tauri/src/commands/recording.rs`):** `import_audio_file` decodes into a temporary `<uuid>.tmp.wav` with pre-flight validation, throttled `audio-import-progress` events, and `AtomicBool` cancellation via `cancel_audio_import(job_id)`. Failed or cancelled imports delete partial WAV files and never create orphan meeting rows.
- **Multi-file & drag-and-drop queue (`src/useAudioImportQueue.ts`):** Multi-select file picker and Tauri v2 window drag-and-drop (`getCurrentWebview().onDragDropEvent`) enqueue files sequentially so GPU transcription never overlaps. `Sidebar.tsx` renders a compact Import Queue card with per-file progress and cancel controls.
- **Automated coverage:** Unit tests cover 48 kHz stereo WAV → 16 kHz mono, pure-Rust Opus decoding, corrupt-file cleanup, and mid-decode cancellation cleanup.

---

## 10. Notion Auto-Sync — Decision Record (Final)

> **Status: Final.** Accepted by the user on 2026-12-21 ("yes, accepted") after Q1–Q5 settled. Implementation completed (including native one-way Notion `to_do` blocks and section deduplication in Wave 1 `W1-3`).

### 10.1 Current state (verified in code, 2026-12-21)

Auto-sync already exists end-to-end; the report "I have to sync manually" therefore comes from a specific trigger/gate path, not a missing feature:

- **Per-target opt-in:** `SyncTarget.auto_sync` (`src-tauri/src/db/sync.rs`, DB default `1`); Settings → Sync & Integrations checkbox "Auto-sync when notes update" defaults **on** for new targets (`src/components/settings/SyncTab.tsx`). Manual sync (`sync_meeting_now`) ignores the toggle but requires the target enabled + tag-filter match.
- **Engine:** `SyncManager::schedule_auto_sync` / `sync_meeting_auto` (`src-tauri/src/sync/mod.rs`) fire only when: target enabled **and** `auto_sync` on, tag filter matches, enhanced notes non-empty (and during recording for live notes). Strict-local / per-meeting `local_only` yields `skipped_local`; content-hash dedup skips unchanged notes; failures retry with backoff (max 5).
- **Trigger points:** manual Enhance (`enhance_meeting_notes`); meeting edits to title/notes/tags or turning local-only off (`update_meeting`, 3 s debounce); speaker rename/merge (3 s debounce); transcript edits (`update_transcript_segment`); action item mutations (`add_action_item`, `update_action_item`, `delete_action_item`, 2 s debounce); live notes during recording; stop-recording (`schedule_sync_if_notes_exist`); retranscribe (`retranscribe_meeting`); and post-meeting automation (`src-tauri/src/stt/pipeline.rs`).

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

- `src-tauri/src/llm/live_notes.rs` + its spawn site in `src-tauri/src/commands/recording.rs`: schedule auto-sync after each live-notes write that lands during recording.
- `src-tauri/src/sync/mod.rs`: allow the *auto* path during `recording` (manual/`force` semantics unchanged); existing gates stay — `enabled`, `auto_sync`, tag filter, non-empty notes, strict-local/local-only → `skipped_local`, content-hash dedup, in-flight guard, retry backoff.
- `src-tauri/src/commands/recording.rs` / `meetings.rs` / `actions_calendar.rs`: `retranscribe_meeting` passes the sync manager; `update_transcript_segment` and action-item mutations schedule auto-sync.
- `src-tauri/src/sync/notion_blocks.rs` & `notion.rs`: render structured `ActionItem` rows as native one-way `to_do` blocks and strip duplicate Markdown `## Action Items` sections.
- `src/components/workspace/SyncPopover.tsx`: copy reflects live auto-sync behavior.
- Rust tests for the above in `src-tauri/src/sync/mod.rs` and `src-tauri/src/sync/notion.rs`.

**Out of scope:** removing/ignoring the per-target Auto-sync toggle (Q1-B rejected); a coalescing timer beyond the live-notes interval (Q3-B rejected); new failure notifications/toasts (Q4-B/C rejected); bidirectional Notion webhook sync; webhook behaviour changes.

**Done means:**

- [x] Automated Rust tests: recording-state live auto-sync fires for an Auto-sync target; toggle-off, tag-mismatch, and local-only targets still skip during recording; unchanged notes dedup; native `to_do` block rendering and duplicate section stripping.
- [x] `cargo test --manifest-path src-tauri/Cargo.toml` green; `npm run typecheck` and `npm run build` green.
- [ ] User live check: real recording, live notes on, Auto-sync checked on the Notion target — page updates mid-meeting and again after stop.
- [x] This section accepted → Final.

**Constraints / risks:** each mid-meeting sync rewrites the Notion page's blocks (existing page-target behaviour); in-flight guard + debounce prevent overlap, but collaborators may briefly see partial notes — inherent to Q1-C. Live-notes interval (≥30 s) bounds write frequency, well under Notion rate limits. Auto-sync checkbox state on the user's existing target is unconfirmed (Q2); the live check requires it on.

**Non-goals:** syncing meetings with no generated notes; syncing local-only meetings; guaranteeing delivery after max retries (surfaced in Sync popover per Q4).
