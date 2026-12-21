# Folio — P0/P1 Improvement Specs

Status: all specs implemented (Spec 0, P0-1–P0-4, P1-5–P1-7). Written against the current code (Tauri v2 + React 19,
`src-tauri/src/db.rs`, `src-tauri/src/lib.rs`, `.github/workflows/release.yml`).
Each spec was built independently and verified with the full local gates.

| # | Spec | Priority | Est. | Depends on |
|---|------|----------|------|------------|
| 0 | DB migration runner (`PRAGMA user_version`) | Prereq | 0.5 d | — |
| 1 | Auto-updater | P0 | 2–3 d | Release signing |
| 2 | Backup / restore (+ optional encryption) | P0 | 3–5 d | Spec 0 |
| 3 | CI gate + frontend tests | P0 | 1–2 d | — |
| 4 | CSP + asset-protocol hardening | P0 | 1–2 d | Self-hosted fonts |
| 5 | Structured action items | P1 | 3–4 d | Spec 0 |
| 6 | Calendar context (.ics first, OAuth later) | P1 | Phase 1: 2 d | Spec 0 |
| 7 | Cross-meeting Ask AI + semantic search | P1 | 4–6 d | Spec 0 |

Recommended build order: **0 → 3 → 4 → 1 → 2 → 5 → 6 → 7.**

---

## 0. Prerequisite: DB migration runner — IMPLEMENTED

Implemented in `src-tauri/src/db.rs` (`SCHEMA_VERSION = 1`, `schema_version`,
`backup_before_migration`, `apply_migrations`) with 5 tests (fresh stamp,
legacy baseline preserving rows, idempotent reopen, backup snapshot +
never-overwrite, newer-version rejection).

**Problem.** `Database::init_schema` in `src-tauri/src/db.rs` runs one
`CREATE TABLE IF NOT EXISTS` batch. Specs 2, 5, 6, 7 all add tables/columns;
without versioned migrations the first schema change that alters an existing
table (not just adds one) will corrupt upgrades silently.

**Design.**

- Read `PRAGMA user_version` on open. `0` = legacy DB (run current batch, then
  stamp `1`). Each migration `migrate_vN` runs in one transaction and bumps
  `user_version` as its last step.
- Keep `CREATE IF NOT EXISTS` for fresh installs; migrations only contain
  deltas (`ALTER TABLE … ADD COLUMN`, new tables, indexes, FTS rebuilds).
- Back up `folio.db` to `folio.db.pre-migration-v<N>` before the first
  non-trivial migration runs (cheap insurance; Spec 2 reuses the mechanism).

**Acceptance.** Opening a v1-shaped fixture DB applies migrations idempotently;
opening twice is a no-op; existing 67 Rust tests pass unchanged.

---

## P0-1. Auto-updater — IMPLEMENTED (action required: set the signing secret)

Implemented: `tauri-plugin-updater` + `tauri-plugin-process` (least-privilege
capabilities: `updater:default`, `process:allow-restart`); pubkey + GitHub
Releases `latest.json` endpoint + `dialog: false` + Windows passive install
mode in `tauri.conf.json`; `TAURI_SIGNING_PRIVATE_KEY` env and
`updaterJsonPreferNsis: true` in `release.yml`; JS-driven checks in
`src/lib/updater.ts` + `src/useUpdater.ts` (15 s after launch, once per
session, gated on onboarding + Strict Local-Only, banner deferred while
recording/transcribing, skip-version in localStorage), `UpdateBanner`
component, and a Settings → About tab with manual check. 41 frontend tests
pass, including updater gating/banner tests.

**Still required from the maintainer before the next `v*` release tag:**
the Ed25519 private key was generated to `.secrets/folio-updater.key`
(gitignored, mode 600). Back it up offline (password manager), set the
GitHub secret (`gh secret set TAURI_SIGNING_PRIVATE_KEY < .secrets/folio-updater.key`
or the web UI), then delete the local copy. Until the secret exists, do not
tag a release. Publishing the draft release is the rollout switch
(`/releases/latest/` ignores drafts). End-to-end update was not exercised
in a real WebView during development — verify once with a published test
release (one version bump) on macOS and Windows.

**Problem.** `.github/workflows/release.yml` publishes installers, but
`src-tauri/tauri.conf.json` has no updater plugin, so installed copies never
learn about new versions.

