# Folio by Za-Labs — Local-First Meeting Note Taker Specification & Guide

Folio is a local-first, cross-platform desktop meeting note taker for **Windows** and **macOS**, built with **Tauri v2 (Rust)** and **React 19 + TypeScript + Tailwind CSS v4**. It captures microphone and system audio simultaneously without bots, runs local or cloud transcription with multi-speaker diarization and offline speaker memory, merges rough notes with transcripts using local or cloud LLMs, and keeps your library organized, searchable, and exportable entirely on your machine.

---

## Features

- **Dual-Stream Audio Capture (Windows & macOS):** Records synchronized 16 kHz 16-bit stereo WAV (`Left = Mic / "You"`, `Right = System / "Remote"`).
  - **Windows:** **WASAPI** capture and render loopback with silence padding to keep both channels strictly aligned.
  - **macOS:** **CoreAudio (`cpal`)** microphone capture and an in-process **ScreenCaptureKit** module (`src-tauri/macos/sck_audio.m`, compiled via `clang` in `src-tauri/build.rs`) for zero-driver system audio capture — or optional virtual loopback drivers (BlackHole, Loopback, Soundflower).
  - **Signal Quality & Resilience:** Stateful Blackman-windowed sinc resampling, 80 Hz high-pass filter on mic input, Bluetooth headset profile-switch recovery (HFP ↔ A2DP), automatic OS wake lock (`SetThreadExecutionState` on Windows, `caffeinate` on macOS), and crash-safe WAV header repair.
- **Pure-Rust Multi-Format Audio Import:** Decodes WAV, MP3, FLAC, OGG, Opus, M4A, MP4, WebM, and MKV via **Symphonia 0.6** + `symphonia-opus` normalized to 16 kHz mono WAV — zero external `ffmpeg` required — with decode-before-insert validation, cancellation, multi-file selection, and window drag-and-drop sequential queuing.
- **Local & Cloud Transcription, Diarization & Custom Glossary:**
  - **Local (`whisper.cpp` + `sherpa-onnx`):** Persistent local `whisper-server` (with `whisper-cli` fallback), VAD-segmented post-meeting passes (`<= 28 s`), hallucination filtering, Apple Silicon Metal / NVIDIA CUDA acceleration (with CPU fallback), 6 Whisper models (`whisper-small` to FP16 `whisper-large-v3`), and offline `sherpa-onnx` speaker diarization.
  - **Local Speaker Voiceprints:** Offline L2-normalized speaker embeddings stored strictly in SQLite for automatic speaker labeling or 1-click suggestion chips across meetings (individual or bulk deletion in **Settings → Privacy**).
  - **Cloud STT & Hybrid Live Captions:** Google Gemini Audio (inline `<= 12 MB` and resumable Files API with cleanup) and OpenAI-compatible audio endpoints (OpenAI, Groq, custom) with silence-aware chunking and optional local Whisper live captions.
  - **Custom Term Glossary & Auto-Replace:** Define case-sensitive or case-insensitive Unicode-safe word-boundary replacements (`glossary_terms`) in **Settings → Transcription**, automatically woven into STT prompts (bounded) and applied during live/final transcription or retroactively via **Apply glossary** in the transcript panel.
- **Hybrid Notes, Rolling Live Notes & Action Items Inbox:**
  - `EditorialMarkdownEditor` with `Enhanced`, `My notes`, and `Split` views, **Note History** snapshots (`meeting_note_revisions`, capped at 20 with preview and `"before_restore"` safety snapshot), inline formatting shortcuts, clickable `[MM:SS]` timestamps, 5 built-in templates (prompt viewer & **Duplicate** to custom), editable custom Markdown templates, and rolling **auto-updated live notes** during recording (30 s, 1 m, 2 m, or 3 m).
  - Cross-meeting **Action Items Inbox** (`ActionItemsWorkspace`) with due dates, overdue/done filtering, click-through navigation, and consolidated daily local OS due-date reminders.
