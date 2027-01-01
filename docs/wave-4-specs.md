# Wave 4 Specifications (`W4-1` – `W4-3`)

> **Branch:** `feat/wave-4-improvements` (branched from `main` at `21f6b60`)  
> **Schema version:** v8 (`SCHEMA_VERSION = 8`)  
> **Prior specs:** [`docs/p0-p1-specs.md`](./p0-p1-specs.md), [`docs/p2-p3-specs.md`](./p2-p3-specs.md)

Wave 4 closes out cross-platform CI Clippy issues and Vite bundle warnings, introduces Folder/Series organization with scoped cross-meeting Ask AI retrieval, and adds audio playback, transcript export, and custom glossary polish while preserving macOS/Windows parity and local-only privacy invariants.

---

## `W4-1` — CI Green, Vite Code-Splitting & `README.md` Sync

### Problem & Goals
- Rust `1.101.0` Clippy on GitHub Actions flagged `clippy::chunks_exact_to_as_chunks` and `clippy::too_many_arguments` in platform-conditional paths of `src-tauri/src/audio/capture.rs`.
- Vite emitted a `> 500 kB` chunk warning because the entry bundle included heavy modals and secondary views eagerly (~719 kB).
- `README.md` had fallen behind shipped Waves 1–3 features and layout.

### Implementation
- **`src-tauri/src/audio/capture.rs`:**
  - Replaced all four `bytes.chunks_exact(4|2)` loops in `decode_wasapi_bytes_to_mono_f32` with `bytes.as_chunks::<4|2>().0` (`*chunk`).
  - Introduced `#[cfg(any(target_os = "windows", target_os = "macos"))] struct CaptureReaderConfig` to bundle reader configuration parameters for `spawn_wasapi_reader` (Windows) and `spawn_cpal_input_reader` (macOS) and updated all four call sites.
  - Audited `src-tauri/src/audio/meeting_detect.rs` and `src-tauri/src/audio/wakelock.rs` (clean).
- **`vite.config.ts`:** Added `build.rollupOptions.output.manualChunks(id)` to split `react-vendor`, `markdown-vendor`, `icons-vendor`, and `tauri-vendor`.
- **`src/App.tsx`:** Lazy-loaded `ActionItemsWorkspace`, `CommandPalette`, `ModelManagerModal`, `OnboardingWizard`, `SettingsModal`, and `MeetingPrintSheet` with `React.lazy` (direct module imports bypassing the `src/components/index.ts` barrel) wrapped in `<Suspense fallback={null}>`.
- **`README.md` & `DESIGN.md`:** Synced full Waves 1–4 feature set, data storage, privacy guarantees, and repository structure.

### Acceptance & Verification
- `cargo clippy --all-targets -- -D warnings` exits 0 locally; macOS and Windows arms verified by GitHub Actions CI upon push.
- `npm run build` exits 0 with zero `> 500 kB` chunk warnings.

---

## `W4-2` — Folders/Series Organization & Scoped Library Ask AI Filters

### Database Schema (`src-tauri/src/db/migrations.rs`, Schema v8)
- `folders` table: `id`, `name`, `color`, `created_at`, `updated_at` (case-insensitive uniqueness enforced in DB helper).
- `meetings.folder_id TEXT REFERENCES folders(id) ON DELETE SET NULL` with `idx_meetings_folder`.
- Existing migration backup flow runs automatically before applying the `7 =>` arm.

### Backend
- **`src-tauri/src/db/folders.rs`:** `Folder`, `DEFAULT_FOLDER_COLOR`, `list_folders`, `upsert_folder` (trimmed 1–64 char name, case-insensitive duplicate guard), and `delete_folder` (nullifies `meetings.folder_id` via `ON DELETE SET NULL`).
- **`src-tauri/src/db/meetings.rs` & `chunks.rs`:** Added `folder_id: Option<String>` to `MeetingSummary`, `MeetingDetail`, and `ChunkHit` (along with `tags` on `ChunkHit`); exposed `pub(super) fn rebuild_fts_conn` and `set_meeting_folder`.
- **`src-tauri/src/commands/meetings.rs` & `lib.rs`:** Added optional `folder_id` to `create_meeting` and `update_meeting` (empty string `""` sentinel clears SQL column to `NULL` so Tauri v2 distinguishes omitted keys from explicit clear), plus `list_folders`, `upsert_folder`, and `delete_folder` IPC commands.
- **`src-tauri/src/llm/library_qa.rs` & `commands/llm.rs`:**
  - Added `LibraryFilter` (`folder_id` including `"__unfiled__"`, `tag`, `from_date`, `to_date` in `YYYY-MM-DD`).
  - Added `rank_semantic_hits_filtered` and `retrieve_filtered`, applying **both** `local_only` / `strict_local_only` privacy checks and `LibraryFilter` **before** top-k truncation (widening the BM25 candidate pool to `(limit * 20).max(200)` when scoped).
  - Accepted optional `filter: Option<LibraryFilter>` in `ask_library_ai` and `search_meetings_semantic`.