**Scope.**

- Add `tauri-plugin-updater` + `tauri-plugin-process` (restart after install).
- Generate an Ed25519 signing keypair once. Public key → `plugins.updater.pubkey`
  in `tauri.conf.json`. Private key → GitHub secret `TAURI_SIGNING_PRIVATE_KEY`
  (+ password secret if set). *Losing this key permanently breaks updates.*
- Release workflow: set `createUpdaterArtifacts: true` on `tauri-action` so it
  emits `latest.json` + `.sig` files; attach them to the draft release.
- Endpoint: `https://github.com/<owner>/<repo>/releases/latest/download/latest.json`.
- Check policy: on startup (once, after 10 s, only on `stable` channel) and
  manually via Settings → About → “Check for updates”. Prompt UI: non-modal
  banner with release notes, **Install & restart**, **Later**, and a
  `update_skip_version` setting (KV pattern in `seed_default_settings`) for
  “skip this version”.
- **Strict Local-Only interaction:** the update check is an outbound HTTPS
  request, so it must pass through `security::enforce_network_policy`
  (`src-tauri/src/security.rs`) and be silently suppressed when
  `strict_local_only` is on (with a tooltip explaining why in Settings).
- **macOS risk (flagged):** the updater replaces the app bundle. Ad-hoc signed
  local builds lose ScreenCaptureKit (`folio-sck-audio`) TCC grants on every
  update; Developer ID signing (already supported by CI secrets) is stable.
  Document this; do not promise seamless updates for ad-hoc builds.

**Out of scope.** Beta channel, staged rollouts, delta updates.

**Acceptance.** CI draft release produces `latest.json` with signatures for
Universal macOS + Windows NSIS/MSI; an installed build detects, downloads,
verifies, installs, and restarts into the new version; tampered-signature
artifact is rejected; check is skipped under Strict Local-Only.

---

## P0-2. Backup / restore (portable archive, optional encryption) — IMPLEMENTED

Implemented in `src-tauri/src/backup.rs` (both phases): streaming zip
(`VACUUM INTO` snapshot + referenced recordings + redacted settings +
manifest), atomic replace into place, restore via detach/swap/reattach with
rollback to `pre-restore-<ts>/`, audio-path rewrite into the restored
recordings dir, settings merge that never touches keychain flags, and
startup-scheduled daily/weekly backups. Encryption uses Argon2id +
XChaCha20-Poly1305 in a chunked streaming format (`FOLIOENC1`: salt header,
1 MiB chunks with random nonces and index/last-flag AEAD associated data)
instead of a single in-memory blob, so multi-GB libraries stream without
buffering. Privacy tab gains folder/schedule controls, optional passphrase
creation, and a pick → inspect → unlock → restore → restart flow. Covered
by 4 Rust round-trip tests (two-library restore, encrypted
wrong-passphrase rejection leaving data intact, recording refusal,
newer-schema refusal) and PrivacyTab component tests. Note: Tauri embeds
`tauri.conf.json` at compile time — a binary built before a config edit
keeps the old embedded config (this bit the updater pubkey once); rebuild
after config changes.

**Problem.** All user data lives in one SQLite file + `recordings/` WAVs under
the app-data dir, plaintext, with only per-meeting Markdown export
(`src-tauri/src/export.rs`). Disk failure or a bad migration = total loss.

**Design — Phase 1 (unencrypted portable archive, `.folio-backup` = zip).**

Reuse the existing `zip` crate dependency. Archive layout:

```text
manifest.json        { appVersion, schemaVersion (user_version), createdAt,
                       meetingCount, recordingCount, hasAudio }
folio.db             snapshot via `VACUUM INTO 'folio-snapshot.db'` (WAL-safe;
                     never copy the live -wal/-shm files)
settings.json        redacted AppSettings (API keys are keyring-only; record
                     only which slots exist, never values)
recordings/<id>.wav  only files actually referenced by meetings.audio_path
```

Commands (registered in `lib.rs` `generate_handler!`, wrapped in
`src/lib/tauri.ts` with demo-mode fallbacks like every other command):
`create_backup(path)`, `inspect_backup(path) -> BackupManifest`,
`restore_backup(path)`.

