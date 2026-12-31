# Folio — P2/P3 Improvement Specs (Waves 1–3)

Status: **Waves 1 & 2 (`W1-0`–`W1-4`, `W2-5`–`W2-7`) implemented; Wave 3 (`W3-8`–`W3-10`) specced for follow-up PR wave.** Written against Folio v0.1.0 (Tauri v2 + React 19, post `P0-1`–`P0-4` and `P1-5`–`P1-7`).

Core guardrails across all waves:
- **Privacy-first hybrid model:** zero mandatory Python/`ffmpeg` installs; every outbound HTTP/HTTPS call passes through `security::enforce_network_policy` honoring global `strict_local_only` and per-meeting `local_only`.
- **Equal macOS + Windows parity:** every OS-level feature ships and passes CI on both macOS and Windows (no Linux desktop capture scope).

| # | Spec | Wave | Priority | Est. | Depends on | Status |
|---|------|------|----------|------|------------|--------|
| W1-0 | Backend modularization (`db/*`, `commands/*`), WAL read-pool, CI `fmt`/`clippy`, `DESIGN.md` sync | Wave 1 | P0 | 1–2 d | — | Implemented |
| W1-1 | Audio import reliability, pure-Rust Opus/WebM (`symphonia 0.6` + `symphonia-opus`), DnD & batch queue | Wave 1 | P0 | 1.5–2 d | W1-0 | Implemented |
| W1-2 | P1-7 search freshness (debounced chunk rebuilds) & flat ranked semantic results | Wave 1 | P1 | 1 d | W1-0 | Implemented |
| W1-3 | Global Action Items inbox, native Notion `to_do` blocks & daily due reminders | Wave 1 | P1 | 2 d | W1-0 | Implemented |
| W1-4 | Live call moment bookmarks (schema v6), `Cmd/Ctrl+K` command palette & global OS hotkeys | Wave 1 | P1 | 2–3 d | W1-0 | Implemented |
| W2-5 | Lightweight editorial Markdown editor | Wave 2 | P2 | 2 d | W1-4 | Implemented |
| W2-6 | Always-on-top Mini Call Pill secondary window | Wave 2 | P2 | 2–3 d | W1-4 | Implemented |
| W2-7 | Self-contained Editorial HTML export & native Print / Save-as-PDF sheet | Wave 2 | P2 | 1.5 d | W1-3 | Implemented |
| W3-8 | Cross-meeting offline Speaker Memory (local voiceprints via `sherpa-onnx`) | Wave 3 | P3 | 3–4 d | W1-0 | Specced |
| W3-9 | Built-in offline multilingual text embeddings (pure-Rust Candle) | Wave 3 | P3 | 3–4 d | W1-2 | Specced |
| W3-10 | Google & Microsoft Calendar OAuth 2.0 PKCE sync (`P1-6` Phase 2) | Wave 3 | P3 | 4–5 d | W1-0 | Specced |

---

## Wave 1 — Immediate Implementation

### W1-0. Backend Modularization, SQLite WAL Read-Pool, CI Hardening & `DESIGN.md` Sync

**Problem.** `src-tauri/src/db.rs` (~4,390 LOC) and `src-tauri/src/lib.rs` (~1,703 LOC) have grown into monoliths. All SQLite queries serialize behind a single `Mutex<Connection>`, so background chunk rebuilds, FTS queries, and backup snapshots can stall live caption inserts or UI reads. Meanwhile `.github/workflows/ci.yml` does not enforce `cargo fmt` or `cargo clippy`, and `DESIGN.md` still references stale details (`sck_audio.swift`, Draft §9, unchecked §10 items).