### Frontend
- **`src/components/SidebarFolders.tsx` & `Sidebar.tsx`:** Collapsible Folders section with inline `<form>` create/rename/delete, editorial color swatches, per-folder counts, Unfiled bucket, combined folder + tag filtering, and Clear filters button.
- **`src/components/workspace/WorkspaceMetadata.tsx`:** Inline folder `<select>` (`No folder` + user folders).
- **`src/components/CommandPalette.tsx`:** Folder filter quick actions.
- **`src/components/drawer/AskAiTab.tsx` & `RightDrawer.tsx`:** Collapsible `<search role="search" aria-label="Scope library AI">` filter bar in **All meetings** mode (Folder, Tag, From/To dates, Clear) with active filter count badge and IME-safe Enter handling on the composer input.
- **`src/useAppBootstrap.ts`, `src/useMeetingActions.ts`, `src/useLlmActions.ts`, `src/App.tsx`:** Full state wiring, creating new meetings inside the active folder, passing active folder/tag scope to sidebar semantic search, and preserving `libraryError.filter` on retry.

### Acceptance & Verification
- Rust tests: `migrates_v7_to_v8_with_backup_and_new_tables`, `folder_crud_and_delete_sets_meeting_folder_null`, `scoped_filter_and_privacy_apply_before_limit`.
- Vitest tests: `Sidebar.test.tsx`, `AskAiTab.test.tsx`.

---

## `W4-3` — Audio Playback, Transcript Export & Custom Term Glossary

### 1. Speaker Timeline & Playback Speed (`src/components/AudioPlayerBar.tsx`, `src/styles/app.css`)
- Direct `<select>` playback speed control (`0.5×`, `0.75×`, `1×`, `1.25×`, `1.5×`, `1.75×`, `2×`) persisted in `localStorage` (`folio.playbackRate`).
- Keyboard shortcuts inside the player region: `[` / `]` step speed down/up, `Space` play/pause, `←` / `→` seek ±5 s.
- Zero-decode coalesced **speaker-colored speech timeline** rendered behind the native `<input type="range">` scrubber alongside `★` bookmark buttons, with `aria-valuetext` and separate WebKit/Firefox `.folio-timeline-range` CSS rules.

### 2. Transcript Exports (`src-tauri/src/export.rs`, `commands/system.rs`, `ExportMenu.tsx`, `CommandPalette.tsx`)
- Added `format_srt_timestamp_ms`, `format_vtt_timestamp_ms`, `render_transcript_srt` (`HH:MM:SS,mmm`), `render_transcript_vtt` (`WEBVTT`, `HH:MM:SS.mmm`, sanitizes `-->` to `->`), and `render_transcript_txt`.
- Exposed `export_meeting_transcript` IPC command (alongside `export_meeting_markdown`, `export_meeting_html`, and `export_meeting_audio`) with Rust-owned native Save dialogs (`tauri_plugin_dialog::DialogExt`) instead of webview-supplied `target_path` parameters; writes/copies flow through `validate_export_target_path`, `write_validated_export_file`, and `copy_validated_export_file` (extension allowlist, parent canonicalization, traversal/symlink rejection, `create_new(true)` sibling temp file + atomic rename). Wired `.srt`, `.vtt`, and `.txt` actions in `ExportMenu.tsx` (disabled when `!hasTranscript`) and `CommandPalette.tsx`.

### 3. Custom Term Glossary & Auto-Replace
- **Schema v8 (`migrations.rs`, `db/glossary.rs`):** `glossary_terms` table (`id`, `wrong_pattern`, `replacement`, `case_sensitive`, `created_at`).
- **Replacer (`src-tauri/src/db/glossary.rs`):** Pure-Rust, Unicode-safe character-index matcher (no byte-offset slicing on lowercased strings, safe on multi-char case-fold expansions such as `'İ'`), longest-first ordering, word-boundary checks, plus bounded `merge_glossary_into_prompt` (≤ 240 chars).
- **STT Integration (`src-tauri/src/stt/pipeline.rs`):** Enriches `effective_stt_prompt` in live and post-meeting passes and applies `apply_glossary_replacements` to live segments (after echo/repeat filtering) and final merged segments before SQLite persistence.
- **IPC (`commands/meetings.rs`, `lib.rs`):** `list_glossary_terms`, `upsert_glossary_term`, `delete_glossary_term`, and `apply_glossary_to_meeting` returning `ApplyGlossaryResult`.
- **UI:** `src/components/settings/GlossarySection.tsx` embedded in `SttSection.tsx` (IME-safe Enter, `autoCorrect="off"`, `spellCheck={false}`, case-sensitive toggle) and retroactive **Apply glossary** button in `src/components/drawer/SpeakerControls.tsx` / `TranscriptTab.tsx`.

### Acceptance & Verification
- Rust tests: `glossary_crud_word_boundary_unicode_and_apply_to_meeting`, `renders_srt_vtt_and_txt_transcript_exports`.
- Vitest tests: `AudioPlayerBar.test.tsx`, `ExportMenu.test.tsx`, `GlossarySection.test.tsx`.