- **Folders/Series, Pinned Meetings, Bulk Actions, Tags, Hybrid Search & Scoped Library Ask AI:**
  - Pin important meetings to a top **Pinned** sidebar group (or toggle from workspace metadata and Command Palette) and enter **Select** mode (`SidebarBulkBar`) for bulk move-to-folder, bulk tagging, batch `.zip` export, and confirmed bulk delete (protecting active recordings).
  - Organize meetings into color-coded **Folders** (with inline create/rename/delete, optional **default template**, one-click folder `.zip` export, counts, and Unfiled bucket) alongside tags, accessible from the sidebar, workspace metadata, and Command Palette (`Cmd/Ctrl+K`).
  - Instant **SQLite FTS5** search fused with local **Candle `multilingual-e5-small`** semantic embeddings (or provider embeddings) with strict `(embedding_model, embedding_dim)` isolation.
  - Single-meeting **Ask AI** and cross-meeting **Ask Library AI** with collapsible scope filters (**Folder**, **Tag**, **From/To date**) and clickable meeting citations. Privacy boundaries (`local_only` / `strict_local_only`) and scope filters are enforced **before** top-k retrieval truncation.
- **Speaker Timeline Audio Player, Key Moments & Talk-Time Breakdown:** Loopback-only HTTP/1.1 Range server (`127.0.0.1`) with a direct playback speed selector (`0.5×`–`2×`, persisted), `[` / `]` / `Space` / `←` / `→` shortcuts, `aria-valuetext`, inline `★` playback bookmarking, a **Key moments** drawer section (seek, inline rename, delete), a zero-decode coalesced **speaker-colored speech timeline** behind the native scrubber, per-speaker talk-time percentages with a proportional ratio bar, and one-click timestamped transcript **Copy**.
- **Calendar Sync, Prep Notes, Mini Call Pill & Keyboard Shortcuts:**
  - ICS file/subscription sync plus **Google Calendar** and **Microsoft Graph** OAuth 2.0 + PKCE (S256) sync with attendee speaker hints, keychain-stored tokens, and one-click idempotent **Prep note** creation from upcoming events (in the empty workspace, collapsible sidebar **Upcoming** section, and Command Palette), pre-filled with scheduled time, attendees, location, prior related meeting context, open action items, and inherited folder/template defaults.
  - Always-on-top frameless **Mini Call Pill** window for live recording status, pause/resume, bookmarks, quick jot notes, and stop, plus customizable global OS hotkeys, non-intrusive meeting detection, and a native `<dialog>` **Keyboard shortcuts** cheatsheet (`?`, Command Palette, or sidebar footer button).
- **Exports, Integrations & Encrypted Backups:**
  - Export **Markdown** (with YAML frontmatter), self-contained **Editorial HTML**, **Print / Save as PDF…**, timestamped **`.srt`**, **`.vtt`**, or **`.txt`** transcripts, and batch **`.zip`** archives (Markdown or Editorial HTML with deduplicated filenames) via Rust-managed native Save dialogs.
  - Optional **Obsidian vault** auto-sync and live auto-sync (including mid-meeting live notes) to **Notion** (native one-way `to_do` blocks + section deduplication), **Slack**, **Discord**, **Linear**, and custom webhooks.
  - Password-protected **encrypted backup & restore** with scheduled local backup options, Rust-picked backup folders, and symlink/traversal-hardened atomic file writes in **Settings → Privacy**.

---

## Running on Windows