**Design.**
- Split `src-tauri/src/db.rs` into `src-tauri/src/db/` domain submodules (`mod.rs`, `migrations.rs`, `settings.rs`, `meetings.rs`, `action_items.rs`, `calendar.rs`, `chunks.rs`, `sync.rs`, `bookmarks.rs`, `tests.rs`), re-exporting all public types and functions from `db::mod` so existing `crate::db::*` imports remain unchanged.
- Introduce a bounded read-only WAL connection pool on `Database` (`writer: Mutex<Connection>`, `readers: Mutex<Vec<Connection>>`, `active_path: RwLock<Option<PathBuf>>`), with `busy_timeout = 5s` and `PRAGMA query_only = ON` on pooled readers (`MAX_READERS = 4`). In-memory and detached states safely fall back to the writer handle. `detach_file` clears all pooled readers before swapping the writer handle so Windows allows moving `folio.db` during backup restore.
- Split `#[tauri::command]` handlers out of `src-tauri/src/lib.rs` into `src-tauri/src/commands/` (`mod.rs`, `meetings.rs`, `recording.rs`, `llm.rs`, `actions_calendar.rs`, `system.rs`) while preserving exact IPC command names.
- Enforce `cargo fmt --manifest-path src-tauri/Cargo.toml -- --check` and `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings` in `.github/workflows/ci.yml` for macOS and Windows.
- Reconcile `DESIGN.md` with `src-tauri/macos/sck_audio.m`, modular backend layout, schema v6, and §§9–10 completion status.

**Acceptance.** Zero public IPC breaking changes; WAL reader test confirms concurrent read succeeds while writer holds a transaction; `detach_file` releases all reader descriptors; `fmt`, `clippy -D warnings`, Rust tests, and frontend checks are green.

---

### W1-1. Audio Import Reliability, Pure-Rust Opus/WebM & Sequential Batch Queue

**Problem.** `import_audio_file` creates a `meetings` row before decoding completes, leaving orphan rows on corrupt/unsupported files. The file dialog advertises `.webm` and `.ogg`, yet Symphonia `0.5` lacks an Opus decoder so browser-recorded WebM/Opus and Ogg/Opus files fail without `ffmpeg`. Import is single-file only, with no drag-and-drop, progress bar, or cancel button.

**Design.**
- Upgrade `symphonia` to `0.6` and add pure-Rust `symphonia-opus = "0.1"` (`Tier::Fallback` registered on `CodecRegistry`) so `.ogg`, `.opus`, `.webm`, and `.mkv` Opus recordings decode natively with zero C dependencies or `ffmpeg`.
- Add `decode_audio_to_16k_mono_wav_with_progress` with pre-flight validation (exists, non-empty), percent progress callbacks, and `AtomicBool` cancellation that removes partial `.wav` files on error or cancel.
- Decode into `<pending_id>.tmp.wav` *before* creating the SQLite meeting row. Only once decoding succeeds does `import_audio_file` insert the meeting row, rename the WAV to `recordings/<meeting_id>.wav`, and kick off `run_post_meeting_transcription`.
- Expose `cancel_audio_import(job_id)` and emit throttled `audio-import-progress` events (`{ jobId, fileName, stage, percent }`).
- Frontend `useAudioImportQueue` hook: multi-file picker (`wav`, `mp3`, `m4a`, `flac`, `ogg`, `opus`, `mp4`, `webm`, `mkv`), Tauri v2 window drag-and-drop overlay (`getCurrentWebview().onDragDropEvent`), sequential GPU-safe queue (waits for each transcription to finish before starting the next), and a compact queue status card in `Sidebar.tsx` with per-item cancel.

**Privacy.** Fully local; never transmits audio during import.

**Acceptance.** Unit tests cover 48 kHz stereo WAV → 16 kHz mono, pure-Rust Opus decoding, corrupt-file cleanup with zero partial WAVs, and mid-decode cancellation. Failed imports create zero orphan meeting rows.

---

### W1-2. P1-7 Search Freshness & Flat Relevance-Ranked Semantic Results

**Problem.** `chunks` and `chunks_fts` only rebuild after post-meeting transcription and Enhance, leaving manual note edits, transcript corrections, and speaker renames/merges invisible to BM25/semantic search and cross-meeting Ask AI. Additionally, `Sidebar.tsx` passes semantic hits into `groupMeetings`, which re-buckets results into `Today / Yesterday / Earlier` and destroys relevance ordering. `rebuild_meeting_chunks` also checked `detail.local_only` without checking global `settings.strict_local_only`.

