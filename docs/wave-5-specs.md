# Folio Wave 5 Specifications (`W5-1` – `W5-3`)

Wave 5 completes IPC/file-system path security hardening across backups, imports, and Obsidian sync, introduces SQLite schema v9 with enhanced-note revision history and per-folder default templates plus full custom template editing, and enriches transcript review with key-moment bookmark management and speaker talk-time analytics.

---

## `W5-1` — Complete IPC & File-System Path Security Hardening

### Goals
Close remaining CWE-22 / CWE-73 path-trust sinks so neither webview-supplied paths nor configured settings can traverse directories, follow user-planted symlinks, overwrite arbitrary files, or leave stale temporary files behind.

### Backend (`src-tauri/src/`)
- **`security.rs`:**
  - `validate_readable_import_path(path, allowed_exts, max_bytes)`: rejects empty paths, parent traversal (`..`), disallowed extensions, symlinks, non-regular files, empty files, and oversized files; returns canonicalized `PathBuf`.
  - `validate_directory_setting(raw, label)`: validates/normalizes directory settings (`backup_folder`, `obsidian_vault_path`), rejecting parent traversal, symlink directories/ancestors (except macOS system root aliases `/var`, `/tmp`, `/etc`), and existing non-directory paths.
- **`backup.rs`:**
  - `validate_backup_write_path` (`.folio-backup`, `.enc`) and `validate_backup_read_path` (`.folio-backup`, `.enc`, `.zip`) with `ensure_safe_backup_target_entry`.
  - `create_backup` and `encrypt_file` create sibling temp files exclusively (`OpenOptions::new().write(true).create_new(true)`), remove temp artifacts on error, and swap into place via symlink-safe `replace_file` (with explicit regular-file removal on Windows before `rename`).
  - `inspect_backup` and `restore_backup` validate read paths before touching the filesystem.
  - `run_auto_backup_if_due` validates and canonicalizes `settings.backup_folder`.
- **`export.rs`:**
  - `sync_to_obsidian_with_previous_title` validates `obsidian_vault_path`, asserts canonical parent containment for both `target` and `old_path`, deletes `old_path` only when it is a regular file, and writes through `write_validated_export_file`.
- **`db/settings.rs`:**
  - `update_settings` runs `validate_directory_setting` on `backup_folder` and `obsidian_vault_path`.
- **`commands/actions_calendar.rs` & `commands/recording.rs`:**
  - `import_calendar_file` validates `.ics` imports (20 MB cap).
  - `import_audio_file` validates supported audio/video extensions via `validate_readable_import_path`.
- **`commands/system.rs` & `lib.rs`:**
  - Added `pick_backup_folder` IPC (native Rust folder dialog via `tokio::sync::oneshot` so no `AppHandle`, `Window`, or `State` is held across `.await`), persisting the canonicalized `backup_folder`.
  - Removed raw `dest_path` from `create_backup`: filename `folio-backup-<YYYYMMDD-HHMMSS>.folio-backup[.enc]` is derived strictly in Rust inside the validated `backup_folder`.

### Frontend (`src/`)
- `lib/tauri.ts`: added `pickBackupFolder()`; updated `createBackup` to pass only `{ passphrase }`.
- `components/SettingsModal.tsx`: `handlePickBackupFolder` uses `api.pickBackupFolder()`; modal initialization effect uses a ref for `settings` so saving a picked folder or calendar setting never resets the active tab or discards unsaved form edits.
- `components/settings/PrivacyTab.tsx`: saves typed `backup_folder` via `api.updateSettings({ backup_folder })` before invoking `api.createBackup` while keeping the client-side empty-folder guard.

### Tests
- `security::tests::validates_import_paths_and_directory_settings`
- `backup::tests::rejects_bad_extensions_traversal_and_symlinks`
- `export::tests::obsidian_sync_rejects_symlink_target_and_traversal`

---

## `W5-2` — Note Revision History, Template Editor & Per-Folder Default Templates (Schema v9)

### Database Schema v9 (`src-tauri/src/db/`)
- Bumped `SCHEMA_VERSION = 9` in `db/migrations.rs` with `8 =>` migration arm adding:
  - `meeting_note_revisions` (`id`, `meeting_id` FK `ON DELETE CASCADE`, `content`, `template_id`, `source`, `created_at`) + index `idx_revisions_meeting`.
  - Nullable `folders.default_template_id` (`REFERENCES templates(id) ON DELETE SET NULL`).
