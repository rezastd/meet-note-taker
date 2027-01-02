# Folio Wave 6 Specifications (`W6-1` – `W6-3`)

Wave 6 introduces SQLite schema v10 with pinned meetings and transactional multi-select bulk actions, adds one-click idempotent meeting prep notes from upcoming calendar events, ships hardened batch `.zip` archive export (Markdown and Editorial HTML) with per-folder export, and adds a native `<dialog>` keyboard shortcuts cheatsheet.

---

## `W6-1` — Pinned Meetings & Multi-Select Bulk Actions (Schema v10)

### Database Schema v10 (`src-tauri/src/db/`)
- Bumped `SCHEMA_VERSION = 10` in `migrations.rs` with a `9 =>` migration arm adding:
  - `meetings.is_pinned INTEGER NOT NULL DEFAULT 0`.
  - Index `idx_meetings_pinned` on `meetings(is_pinned DESC, created_at DESC)`.
- **`db/meetings.rs`:**
  - Added `pub is_pinned: bool` to `MeetingSummary` and `MeetingDetail`.
  - Updated `map_meeting_summary`, `get_meeting`, and `list_meetings` (`ORDER BY m.is_pinned DESC, m.created_at DESC` for the unfiltered listing; `m.is_pinned` selected in FTS queries).
  - Added `set_meeting_pinned(id, pinned)` and transactional, deduplicated bulk operations: `bulk_set_meetings_folder(ids, folder_id)`, `bulk_add_tag_to_meetings(ids, tag)` (with FTS5 rebuild via `rebuild_fts_conn`), and `bulk_delete_meetings(ids)` (clearing `meetings_fts` + `chunks_fts` and returning deleted audio paths).

### IPC (`src-tauri/src/commands/meetings.rs`, `src-tauri/src/lib.rs`)
- Registered `set_meeting_pinned`, `bulk_move_meetings_to_folder`, `bulk_add_tag_to_meetings` (with best-effort Obsidian sync for updated notes), and `bulk_delete_meetings` (rejecting deletion of an active recording and unlinking only regular files checked via `symlink_metadata`).

### Frontend (`src/`)
- `types/index.ts` & `lib/tauri.ts`: added `isPinned: boolean`, updated demo mocks, bumped mock `createBackup` `schemaVersion` to `10`, and added `setMeetingPinned`, `bulkMoveMeetingsToFolder`, `bulkAddTagToMeetings`, and `bulkDeleteMeetings`.
- `components/SidebarBulkBar.tsx`: accessible `role="toolbar"` (`aria-label="Bulk meeting actions"`) with selection count, `Select all` / `Clear`, move-to-folder `<select>`, inline IME-safe tag form, `.zip` (Markdown) and `HTML` (Editorial HTML `.zip`) export buttons, and destructive delete button.
- `components/Sidebar.tsx`: renders a `Pinned` group before `Today`/`Yesterday`/`Earlier`, `Select` toggle (`aria-pressed`), checkboxes in selection mode (skipping the active `recordingMeetingId` row), and `Pin`/`Unpin` toggle buttons (`aria-pressed`, `aria-label`) outside selection mode.
- `components/workspace/WorkspaceMetadata.tsx` & `components/MeetingWorkspace.tsx`: inline `Pin`/`Pinned` toggle pill (`aria-pressed`).
- `components/CommandPalette.tsx`: `Pin meeting` / `Unpin meeting` command.
- `useMeetingActions.ts` & `App.tsx`: added `handleTogglePin`, `handleBulkMoveToFolder`, `handleBulkAddTag`, `handleBulkDeleteMeetings`, and `pendingBulkDeleteIds` confirmation `ConfirmDialog`.

### Tests
- `db::tests::migrates_v9_to_v10_with_is_pinned_and_bulk_ops`
- `src/components/Sidebar.test.tsx` (`Pinned` group ordering, pin toggle without row selection, selection mode + `SidebarBulkBar` actions skipping live recording)
- `src/components/CommandPalette.test.tsx` (`Unpin meeting` command)

---

## `W6-2` — One-Click Meeting Prep Notes from Calendar Events