**Design.**
- Enforce `strict_local_only || detail.local_only` before calling remote `/embeddings` in `rebuild_meeting_chunks`, while still refreshing local `chunks` + `chunks_fts`.
- Add `ChunkRebuildManager` (per-meeting debounced background worker, 2,500 ms debounce, skipping meetings still in `recording` status) stored on `AppState`. Trigger from `update_meeting` (title/notes/local-only edits), `update_transcript_segment`, `rename_speaker`, and `merge_speakers`.
- Store `semanticHits` (`Record<string, SemanticHit>`) in `App.tsx`. When semantic search is active with a non-empty query, `Sidebar.tsx` renders a single flat `"Best matches"` list preserving exact backend relevance rank across dates, showing inline date labels, matched snippet, and clickable `[MM:SS]` timestamp jump.

**Privacy.** Global `strict_local_only` or per-meeting `local_only` prevents non-loopback embedding calls while keeping local BM25 indexing fresh.

**Acceptance.** Rust tests verify chunk rebuild freshness after segment/note edits and remote-embedding suppression under `strict_local_only`. `Sidebar.test.tsx` confirms flat relevance ordering across `Today / Yesterday / Earlier` when semantic search is active.

---

### W1-3. Global Action Items Inbox, Native Notion `to_do` Blocks & Daily Due Reminders

**Problem.** Action items are only accessible per meeting inside the right drawer, Notion sync emits Markdown checklist text instead of deduplicated native `to_do` blocks, dropped items leak into Markdown exports as unchecked boxes, and overdue/due-today items never trigger a gentle local reminder.

**Design.**
- **Global Inbox:** Add `ActionItemWithMeeting` and `db.list_action_items_with_meetings(status?)` + IPC command `list_action_items_inbox`. Add `workspaceMode: "meetings" | "actions"` in `App.tsx`, sidebar navigation entry with overdue badge, and full-canvas `ActionItemsWorkspace.tsx` (status filters: `Open`, `Overdue`, `Due Today`, `Done`, `All`; owner & meeting dropdowns; search; quick-add; inline edits; click-through to meeting + evidence `[MM:SS]` timestamp).
- **Auto-sync on action edits:** `add_action_item`, `update_action_item`, and `delete_action_item` trigger Obsidian sync and debounced `SyncManager::schedule_auto_sync` (`2000` ms) when enhanced notes exist and status is not `recording`.
- **Native Notion `to_do` blocks (one-way Folio → Notion):** Exclude `status == "dropped"` in `render_action_items_checklist`. Add `action_items: Vec<ActionItem>` to `SyncPayload`. Add `build_notion_action_items_blocks` (emitting `heading_2` `"Action Items"` + native `"type": "to_do"` blocks with `checked: status == "done"`, bold owner, title, due date, and `[MM:SS]` code chip) and `strip_markdown_action_items_section` so Notion pages never duplicate the checklist.
- **Consolidated Daily Reminders:** Add `action_reminders_enabled` (default `true`) and `action_reminder_last_date` (internal `YYYY-MM-DD` guard) to `AppSettings`. Create `src-tauri/src/reminders.rs` with pure `evaluate_daily_due_reminder(db, today_iso)` (at most 1 notification per day summarizing due-today + overdue open items; stamps last-date only when a notification fires). Run via `spawn_due_reminder_worker` (10 s after startup, then every 15 min when local hour ≥ 9). Toggle in Settings → Privacy.

**Privacy.** Notifications are 100% local OS notifications; Notion sync respects existing `strict_local_only` / `local_only` and per-target `auto_sync` gates.

**Acceptance.** Rust tests verify dropped exclusion, Notion `to_do` + section deduplication, global inbox sorting, and once-per-day reminder idempotency. `ActionItemsWorkspace.test.tsx` covers filtering, status toggles, and click-through navigation.

---

### W1-4. Live Call Moment Bookmarks (Schema v6), `Cmd/Ctrl+K` Command Palette & Global OS Hotkeys

**Problem.** Users cannot flag pivotal moments mid-call with a single click or global shortcut without disrupting their call window, nor can they jump around Folio via keyboard command palette.