Restore procedure: refuse while recording/transcribing; validate manifest
`schemaVersion` ≤ current; extract to a temp dir beside the data dir; move the
current `folio.db` + `recordings/` aside to `pre-restore-<ts>`; move the new
files in; reopen DB (migrations run via Spec 0); reindex FTS. Any failure
before the swap leaves the live data untouched.

Settings → Privacy adds: backup folder picker, **Back up now**, **Restore…**,
and optional scheduled auto-backup (`backup_interval`: `manual|daily|weekly`,
`backup_folder` KV settings; check on startup like retention cleanup).

**Design — Phase 2 (optional encryption).** Same archive, encrypted as one
blob with XChaCha20-Poly1305 (`chacha20poly1305` crate) under a key derived
with Argon2id from a user passphrase. Passphrase is never stored. Restore
prompts for it; wrong passphrase fails AEAD verification before any extraction.
(Alternative considered: the `age` encryption format — prefer it only if we
also want CLI interoperability; the crate route is simpler to ship.)

**Acceptance.** Round-trip Rust test (pattern follows existing tmp-dir tests in
`db.rs`): create 2 meetings + WAVs → backup → wipe → restore → meetings,
transcripts, and playback identical; backup taken mid-recording is refused;
restored older-schema DB migrates cleanly; Phase 2 wrong-passphrase restore
leaves data untouched.

---

## P0-3. CI gate + frontend tests — IMPLEMENTED

Implemented: `.github/workflows/ci.yml` (frontend typecheck/test/build +
Rust tests on macOS/Windows), Vitest + Testing Library with 28 tests
(`timestamps`, `languages`, `MarkdownWithTimestamps`, `AskAiTab`), and
`npm test`. Note: jsdom is pinned to `^26.1.0` — jsdom 27's ESM-only
dependency chain fails to load under Node 20. Two pre-existing Windows-only
tests in `models/manager.rs` were platform-fixed (pure `_for_os` variant /
`#[cfg(windows)]`) so the macOS CI leg is green; clippy/fmt remain phase 2.

**Problem.** The only workflow is tag-triggered releases. The 67 Rust tests
run nowhere automatically, there are zero frontend tests, and `package.json`
has no `test` script.

**Design.**

- New `.github/workflows/ci.yml` on `pull_request` + push to `main`:
  - **frontend** job (ubuntu, Node 20, `npm ci` cache): `npm run typecheck`,
    `npm test`, `npm run build`.
  - **rust** job (matrix `macos-latest`, `windows-latest`): `cargo test
    --manifest-path src-tauri/Cargo.toml`. macOS runners ship clang/Xcode CLT,
    so `build.rs` compiling `macos/sck_audio.m` works in CI (verify on first
    run; this is the main unknown).
  - Optional phase 2: `cargo clippy -- -D warnings`, `cargo fmt --check` —
    enable only after the tree is clean, to avoid a big-bang cleanup PR.
- Frontend tests with **Vitest + Testing Library**: start with pure modules
  (`src/lib/timestamps.ts`, `src/lib/languages.ts`, markdown/timestamp
  rendering) and the highest-traffic components (Sidebar search/filter,
  AskAiTab states, RecordingBar). Mock `@tauri-apps/api` invoke at the
  `src/lib/tauri.ts` seam — do not add Tauri WebDriver E2E in this spec.
- Add `"test": "vitest run"` to `package.json`; document in README “Build,
  Typecheck & Tests”.

**Acceptance.** A PR with a deliberate type error or failing Rust test goes
red; `main` is green on both OSes; frontend suite covers the four listed
areas with meaningful assertions (not renders-only smoke tests).

---

## P0-4. CSP + asset-protocol hardening — IMPLEMENTED

Implemented: all 30 Google Fonts faces self-hosted as woff2 in
`src/assets/fonts/` with generated `src/styles/fonts.css` (unicode-ranges
preserved; small subsets inline as `data:` in the build, covered by
`font-src 'self' data:`); Google Fonts links removed from `index.html`;
production CSP + `devCsp` in `tauri.conf.json`; asset scope narrowed to
`$APPDATA/**` + `$LOCALAPPDATA/**` (verified: no `asset://` usage anywhere;
playback uses the loopback Range server). One deliberate deviation from the
draft CSP above: `img-src` also allows `https:` so remote images embedded in
Markdown meeting notes keep rendering (images cannot execute script).
Verified by build audit (no external refs in `dist/index.html`, no
eval/Function/iframe surface in `src/`) and `cargo check` accepting the
config; a manual devtools-console pass inside `tauri dev` is still worth
doing once on each OS.