### Backend (`src-tauri/src/`)
- **`db/calendar.rs`:** added `find_meeting_by_calendar_event(event_id)`.
- **`calendar.rs`:**
  - `format_prep_notes(event, brief)`: formats scheduled local time, attendees, location, prior related meeting title/date/preview, open action items (with owners and due dates), and an `### Agenda & Notes` starter bullet.
  - `create_or_open_meeting_from_calendar_event(db, event_id, folder_id)`: idempotently returns the existing meeting linked to `event_id` when present; otherwise creates a new meeting inheriting the explicit folder (or prior brief's folder) and that folder's `default_template_id`, links `calendar_event_id`, and stores the formatted prep notes.
- **`commands/actions_calendar.rs` & `lib.rs`:** added and registered `create_meeting_from_calendar_event`.

### Frontend (`src/`)
- `lib/tauri.ts`: added `createMeetingFromCalendarEvent` with browser preview fallback.
- `components/EmptyWorkspace.tsx`: accepts optional `upcomingEvents` prop (falling back to fetching `api.listCalendarEvents()` when omitted) and renders a sibling **Prep note** button on each upcoming event card without nesting buttons.
- `components/Sidebar.tsx`: renders a collapsible native `<details>` `Upcoming (N)` disclosure (keeping the native marker visible; no headings or buttons inside `<summary>`) with **Prep** buttons.
- `components/CommandPalette.tsx`: adds `Prep: <event title>` commands for upcoming events.
- `useMeetingActions.ts` & `App.tsx`: loads `upcomingEvents` on mount and refreshes whenever `SettingsModal` closes; `handlePrepCalendarEvent` switches back to meetings mode, selects the created/reopened prep meeting, and opens the right drawer.

### Tests
- `calendar::tests::creates_prep_meeting_idempotently_with_prior_brief_and_folder_template`
- `src/components/EmptyWorkspace.test.tsx` (`Prep note` button)
- `src/components/Sidebar.test.tsx` (`Upcoming` disclosure `Prep` button)
- `src/components/CommandPalette.test.tsx` (`Prep: Elena 1:1` command)

---

## `W6-3` — Hardened Batch Export Bundle (`.zip`) & Native `<dialog>` Keyboard Shortcuts Cheatsheet

### Backend (`src-tauri/src/`)
- **`export.rs`:**
  - Extracted `rename_export_temp` (reused across single-file write, WAV copy, and `.zip` archive creation, with explicit regular-file removal on Windows before `rename`).
  - Added `write_validated_meetings_zip(meetings, dest, format, include_transcript)`: validates `.zip` target via `validate_export_target_path` (extension allowlist, parent traversal, symlink rejection), writes to an exclusive sibling temp file (`create_new(true)`), deduplicates `YYYY-MM-DD <sanitized-title>.<md|html>` filenames case-insensitively with ` (2)`, ` (3)`, …, removes partial temp files on error, and atomically swaps into place.
- **`commands/system.rs` & `lib.rs`:** added and registered `export_meetings_bundle(window, app, state, meeting_ids, format, include_transcript)` using a Rust-owned native Save dialog (`"ZIP Archive"` / `&["zip"]`, default `folio-export-<YYYYMMDD>.zip`).

### Frontend (`src/`)
- `lib/tauri.ts` & `useMeetingExports.ts`: added `exportMeetingsBundle` and `handleExportBundle(meetingIds, format)` with deduplication and desktop-only guard toast in browser preview.
- `components/SidebarFolders.tsx`: optional `onExportFolder` download icon button (hover/focus visible when `folder.meetingCount > 0`).
- `components/CommandPalette.tsx`: `Export visible meetings as Markdown (.zip)`, `Export visible meetings as HTML (.zip)`, and `Keyboard shortcuts (?)`.
- `components/ShortcutsModal.tsx` & `styles/app.css`: lazy-loaded native `<dialog>` cheatsheet styled with `dialog:modal`, `dialog::backdrop`, and `.folio-native-dialog[open]` rules (no redundant `role="dialog"`, `aria-modal`, manual focus trap, or manual `Escape` handler), `closedby="any"` with pointer bounding-rect light-dismiss fallback and jsdom `showModal` fallback, `<h1>` title, `autoFocus` close button, real implemented editor/player shortcuts (`EditorialMarkdownEditor` & `AudioPlayerBar`), configured global OS hotkeys from `settings`, and **Customize hotkeys** link to Settings → Audio & Detection (`"audio"`).
- `components/Sidebar.tsx` (`SidebarFooter`) & `App.tsx`: `Keyboard` icon button in the footer and global `?` listener (ignoring editable elements and modifier keys).

### Tests
- `export::tests::writes_validated_meetings_zip_deduping_names_and_rejecting_bad_targets`
- `src/components/ShortcutsModal.test.tsx` (native `<dialog>`, no redundant `role="dialog"` / `aria-modal`, configured hotkeys, **Customize hotkeys** navigation)
- `src/components/Sidebar.test.tsx` (folder export button visibility when `meetingCount > 0`)
- `src/components/CommandPalette.test.tsx` (batch `.zip` Markdown/HTML and shortcuts commands)