**Design.**
- **Schema v6 (`meeting_bookmarks`):** Add table `meeting_bookmarks(id, meeting_id, timestamp_ms, label, created_at)` indexed on `(meeting_id, timestamp_ms)` and expose `MeetingDetail.bookmarks`.
- **Backend bookmark helper:** Add `RecordingHandle::current_elapsed_ms()`. `add_meeting_bookmark` resolves active recording `meeting_id` and elapsed ms if omitted, persists the row, appends `- ★ [MM:SS]` (with optional label) to `meetings.manual_notes` (deduped), updates `meetings_fts`, and emits `meeting-bookmark-added`. Add `delete_meeting_bookmark`.
- **Draft-safe frontend merge:** `useWorkspaceDrafts` appends incoming bookmark lines onto `manualDraftRef.current` when `dirtyRef.current.manual` is true so active typing is never clobbered.
- **LLM weighting:** `prompts.rs` formats `=== USER-BOOKMARKED KEY MOMENTS (HIGH PRIORITY) ===` (with focus window hints) into both `build_enhance_messages` and `build_live_notes_messages`.
- **UI:** Add `Bookmark` button in `RecordingBar.tsx` during recording and clickable `★` marker ticks along the `AudioPlayerBar.tsx` seek rail.
- **`Cmd/Ctrl+K` Command Palette:** `CommandPalette.tsx` bound to `Cmd/Ctrl+K` (and trigger button in `Sidebar.tsx`) with fuzzy/substring filtering, keyboard navigation, grouped actions (recording, workspace views, meeting actions, settings/models), and quick jump to meetings.
- **Global OS hotkeys (`tauri-plugin-global-shortcut` v2):** Add settings `global_shortcut_record` (default `CommandOrControl+Shift+R`), `global_shortcut_bookmark` (default `CommandOrControl+Shift+B`), and `global_shortcut_pause` (default `""`). `src-tauri/src/shortcuts.rs` registers/reloads shortcuts safely (returning conflict warnings without crashing startup), handles bookmarking directly in Rust even while minimized, toggles pause directly (`recording-paused-changed` event), and routes record toggle via `tray-toggle-recording`. Add **Global Keyboard Shortcuts** UI in Settings → Audio & Detection.

**Privacy.** Fully local.

**Acceptance.** Rust tests cover v5 → v6 migration, bookmark dedup & manual notes append, and bookmark presence in enhance/live prompts. `CommandPalette.test.tsx` tests keyboard filtering and command dispatch.

---

## Wave 2 — Implemented (UX & Publishing Wave)

### W2-5. Lightweight Editorial Markdown Editor

**Problem.** `WorkspaceNoteViews.tsx` uses plain fixed-height `<textarea>` elements lacking auto-growth, list continuation, formatting shortcuts, and inline timestamp chip interactivity while editing.

**Design.**
- Replace bare textareas in `ManualNotesView`, `EnhancedNotesView` (edit mode), and `SplitNotesView` with a lightweight, zero-heavy-dependency `EditorialMarkdownEditor` component (no CodeMirror/ProseMirror bundle bloat).
- Auto-grows vertically to match content without internal scrollbars inside the scrollable workspace column.
- Keyboard shortcuts: `Cmd/Ctrl+B` (bold), `Cmd/Ctrl+I` (italic), `Cmd/Ctrl+K` (link or insert timestamp when holding `Shift`), `Tab`/`Shift+Tab` list indent/outdent.
- Smart `Enter` continuation for `- `, `* `, `1. `, `- [ ] `, and `- [x] ` (pressing `Enter` on an empty list marker exits the list cleanly).
- Subtle floating/inline editorial toolbar (`Bold`, `Italic`, `Heading`, `Bullet`, `Checklist`, `Insert [MM:SS]`).
- Preserves raw Markdown transparently as the single source of truth; clicking rendered `[MM:SS]` or `★ [MM:SS]` chips seeks audio playback.

**Acceptance.** Keyboard shortcut, smart list continuation, and empty-line list exit covered by Vitest unit tests; zero regression in `useWorkspaceDrafts` debounce saves or live bookmark insertion.

---

### W2-6. Always-on-Top Mini Call Pill Secondary Window

**Problem.** When a user switches to Zoom, Microsoft Teams, or Google Meet during a recording, Folio's main `RecordingBar` is hidden behind the call window.