**Problem.** `app.security.csp: null` and asset scope `["**"]` in
`tauri.conf.json` effectively disable the WebView sandbox. Meanwhile
`index.html` loads Google Fonts from CDN, which both forces a permissive CSP
and breaks offline/Strict-Local-Only first paint.

**Design.**

1. **Self-host fonts.** Download the three families already in use
   (Newsreader, Plus Jakarta Sans, JetBrains Mono) as woff2 into
   `src/assets/fonts/`, declare `@font-face` in `src/styles/`, drop the
   `index.html` preconnect/stylesheet links. Removes the only third-party
   origin and makes the app fully offline-capable.
2. **CSP** (production; Tauri v2 `devCsp` keeps Vite HMR working in dev):

   ```text
   default-src 'self';
   script-src 'self';
   style-src 'self' 'unsafe-inline';
   img-src 'self' asset: data: blob:;
   font-src 'self' data:;
   media-src 'self' http://127.0.0.1:* http://localhost:*;
   connect-src 'self' ipc: http://ipc.localhost https://ipc.localhost;
   object-src 'none'; base-uri 'self'; frame-ancestors 'none'
   ```

   Notes: `'unsafe-inline'` for styles is required today because components
   set CSS custom properties via inline `style=` everywhere; tightening to
   hash-based styles is a separate cleanup. `media-src` allows only the
   loopback Range server (`audio/server.rs`, ephemeral port, token path).
   All cloud STT/LLM/sync traffic goes through Rust (`reqwest`), never the
   WebView, so no external `connect-src` is needed — verify with a grep for
   `fetch(` in `src/` during implementation.
3. **Asset protocol:** narrow scope from `**` to
   `["$APPDATA/**", "$LOCALAPPDATA/**"]`. Recordings/imports already land in
   the app-data `recordings/` dir. Before merging, grep `asset:` usage and
   confirm imported files are copied (not referenced in place); the Obsidian
   vault is written by Rust, not the WebView, so it needs no scope.

**Acceptance.** App runs identically (record, play back with seeking, markdown
render, sync dialogs) with CSP on and no console CSP violations in devtools;
`asset://` returns 403-equivalent errors outside the app-data dir; app boots
with network disabled and correct fonts.

**Rollback.** CSP is one config block; if a violation surfaces late, relax the
single directive rather than reverting the whole spec.

---

## P1-5. Structured action items — IMPLEMENTED

Implemented on schema v2 (`action_items` table + fingerprint column via the
Spec 0 migration runner, with pre-migration snapshot). Extraction runs as a
best-effort non-streaming pass after both manual Enhance and post-meeting
auto-enhance (`llm/action_items.rs`), before Obsidian/sync so every surface
includes the checklist. The strict-JSON parser (`llm/prompts.rs`) returns
`None` on malformed responses (stored items untouched) and drops individual
bad rows; owners resolve against meeting speakers, fuzzy dates become
null, evidence `[MM:SS]` becomes `evidence_start_ms`. Reconciliation by
sha256 fingerprint preserves user-edited and completed rows. UI: drawer
**Actions** tab (grouped open/done, inline title/owner/due editing,
click-to-seek evidence chips, add/delete, overdue highlighting) plus a
sidebar overdue badge. Export markdown, Notion blocks, and all webhook
formats (JSON field, Slack sections, Discord description) carry the
checklist rendered from the table, and the sync content hash includes it.
Covered by migration/reconcile/validation DB tests, parser tests, export
render test, and ActionsTab component tests. Deliberate deviation: sync
uses one shared rendered-Markdown field rather than native Notion `to_do`
blocks, keeping block conversion identical across targets.

**Problem.** Enhance prompts (`llm/prompts.rs`) ask for action items with
owner/deadline *inside Markdown text*. They can't be tracked, filtered,
reminded about, or exported — and Ask AI has to re-derive them per question.

**Design.**

New table (via Spec 0 migration):