Prerequisites:
- [Node.js](https://nodejs.org/) (v20+)
- [Rust](https://rustup.rs/) (`stable-x86_64-pc-windows-msvc`)
- Visual Studio 2022 Build Tools (Desktop development with C++ / Windows SDK)

```powershell
npm install
cmd /c 'call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" && cd /d "%CD%" && npm run tauri dev'
```

In Folio's **Models** manager, install the Whisper runtime (auto-selects NVIDIA CUDA/cuBLAS when available, with CPU fallback), Whisper model(s), `sherpa-onnx` diarization runtime/models, and optional offline `multilingual-e5-small` embedding model.

---

## Running on macOS (macOS 13+ / Apple Silicon & Intel)

Prerequisites:
- Xcode Command Line Tools (`xcode-select --install`) — provides `clang` and Apple SDK headers to compile `src-tauri/macos/sck_audio.m`
- [Node.js](https://nodejs.org/) (v20+)
- [Rust](https://rustup.rs/)
- [Homebrew](https://brew.sh/) (recommended for `whisper-cpp` with Apple Silicon Metal acceleration)

```bash
npm install
brew install whisper-cpp   # or click Install inside Folio's Models modal
npm run tauri dev
```

### macOS Permissions
1. Grant **Microphone** permission when prompted (`NSMicrophoneUsageDescription`).
2. Grant **Screen & System Audio Recording** permission (`NSScreenCaptureUsageDescription`) so Folio's in-process `ScreenCaptureKit` helper can capture system audio without virtual drivers (or pick BlackHole / Loopback / Soundflower in **Settings → Audio & Detection**).

> **Local macOS builds:** Use `npm run build:mac` (or `npm run install:mac` to also install to `/Applications`), which signs the bundle with your Keychain certificate (`Folio Local Dev`, `Apple Development`, `Developer ID Application`, or ad-hoc `-` fallback) so TCC validation succeeds.

---

## Build, Typecheck & Tests

```bash
# TypeScript typecheck
npm run typecheck

# Frontend unit tests (Vitest + Testing Library, jsdom)
npm test

# Frontend production build (code-split via Vite manualChunks + React.lazy)
npm run build

# Rust formatting, Clippy, and backend unit tests
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml

# Full Tauri desktop bundle build
npm run tauri build
```

CI (`.github/workflows/ci.yml`) runs frontend checks on Ubuntu and Rust checks/tests on macOS and Windows. Pushing a `v*` tag triggers `.github/workflows/release.yml` to build Windows and Universal macOS installers as a draft GitHub release (configure `APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`, `APPLE_ID`, `APPLE_PASSWORD`, and `APPLE_TEAM_ID` for macOS signing/notarization).

---

## Data Storage & Privacy

- **Local Data Directory:**
  - **Windows:** `%APPDATA%\com.folio.meetnotetaker\`
  - **macOS:** `~/Library/Application Support/com.folio.meetnotetaker/`
  - Stores `folio.db` (SQLite schema v10 + FTS5), `recordings/`, `models/`, and optional local backups.
- **OS Keychain:** API keys, OAuth tokens/secrets, ICS URLs, and sync secrets are stored in the OS Keychain (`keyring`, service `folio-meeting-notes`), never in SQLite.
- **Strict Local-Only Mode & Path Hardening:** Enforced in Rust (`security::enforce_network_policy`), blocking all outbound HTTP/HTTPS requests outside `localhost`, `127.0.0.1`, and `::1`, including remote embeddings, cloud LLM/STT, and calendar/sync calls. All file import, backup, export, and Obsidian sync paths validate canonical directories, extension allowlists, symlinks, and atomic temp files (`security::validate_readable_import_path`, `security::validate_directory_setting`).

---

## Project Layout

```text
.
├── docs/                     # Feature specifications (p0-p1, p2-p3, wave-4, wave-5, wave-6)
├── src/                      # React 19 + TypeScript + Tailwind CSS v4 frontend
│   ├── components/           # Sidebar/SidebarBulkBar/SidebarFolders, ShortcutsModal, MeetingWorkspace, ActionItemsWorkspace,
│   │   ├── drawer/           #   AskAiTab (scoped Library AI), TranscriptTab, KeyMomentsSection, SpeakerControls, ActionsTab
│   │   ├── settings/         #   AudioTab, TemplatesTab, SttSection, GlossarySection, LlmSection, CalendarTab, SyncTab, PrivacyTab
│   │   └── workspace/        #   EditorialMarkdownEditor, NoteHistoryPanel, ExportMenu, MeetingPrintSheet, SyncPopover
│   ├── lib/                  # Tauri IPC wrappers, language catalog, markdown editor helpers, timestamps
│   ├── styles/               # Calm Editorial tokens and app styles
│   └── types/                # Shared TypeScript interfaces
├── src-tauri/                # Tauri v2 Rust backend
│   ├── macos/sck_audio.m     # In-process ScreenCaptureKit helper (macOS)
│   └── src/
│       ├── audio/            # Capture, DSP/VAD, Symphonia+Opus import, WAV repair, Range server, wakelock, detect
│       ├── commands/         # Tauri IPC handlers (meetings, recording, llm, actions_calendar, system)
│       ├── db/               # SQLite v10 schema, pinning/bulk ops, revisions, folders, glossary, meetings, chunks, sync, bookmarks, tests
│       ├── llm/              # OpenAI-compatible client, prompts, live notes, local Candle E5, scoped library QA
│       ├── models/           # Hardware detection, model/runtime catalog, downloader
│       ├── stt/              # Pipeline, whisper-server/cli, Gemini, OpenAI-compat, diarization, voiceprints
│       └── sync/             # Sync engine, Notion native to_do blocks, webhooks (Slack/Discord/Linear/custom)
├── DESIGN.md                 # Architecture and design specification
└── README.md
```

For full architectural details, see [DESIGN.md](./DESIGN.md), [docs/wave-4-specs.md](./docs/wave-4-specs.md), [docs/wave-5-specs.md](./docs/wave-5-specs.md), and [docs/wave-6-specs.md](./docs/wave-6-specs.md).