**Design.**
- Configure a secondary frameless, transparent/rounded, always-on-top Tauri window (`label: "call-pill"`, compact ~340×56 px, positioned bottom-center or last dragged coordinates persisted in settings) on **both macOS and Windows**.
- Add capability `src-tauri/capabilities/call-pill.json` scoped strictly to minimal events and recording commands (`pause_recording`, `resume_recording`, `stop_recording`, `add_meeting_bookmark`, show main window).
- Auto-show behavior controlled by `mini_pill_mode` setting (`"auto_unfocused"` default, `"always_recording"`, `"manual"`): listens to main window focus/minimize events on macOS & Windows while `is_recording` is true and shows/hides the pill without stealing focus (`set_focusable(false)` / `show()` without `set_focus()` where supported).
- Pill UI shares live `audio-level` and `recording-paused-changed` events: elapsed clock, dual mic/system level bars, Pause/Resume, ★ Bookmark button, Quick Jot popover toggle (expands height briefly to append a bullet to `manual_notes`), Open Main Window, and Stop.

**Acceptance.** Verified on both macOS (Space/fullscreen overlay behavior, no focus stealing) and Windows (DPI scaling, taskbar hiding, drag persistence).

---

### W2-7. Self-Contained Editorial HTML Export & Native Print / Save-as-PDF Sheet

**Problem.** Folio exports raw Markdown and audio, but sharing formatted meeting minutes with non-technical stakeholders requires a polished, readable document with full multilingual/CJK glyph support.

**Design.**
- Add `render_meeting_html(meeting: &MeetingDetail) -> String` in `src-tauri/src/export.rs`:
  - Renders complete standalone HTML5 with embedded Calm Editorial CSS tokens (light paper theme optimized for reading & `@media print`), header metadata grid, Enhanced Notes (sanitized Markdown → HTML with strict HTML escaping / XSS protection), Action Items checklist, Bookmarked Key Moments, Rough Notes, and optional Timestamped Transcript.
  - Uses self-contained system serif/sans/mono fallbacks plus optional inline font subsets without requiring external CDN requests (works offline / under `strict_local_only`).
- Expose `export_meeting_html(meeting_id, output_path)` IPC command and add **Export HTML** and **Print / Save as PDF…** actions in the workspace Export menu.
- **Print / Save as PDF…** opens a clean print-styled view (or dedicated hidden/preview window) triggering `window.print()` so macOS and Windows native print sheets handle PDF output, pagination, margins, and full CJK/Indonesian/Vietnamese glyph shaping with zero bundled PDF font bloat.

**Privacy.** Zero network requests; strict HTML escaping for all user/transcript content to prevent script injection in exported `.html` files.

**Acceptance.** Rust test verifies XSS escaping (`<script>` inside transcript/title), metadata header, action items exclusion of `dropped`, and print CSS rules.

---

## Wave 3 — Specced (Local AI & Calendar OAuth Follow-Up Wave)

### W3-8. Cross-Meeting Offline Speaker Memory (Local Voiceprints)

**Problem.** Recurring teammates (`Elena`, `Budi`, etc.) must be renamed manually in every new meeting when not matched by calendar attendee count heuristics.

**Design.**
- Reuse the already-installed `sherpa-onnx` runtime and `3dspeaker_speech_eres2net_base_sv_zh-cn_3dspeaker_16k.onnx` model via a small C-API wrapper or `sherpa-onnx` helper binary invoking `SherpaOnnxCreateSpeakerEmbeddingExtractor` to extract normalized `f32` speaker embeddings per diarized speaker cluster (averaging clean speech turns ≥ 1.5 s).
- New schema table `voice_profiles(id, display_name, embedding BLOB, sample_count, updated_at)`.
- **Opt-in enrollment on rename:** speaker rename popover includes a `"Remember voice offline"` checkbox (default **on** when local diarization assets are installed). Saving updates/averages the running centroid for that profile.
- **Post-diarization matching:** compute cosine similarity against stored `voice_profiles` (excluding `"you"`):
  - High confidence (≥ 0.72, tunable margin ≥ 0.08 over runner-up): auto-label speaker display name.
  - Medium confidence (0.55–0.72): store `suggested_speaker_name` and render a 1-click `"Elena?"` suggestion chip in `SpeakerControls.tsx`.