```sql
CREATE TABLE action_items (
    id TEXT PRIMARY KEY,
    meeting_id TEXT NOT NULL REFERENCES meetings(id) ON DELETE CASCADE,
    title TEXT NOT NULL,
    owner_speaker_key TEXT,          -- maps to speakers.speaker_key; NULL = unassigned
    owner_name TEXT,                 -- denormalized display name at extraction time
    due_date TEXT,                   -- ISO date, NULL if not mentioned; never invented
    status TEXT NOT NULL DEFAULT 'open',   -- open | done | dropped
    evidence_start_ms INTEGER,       -- transcript timestamp where it was agreed
    fingerprint TEXT NOT NULL,       -- sha256(normalized title + owner) for reconciliation
    source TEXT NOT NULL DEFAULT 'llm',    -- llm | user
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX idx_action_items_open ON action_items(status, due_date);
```

**Extraction.** After `enhance_meeting_notes` streaming completes (and after
post-transcription auto-enhance), run one additional non-streaming LLM call
reusing `llm/client.rs`, with a `build_action_items_messages` prompt in
`prompts.rs` modelled on `build_title_messages`: input is the enhanced notes +
`format_transcript_for_llm` output; output is **strict JSON only**:

```json
{ "items": [{ "title": "Send pricing page to Elena", "owner": "You",
              "due": "2026-12-24", "evidence": "04:12" }] }
```

Rules in prompt: only commitments actually stated; `owner` must be an exact
speaker display name (validated against the meeting's speakers, else
unassigned); `due` only if a date/time was mentioned, resolved relative to
`meeting.created_at`; fuzzy dates (“next week”) stay `null` with the phrase
kept in `title`. Parsing: strip code fences, `serde_json` decode, drop invalid
rows individually (one bad row never fails the meeting). Providers without
JSON mode are fine — this is prompt-enforced, like titles today.

**Reconciliation on re-enhance/retranscribe.** Delete-and-reinsert would
destroy user edits, so match by `fingerprint`:
matching open rows update `due_date`/`evidence_start_ms`; rows the user marked
`done`/`dropped` or edited (`source = 'user'` or `status != 'open'`) are kept
and never overwritten; unmatched previous LLM rows are deleted. Runs only
when a fresh extraction succeeded — a failed extraction leaves old rows intact.

**Commands/UI.**

- `list_action_items(status?, meeting_id?)`, `update_action_item(id, patch)`
  (title/owner/due/status), `add_action_item(input)`, `delete_action_item(id)`.
- New “Actions” section in the right drawer (sibling of Transcript/Ask AI):
  grouped Open / Done, checkbox toggles, inline owner + due editing, click
  evidence timestamp → seek (reuses `MarkdownWithTimestamps` behaviour).
  Empty state explains items are extracted after Enhance.
- Sidebar badge: count of open overdue items (cheap, high-signal).
- Export: `render_meeting_markdown` gains a `## Action Items` checklist
  (`- [ ] **Owner:** title (due …)`) sourced from the table, not the LLM text.
  The enhance system prompt keeps its Markdown section for readability, but
  the table is now the source of truth for export/sync.
- Sync: append the same checklist to Notion/Webhook payloads
  (`src-tauri/src/sync/`) behind the existing auto-sync flow — no new targets.

**Reminders (phase 2, optional).** Local notifications via the existing
notification plugin when `due_date` is today and the item is open; respects
OS permission denial silently.

**Acceptance.** Fixture meeting with a known commitment extracts one open
item with correct owner + evidence seek; re-enhance doesn't duplicate or
resurrect a user-completed item; malformed LLM JSON yields zero items and a
logged warning, never an error to the user; export shows the checklist.

---

## P1-6. Calendar context — PHASE 1 IMPLEMENTED (OAuth phase 2 deferred)

Implemented on schema v3 (`calendar_events` + `meetings.calendar_event_id`):
.ics file import and secret-URL subscription (keychain slot
`calendar_ics_url`, refreshed at startup and every 6 h, blocked under
Strict Local-Only) parsed with the `icalendar` crate
(chrono-tz + recurrence features): UTC/TZID/floating/all-day starts,
RRULE/RDATE/EXDATE expansion into per-occurrence rows over a rolling
[-30d, +180d] window, idempotent upserts by `(source, external_id)`.
Record-start matching (±10 min tolerance) links new meetings and adopts
the event title when the meeting title is still the generated default.
Attendee speaker hints run after transcription: unique first-token
matches upgrade partial names to full attendee names, and exact-count
generic speakers are assigned remaining attendees in order (local speaker
never renamed). Settings → Calendar manages sources and lists the next 14
days; the empty workspace shows the next 3 events with a pre-meeting
brief (most recent earlier meeting sharing an attendee or title tokens,
plus its open action items). Google/Outlook OAuth remains phase 2 as
specced. Covered by parser (TZID conversion, recurrence, all-day),
upsert-idempotency, window-tolerance, hints, brief, and v2→v3 migration
tests plus CalendarTab/EmptyWorkspace component tests.