- **`db/revisions.rs`:**
  - `MAX_REVISIONS_PER_MEETING = 20`.
  - `save_note_revision`: skips empty content and deduplicates against the newest stored snapshot, pruning older rows beyond 20.
  - `list_note_revisions`: returns snapshots newest-first.
  - `restore_note_revision`: saves the current non-empty `enhanced_notes` as a `"before_restore"` snapshot (deduplicated/capped), restores content and template (when still present), and rebuilds FTS5 (`rebuild_fts_conn`).
- **`db/folders.rs`:** added `default_template_id: Option<String>` on `Folder`, `get_folder`, and template existence validation in `upsert_folder`.
- **`db/meetings.rs`:** `upsert_template` rejects modifying built-in (`is_builtin = 1`) templates.

### IPC & Backend Wiring
- `commands/llm.rs::enhance_meeting_notes`: snapshots existing non-empty `enhanced_notes` (`source = "enhance"`) before overwriting.
- `commands/meetings.rs`:
  - `create_meeting` inherits the target folder's `default_template_id` when `template_id` is omitted or blank.
  - `upsert_folder` accepts `default_template_id`.
  - Added and registered `list_note_revisions` and `restore_note_revision` (triggers Obsidian sync, chunk rebuild, and auto-sync).

### Frontend UI
- **`NoteHistoryPanel.tsx`** (inside `WorkspaceNoteViews.tsx` / `MeetingWorkspace.tsx`): collapsible History drawer with snapshot count badge, timestamp/template/source labels (`Before enhance`, `Before restore`), Markdown preview with clickable `[MM:SS]` timestamps, full-width expansion when open, and one-click **Restore**.
- **`TemplatesTab.tsx`**: custom template create/edit/delete form with explicit `<label htmlFor>` associations; built-in templates display a native `<details>` **View prompt** viewer and a **Duplicate** button that clones into an editable custom template.
- **`SidebarFolders.tsx` / `Sidebar.tsx`**: optional **Default template** `<select>` inside the inline create/edit folder form.

### Tests
- `db::tests::migrates_v8_to_v9_with_revisions_and_folder_default_template`
- `db::tests::note_revisions_dedup_cap_restore_and_folder_default_template`
- `db::tests::builtin_template_update_rejected_and_bookmark_label_updates`
- `src/components/workspace/NoteHistoryPanel.test.tsx`
- `src/components/settings/TemplatesTab.test.tsx`
- `src/components/Sidebar.test.tsx` (default template selection)

---

## `W5-3` — Key Moments Bookmark Manager & Speaker Talk-Time Breakdown

### Backend
- **`db/bookmarks.rs`:** added `update_bookmark(id, label)` (trims, caps to 160 chars, returns `NotFound` when missing).
- **`commands/recording.rs` & `lib.rs`:** added and registered `update_meeting_bookmark` IPC.

### Frontend UI
- **`AudioPlayerBar.tsx`:** compact `★` bookmark button beside the speed `<select>` (`Bookmark current playback position`).
- **`useMeetingActions.ts` & `useTauriEvents.ts`:**
  - `meeting-bookmark-added` keeps `bookmarks` sorted by `timestampMs`.
  - `handleAddPlaybackBookmark` calls `api.addMeetingBookmark`; in Tauri mode it relies on the backend event to update `bookmarks`, append `- ★ [MM:SS]` to `manualNotes`, and show the toast without duplicating notifications; browser preview mode updates state and toasts locally.
  - Added `handleUpdateBookmark` and `handleDeleteBookmark`.
- **`KeyMomentsSection.tsx`** (rendered in `TranscriptTab.tsx` below `SpeakerBar`): native `<details>` disclosure listing `[MM:SS]` seek buttons, inline label edit form with IME-safe Enter handling, and delete controls.
- **`transcriptUtils.tsx` & `SpeakerControls.tsx`:**
  - Computes per-speaker talk-time percentages and durations (`computeSpeakerTalkStats`, `formatTalkDuration`).
  - Displays `· <pct>%` on speaker filter pills and a slim proportional talk-ratio bar (`role="img"`, full text `aria-label`).
  - Added one-click **Copy** button copying `[MM:SS] Speaker: text` lines to the clipboard.

### Tests
- `src/components/drawer/KeyMomentsSection.test.tsx`
- `src/components/drawer/SpeakerControls.test.tsx` (talk-time %, ratio bar `aria-label`, copy transcript)
- `src/components/AudioPlayerBar.test.tsx` (playback bookmark button)