- **Privacy management:** Settings → Privacy gains a `"Voice Profiles"` manager listing enrolled names, sample count, and one-click Delete / Delete All. Voiceprints never leave the local SQLite database.

**Acceptance.** Synthetic embedding matching test covers high-confidence auto-label, medium-confidence suggestion chip, margin ambiguity suppression, and profile deletion cascading cleanly.

---

### W3-9. Built-In Offline Multilingual Text Embeddings (Pure-Rust Candle)

**Problem.** Today, semantic search (`P1-7`) requires either Ollama (`nomic-embed-text`) or a cloud embedding API (`openai` / `gemini`). Users running strictly offline without Ollama only get BM25 keyword search.

**Design.**
- Integrate pure-Rust `candle-core` + `candle-transformers` + `tokenizers` (CPU with optional Metal/Accelerate on Apple Silicon; zero Python/ONNX runtime dependency conflicts) behind a clean `src-tauri/src/llm/local_embed.rs` module.
- Add a downloadable quantized multilingual embedding artifact (~120–240 MB, e.g., `intfloat/multilingual-e5-small` or `BAAI/bge-m3` distilled equivalent in safetensors) to `models/catalog.rs` and `ModelManagerModal.tsx`, supporting Bahasa Indonesia + all 9 Folio languages.
- Add `embedding_backend` setting (`"auto"` default, `"local"`, `"provider"`, `"off"`):
  - `"auto"` priority: installed local Candle model → configured LLM provider `/v1/embeddings` (respecting `strict_local_only` / `local_only`) → BM25-only.
- Background backfill action in Settings / Models (`"Re-index meetings"`) to compute embeddings for historical chunks safely using the WAL read-pool so UI stays responsive.
- Include embedding model ID/dimension tag on `chunks` (or `chunk_embedding_meta`) so switching between models (e.g., 384-d local vs. 1536-d OpenAI) never mixes incompatible cosine dimensions.

**Acceptance.** Unit tests verify vector dimension isolation, `"auto"` fallback chain, Bahasa Indonesia + English cross-lingual retrieval quality, and zero outbound network traffic in `"local"` mode.

---

### W3-10. Google & Microsoft Calendar OAuth 2.0 PKCE Sync (`P1-6` Phase 2)

**Problem.** Users currently have to export `.ics` files or copy secret calendar subscription URLs instead of connecting Google Calendar or Microsoft 365 / Outlook natively.

**Design.**
- Reuse existing `calendar_events` table with `source = "google"` and `source = "microsoft"`, keeping `external_id` idempotent upserts.
- **Credentials model:** Support Bring-Your-Own OAuth Client ID fields in Settings → Calendar (`calendar_google_client_id`, `calendar_ms_client_id`) with an inline quick-setup guide (Google Cloud Console Desktop App / Azure Entra Public Client), plus optional compile-time defaults via `option_env!("FOLIO_GOOGLE_CLIENT_ID")` / `option_env!("FOLIO_MS_CLIENT_ID")`.
- **Flow:** OAuth 2.0 Authorization Code + PKCE (S256) using an ephemeral loopback HTTP listener (`127.0.0.1:0`) with timeout & state-nonce validation; launch consent URL via `open_external_url`.
- **Storage:** Store refresh/access token JSON blobs exclusively in the OS Keychain via `security.rs` slots (`calendar_google_tokens`, `calendar_ms_tokens`), never in SQLite or logs.
- **Sync & Privacy:** Refresh tokens automatically on startup and every 6 h (same worker loop as `.ics` subscription). Every outbound token/API call passes through `security::enforce_network_policy` (silently skipped under `strict_local_only`). Support one-click Disconnect (revokes best-effort and deletes keychain entry + optionally clears cached events).

**Acceptance.** Unit tests cover PKCE challenge generation, loopback state validation, incremental event upsert/deletion mapping for both Google Calendar API v3 and Microsoft Graph `/me/calendarView`, and `strict_local_only` blocking.