**Problem.** Folio knows a call started (meeting detection) but nothing about
*which* call: titles stay `Meeting Dec 17, 09:16`, attendees are unknown, and
the user manually renames everything afterwards.

**Phase 1 — .ics (no OAuth, ships first).**

- `calendar_events` table: `id, title, start_at, end_at, attendees_json,
  location, url, source ('ics_file'|'ics_url'), external_id, created_at`.
  Uniqueness on `(source, external_id)` for idempotent re-import.
- Import paths: file picker (.ics, parse with a Rust iCal parser — add
  `icalendar` crate or a minimal VEVENT parser; prefer the crate) and optional
  secret iCal URL subscription refreshed on startup + every 6 h in background.
  URL fetch goes through `enforce_network_policy` (blocked in Strict
  Local-Only, like everything else).
- UI: Settings → Calendar (import/subscribe, list next 14 days, remove) and
  a “Upcoming” strip on the empty workspace / sidebar header.
- **Auto-title on record:** when recording starts (manual or detected) within
  `[start − 10 min, end + 10 min]` of an event, prefill the meeting title with
  the event title and stash attendee names as speaker-name *hints*:
  diarization display names match attendees by fuzzy name match first
  (`remote_0 → Elena` if “Elena Park” is an attendee and unique) — user can
  still rename/merge. Store `calendar_event_id` on the meeting (Spec 0
  migration adds the nullable column).
- **Pre-meeting brief (phase 1.5):** clicking an upcoming event shows last
  meeting with shared attendees/title tokens (FTS5 query) + its open action
  items (Spec 5). No LLM call needed.

**Phase 2 — Google OAuth (later, deliberately).** PKCE loopback flow;
access/refresh tokens in OS Keychain via `security.rs` slots
(`calendar_google_token`); calendars list + events sync replace/augment .ics.
Known cost: Google’s OAuth verification process for public apps — do not start
Phase 2 until Phase 1 proves users connect calendars at all. Outlook/Microsoft
Graph is a follow-up after Google, reusing the same `calendar_events` table
with `source = 'graph'`.

**Out of scope.** Writing events back to the calendar, invites/RSVP, meeting
join links launching (the detected app already opens the call).

**Acceptance.** Importing a 3-event .ics shows them correctly time-zoned;
starting a recording inside an event window titles the meeting and suggests
attendee speaker names; re-import updates instead of duplicating; Strict
Local-Only blocks URL subscription refresh without breaking file import.

---

## P1-7. Cross-meeting Ask AI + semantic search

**Status: implemented.** Schema v4 chunks (`chunks`, `chunks_fts`,
`library_qa_messages`), rebuild hooks after transcription automation and
manual/auto enhance, BM25 + optional provider-embedding retrieval fused by
reciprocal-rank fusion, Ask-tab "All meetings" mode with citation chips,
and a sidebar semantic-search toggle. `local_only` chunks are excluded for
non-loopback providers (and never embedded remotely). Known phase-1 limits:
chunks go stale after manual transcript edits until the next rebuild, and
the sidebar toggle reorders within the existing date groups.

**Problem.** `build_qa_messages` (`llm/prompts.rs`) stuffs one meeting’s
entire notes + transcript into the system prompt, and `qa_messages` is keyed
by `meeting_id`. There is no way to ask “what did we decide about pricing
across all calls?”, and Sidebar search is keyword-only FTS5
(`db::list_meetings(query)`).

**Design — retrieval first, generation second.** The pattern already used for
single-meeting QA (stream via `stream_chat_completion_cancelable`, persist
history) is kept; only context assembly changes.

New tables (Spec 0 migration):

```sql
CREATE TABLE library_qa_messages (   -- cross-meeting threads
    id TEXT PRIMARY KEY, role TEXT NOT NULL, content TEXT NOT NULL,
    citations_json TEXT NOT NULL DEFAULT '[]', created_at TEXT NOT NULL);
CREATE TABLE chunks (
    id TEXT PRIMARY KEY,
    meeting_id TEXT NOT NULL REFERENCES meetings(id) ON DELETE CASCADE,
    kind TEXT NOT NULL,              -- 'transcript' | 'notes'
    start_ms INTEGER, end_ms INTEGER,
    text TEXT NOT NULL,
    embedding BLOB,                  -- optional, see Phase 2
    updated_at TEXT NOT NULL);
CREATE INDEX idx_chunks_meeting ON chunks(meeting_id, start_ms);
```

- **Chunking:** transcript chunks ≈ 45 s windows aligned to segment
  boundaries (reuse `format_timestamp_ms` cited ranges); notes chunks ≈ 1,500
  chars with overlap. Rebuilt per meeting by `rebuild_chunks(meeting_id)`,
  called after final transcription and after enhance (same hooks as action
  item extraction — one post-processing step, three consumers).
- **Phase 1 retrieval (no embeddings):** FTS5 over `chunks.text` (add a
  `chunks_fts` virtual table mirroring `meetings_fts`), BM25 top-8, plus a
  recency/title-match boost. This alone answers most “what did we decide…”
  questions and needs zero new infra.
- **Phase 2 retrieval (semantic):** embeddings via the configured LLM
  provider’s OpenAI-compatible `/v1/embeddings` endpoint (many local servers
  and all cloud providers expose it); embed chunks at rebuild time, store
  `f32` vectors as BLOB, cosine-rank in Rust (library sizes here are
  thousands of chunks — brute force is fine, no vector DB). If the provider
  has no embeddings endpoint, silently stay on BM25. Hybrid rank: BM25 top-20
  ∪ semantic top-20, merged by normalized score. Guarded by
  `strict_local_only` through the existing network policy.
- **Answering:** new `build_library_qa_messages(question, history, hits)`
  prompt: hits rendered as `[{meeting title} · {date}] [MM:SS] Speaker: text`
  blocks; model must cite(`[MM:SS]` + meeting) per claim and say “not found
  in your meetings” rather than guess (same grounding rule as today). Persist
  citations_json with the assistant row so the UI can render source chips.
- **Commands/UI:** `ask_library_ai(question, stream_id)` mirroring
  `ask_meeting_ai`; `list_library_qa()`, `clear_library_qa()`. UI: a mode
  toggle in the drawer Ask tab — “This meeting” (existing) / “All meetings”
  (new) — or a dedicated Library chat view from the sidebar. Source chips
  click through: open meeting + seek via existing audio-server URL and
  `start_ms`. Sidebar search gains a “Semantic” toggle in Phase 2 only;
  keyword search behaviour is unchanged in Phase 1.
- **Privacy interaction:** library QA follows the strictest rule — if *any*
  contributing meeting has `local_only = true`, those chunks are excluded
  from cloud-provider calls and the answer notes the exclusion; under global
  Strict Local-Only the configured provider must be loopback (already
  enforced by `enforce_network_policy`).

**Acceptance.** Question spanning two fixture meetings answers with citations
to both, chips seek to the right timestamps; a `local_only` meeting’s content
never appears in a cloud-answered response; deleting a meeting removes its
chunks (FK cascade) and stale citations render as unavailable, not errors;
BM25-only mode (embeddings disabled/unavailable) still passes the same
fixture test.

---

## Cross-spec notes

- Every new command follows the established pattern: Rust handler →
  `generate_handler!` in `lib.rs` → typed wrapper in `src/lib/tauri.ts`
  (with demo-mode mock data) → types in `src/types/index.ts`. Settings are
  KV rows via `seed_default_settings` + `AppSettings` fields — no new
  settings file.
- Every network-touching feature (updater, .ics URL, embeddings) must call
  `enforce_network_policy` with the effective strict flag
  (`settings.strict_local_only || meeting.local_only`) exactly as
  `enhance_meeting_notes`/`ask_meeting_ai` do today.
- Suggested PR slices: (1) Spec 0 + Spec 3; (2) Spec 4; (3) Spec 1;
  (4) Spec 2 phase 1; (5) Spec 5; (6) Spec 6 phase 1; (7) Spec 7 phase 1,
  then phases 2 of Specs 2/6/7 as follow-ups.

