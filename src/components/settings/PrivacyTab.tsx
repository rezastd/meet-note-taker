import React, { useEffect, useState } from "react";
import { Lock, Trash2 } from "lucide-react";
import type { AppSettings, BackupManifest, VoiceProfile } from "../../types";
import { AUDIO_LANGUAGES, SUMMARY_LANGUAGES, api, isTauriEnv } from "../../lib";
import { INPUT_STYLE } from "./constants";

interface PrivacyTabProps {
  form: AppSettings;
  onChangeForm: React.Dispatch<React.SetStateAction<AppSettings>>;
  onPickBackupFolder?: () => Promise<void>;
  onPickBackupFile?: () => Promise<string | null>;
}

function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

export const PrivacyTab: React.FC<PrivacyTabProps> = ({
  form,
  onChangeForm,
  onPickBackupFolder,
  onPickBackupFile,
}) => {
  const [backupBusy, setBackupBusy] = useState<"create" | "inspect" | "restore" | null>(null);
  const [backupMessage, setBackupMessage] = useState<string | null>(null);
  const [backupError, setBackupError] = useState<string | null>(null);
  const [encryptBackup, setEncryptBackup] = useState(false);
  const [createPassphrase, setCreatePassphrase] = useState("");
  const [restorePath, setRestorePath] = useState<string | null>(null);
  const [restoreManifest, setRestoreManifest] = useState<BackupManifest | null>(null);
  const [needsPassphrase, setNeedsPassphrase] = useState(false);
  const [restorePassphrase, setRestorePassphrase] = useState("");
  const [restored, setRestored] = useState(false);

  const [voiceProfiles, setVoiceProfiles] = useState<VoiceProfile[]>([]);
  const [profilesError, setProfilesError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    api
      .listVoiceProfiles()
      .then((list) => {
        if (!cancelled) setVoiceProfiles(list);
      })
      .catch((err) => {
        if (!cancelled) setProfilesError(errorText(err));
      });
    return () => {
      cancelled = true;
    };
  }, []);

  const handleDeleteVoiceProfile = async (id: string) => {
    setProfilesError(null);
    try {
      await api.deleteVoiceProfile(id);
      setVoiceProfiles((prev) => prev.filter((p) => p.id !== id));
    } catch (err) {
      setProfilesError(errorText(err));
    }
  };

  const handleDeleteAllVoiceProfiles = async () => {
    setProfilesError(null);
    try {
      await api.deleteAllVoiceProfiles();
      setVoiceProfiles([]);
    } catch (err) {
      setProfilesError(errorText(err));
    }
  };

  const handleCreateBackup = async () => {
    setBackupMessage(null);
    setBackupError(null);
    const folder = form.backupFolder.trim();
    if (!folder) {
      setBackupError("Choose a backup folder first.");
      return;
    }
    if (encryptBackup && createPassphrase.length < 8) {
      setBackupError("Use a passphrase of at least 8 characters, or turn off encryption.");
      return;
    }
    const now = new Date();
    const pad = (n: number) => String(n).padStart(2, "0");
    const stamp =
      `${now.getFullYear()}${pad(now.getMonth() + 1)}${pad(now.getDate())}` +
      `-${pad(now.getHours())}${pad(now.getMinutes())}${pad(now.getSeconds())}`;
    const suffix = encryptBackup ? ".folio-backup.enc" : ".folio-backup";
    const dest = `${folder.replace(/[\\/]+$/, "")}/folio-backup-${stamp}${suffix}`;
    setBackupBusy("create");
    try {
      const manifest = await api.createBackup({
        destPath: dest,
        passphrase: encryptBackup ? createPassphrase : null,
      });
      setBackupMessage(
        `Backup created: ${manifest.meetingCount} meetings, ${manifest.recordingCount} recordings.`,
      );
      onChangeForm((f) => ({ ...f, backupLastAt: manifest.createdAt }));
      setCreatePassphrase("");
    } catch (error) {
      setBackupError(errorText(error));
    } finally {
      setBackupBusy(null);
    }
  };

  const inspectRestore = async (path: string, passphrase: string | null) => {
    setBackupBusy("inspect");
    setBackupError(null);
    try {
      const manifest = await api.inspectBackup({ path, passphrase });
      setRestoreManifest(manifest);
      setNeedsPassphrase(false);
    } catch (error) {
      const message = errorText(error);
      if (message.toLowerCase().includes("passphrase")) setNeedsPassphrase(true);
      setBackupError(message);
    } finally {
      setBackupBusy(null);
    }
  };

  const handlePickRestore = async () => {
    if (!onPickBackupFile) return;
    const picked = await onPickBackupFile();
    if (!picked) return;
    setRestorePath(picked);
    setRestoreManifest(null);
    setNeedsPassphrase(false);
    setRestorePassphrase("");
    setRestored(false);
    setBackupMessage(null);
    await inspectRestore(picked, null);
  };

  const handleRestore = async () => {
    if (!restorePath) return;
    setBackupBusy("restore");
    setBackupError(null);
    try {
      const report = await api.restoreBackup({
        path: restorePath,
        passphrase: restorePassphrase ? restorePassphrase : null,
      });
      setRestored(true);
      setBackupMessage(
        `Restored backup from ${report.manifest.createdAt}. Your previous library was kept at ${report.preRestorePath}.`,
      );
    } catch (error) {
      setBackupError(errorText(error));
    } finally {
      setBackupBusy(null);
    }
  };

  const handleRestart = async () => {
    if (!isTauriEnv()) return;
    const { relaunch } = await import("@tauri-apps/plugin-process");
    await relaunch();
  };

  return (
    <section className="space-y-5">
      <label
        className="flex items-start gap-3 p-3.5 rounded-xl border cursor-pointer"
        style={{
          backgroundColor: form.strictLocalOnly ? "var(--accent-subtle)" : "var(--bg-surface)",
          borderColor: form.strictLocalOnly ? "var(--accent)" : "var(--border-hairline)",
        }}
      >
        <input
          type="checkbox"
          className="mt-1"
          checked={form.strictLocalOnly}
          onChange={(e) =>
            onChangeForm((f) => ({ ...f, strictLocalOnly: e.target.checked }))
          }
        />
        <div>
          <div className="flex items-center gap-1.5 text-[14px] font-medium">
            <Lock className="w-4 h-4" style={{ color: "var(--accent)" }} />
            Global Strict Local-Only Mode
          </div>
          <p className="text-[12.5px] m-0 mt-0.5" style={{ color: "var(--ink-secondary)" }}>
            Hard-blocks every outbound HTTP call except localhost / 127.0.0.1 / ::1.
            Prevents accidental cloud transcription, LLM, or model download requests.
          </p>
        </div>
      </label>

      <label
        className="flex items-start gap-3 p-3.5 rounded-xl border cursor-pointer"
        style={{
          backgroundColor: "var(--bg-surface)",
          borderColor: "var(--border-hairline)",
        }}
      >
        <input
          type="checkbox"
          className="mt-1"
          checked={form.actionRemindersEnabled}
          onChange={(e) =>
            onChangeForm((f) => ({ ...f, actionRemindersEnabled: e.target.checked }))
          }
        />
        <div>
          <div className="text-[14px] font-medium">Daily due-date notifications</div>
          <p className="text-[12.5px] m-0 mt-0.5" style={{ color: "var(--ink-secondary)" }}>
            Send at most one local OS notification per day summarizing overdue and due-today
            action items. Checked on launch and at 9:00 AM local time.
          </p>
        </div>
      </label>

      <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
        <label className="block space-y-1 text-[13px]">
          <span style={{ color: "var(--ink-secondary)" }}>Default Audio Language</span>
          <select
            value={form.defaultLanguage}
            onChange={(e) =>
              onChangeForm((f) => ({ ...f, defaultLanguage: e.target.value }))
            }
            className="w-full px-3 py-2 rounded-lg border outline-none"
            style={INPUT_STYLE}
          >
            {AUDIO_LANGUAGES.map((l) => (
              <option key={l.code} value={l.code}>
                {l.label}
              </option>
            ))}
          </select>
        </label>

        <label className="block space-y-1 text-[13px]">
          <span style={{ color: "var(--ink-secondary)" }}>Default Notes Language</span>
          <select
            value={form.defaultSummaryLanguage}
            onChange={(e) =>
              onChangeForm((f) => ({ ...f, defaultSummaryLanguage: e.target.value }))
            }
            className="w-full px-3 py-2 rounded-lg border outline-none"
            style={INPUT_STYLE}
          >
            {SUMMARY_LANGUAGES.map((l) => (
              <option key={l.code} value={l.code}>
                {l.label}
              </option>
            ))}
          </select>
        </label>
      </div>

      <label className="block space-y-1 text-[13px]">
        <span style={{ color: "var(--ink-secondary)" }}>Appearance Theme</span>
        <select
          value={form.theme}
          onChange={(e) => onChangeForm((f) => ({ ...f, theme: e.target.value }))}
          className="w-full px-3 py-2 rounded-lg border outline-none"
          style={INPUT_STYLE}
        >
          <option value="system">Match system</option>
          <option value="light">Warm paper light</option>
          <option value="dark">Deep spruce dark</option>
        </select>
      </label>

      <div className="space-y-3 p-3.5 rounded-xl border" style={{ borderColor: "var(--border-hairline)" }}>
        <div className="text-[14px] font-medium">Backup &amp; Restore</div>
        <p className="text-[12.5px] m-0" style={{ color: "var(--ink-secondary)" }}>
          A backup bundles your meetings and recordings into one portable
          file. API keys stay in your OS keychain and are never included.
          Scheduled backups compress the archive but are not encrypted.
        </p>

        <div className="flex gap-2">
          <input
            type="text"
            value={form.backupFolder}
            placeholder="Backup folder"
            onChange={(e) => onChangeForm((f) => ({ ...f, backupFolder: e.target.value }))}
            className="flex-1 min-w-0 px-3 py-2 rounded-lg border outline-none text-[13px]"
            style={INPUT_STYLE}
          />
          <button
            type="button"
            onClick={() => void onPickBackupFolder?.()}
            className="px-3 py-2 rounded-lg border text-[13px] cursor-pointer shrink-0"
            style={{ backgroundColor: "var(--bg-surface)", borderColor: "var(--border-hairline)", color: "var(--ink-primary)" }}
          >
            Browse
          </button>
        </div>

        <div className="flex flex-wrap items-center gap-3">
          <label className="flex items-center gap-2 text-[13px]">
            <span style={{ color: "var(--ink-secondary)" }}>Schedule</span>
            <select
              value={form.backupInterval}
              onChange={(e) => onChangeForm((f) => ({ ...f, backupInterval: e.target.value }))}
              className="px-3 py-2 rounded-lg border outline-none text-[13px]"
              style={INPUT_STYLE}
            >
              <option value="manual">Manual only</option>
              <option value="daily">Daily</option>
              <option value="weekly">Weekly</option>
            </select>
          </label>
          <span className="text-[12.5px]" style={{ color: "var(--ink-muted)" }}>
            {form.backupLastAt
              ? `Last backup ${new Date(form.backupLastAt).toLocaleString()}`
              : "No backups yet"}
          </span>
        </div>

        <label className="flex items-center gap-2 text-[13px]">
          <input
            type="checkbox"
            checked={encryptBackup}
            onChange={(e) => setEncryptBackup(e.target.checked)}
          />
          Encrypt this backup with a passphrase
        </label>
        {encryptBackup && (
          <input
            type="password"
            value={createPassphrase}
            placeholder="Passphrase (at least 8 characters)"
            onChange={(e) => setCreatePassphrase(e.target.value)}
            className="w-full px-3 py-2 rounded-lg border outline-none text-[13px]"
            style={INPUT_STYLE}
          />
        )}
        <button
          type="button"
          onClick={() => void handleCreateBackup()}
          disabled={backupBusy !== null}
          className="px-3 py-2 rounded-lg text-[13px] font-medium cursor-pointer disabled:opacity-60"
          style={{ backgroundColor: "var(--accent)", color: "var(--accent-ink)" }}
        >
          {backupBusy === "create" ? "Creating backup..." : "Back up now"}
        </button>

        <div className="border-t pt-3" style={{ borderColor: "var(--border-hairline)" }}>
          <div className="text-[13px] font-medium mb-2">Restore from a backup</div>
          <button
            type="button"
            onClick={() => void handlePickRestore()}
            disabled={backupBusy !== null}
            className="px-3 py-2 rounded-lg border text-[13px] cursor-pointer disabled:opacity-60"
            style={{ backgroundColor: "var(--bg-surface)", borderColor: "var(--border-hairline)", color: "var(--ink-primary)" }}
          >
            {backupBusy === "inspect" ? "Reading backup..." : "Choose backup file..."}
          </button>
          {restorePath && (
            <p className="text-[12px] mt-2 break-all" style={{ color: "var(--ink-muted)" }}>
              {restorePath}
            </p>
          )}
          {needsPassphrase && (
            <div className="flex gap-2 mt-2">
              <input
                type="password"
                value={restorePassphrase}
                placeholder="Backup passphrase"
                onChange={(e) => setRestorePassphrase(e.target.value)}
                className="flex-1 min-w-0 px-3 py-2 rounded-lg border outline-none text-[13px]"
                style={INPUT_STYLE}
              />
              <button
                type="button"
                onClick={() => void (restorePath && inspectRestore(restorePath, restorePassphrase))}
                disabled={backupBusy !== null}
                className="px-3 py-2 rounded-lg border text-[13px] cursor-pointer shrink-0 disabled:opacity-60"
                style={{ backgroundColor: "var(--bg-surface)", borderColor: "var(--border-hairline)", color: "var(--ink-primary)" }}
              >
                Unlock
              </button>
            </div>
          )}
          {restoreManifest && !restored && (
            <div className="mt-3">
              <p className="text-[12.5px] m-0" style={{ color: "var(--ink-secondary)" }}>
                Created {new Date(restoreManifest.createdAt).toLocaleString()} with Folio{" "}
                {restoreManifest.appVersion} — {restoreManifest.meetingCount} meetings,{" "}
                {restoreManifest.recordingCount} recordings. Restoring replaces your
                current library; the previous one is kept in a{" "}
                <code>pre-restore</code> folder.
              </p>
              <button
                type="button"
                onClick={() => void handleRestore()}
                disabled={backupBusy !== null}
                className="mt-2 px-3 py-2 rounded-lg text-[13px] font-medium cursor-pointer disabled:opacity-60"
                style={{ backgroundColor: "var(--recording)", color: "#fff" }}
              >
                {backupBusy === "restore" ? "Restoring..." : "Restore this backup"}
              </button>
            </div>
          )}
          {restored && (
            <button
              type="button"
              onClick={() => void handleRestart()}
              className="mt-2 px-3 py-2 rounded-lg text-[13px] font-medium cursor-pointer"
              style={{ backgroundColor: "var(--accent)", color: "var(--accent-ink)" }}
            >
              Restart Folio to reload
            </button>
          )}
        </div>

        {backupMessage && (
          <p className="text-[12.5px] m-0" style={{ color: "var(--accent)" }}>
            {backupMessage}
          </p>
        )}
        {backupError && (
          <p className="text-[12.5px] m-0" style={{ color: "var(--recording)" }}>
            {backupError}
          </p>
        )}
      </div>

      <div
        className="space-y-3 p-3.5 rounded-xl border"
        style={{ borderColor: "var(--border-hairline)" }}
      >
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="text-[14px] font-medium">Voice Profiles (Offline)</div>
          {voiceProfiles.length > 0 && (
            <button
              type="button"
              onClick={() => void handleDeleteAllVoiceProfiles()}
              className="px-2.5 py-1 rounded-lg border text-[12px] cursor-pointer"
              style={{
                backgroundColor: "var(--bg-surface)",
                borderColor: "var(--border-hairline)",
                color: "var(--recording)",
              }}
            >
              Delete all
            </button>
          )}
        </div>
        <p className="text-[12.5px] m-0" style={{ color: "var(--ink-secondary)" }}>
          Local speaker voiceprints saved when you rename a speaker with &ldquo;Remember voice
          offline&rdquo;. Stored strictly in your local SQLite database and never uploaded.
        </p>

        {profilesError && (
          <p className="text-[12px] m-0" style={{ color: "var(--recording)" }}>
            {profilesError}
          </p>
        )}

        {voiceProfiles.length === 0 ? (
          <p className="text-[12.5px] m-0" style={{ color: "var(--ink-muted)" }}>
            No saved voice profiles yet.
          </p>
        ) : (
          <ul className="space-y-1.5">
            {voiceProfiles.map((profile) => (
              <li
                key={profile.id}
                className="flex items-center justify-between gap-2 px-3 py-2 rounded-lg border"
                style={{
                  backgroundColor: "var(--bg-surface)",
                  borderColor: "var(--border-hairline)",
                }}
              >
                <div className="min-w-0">
                  <div className="text-[13px] font-medium truncate">{profile.displayName}</div>
                  <div className="text-[11.5px]" style={{ color: "var(--ink-muted)" }}>
                    {profile.sampleCount}{" "}
                    {profile.sampleCount === 1 ? "sample" : "samples"}
                  </div>
                </div>
                <button
                  type="button"
                  onClick={() => void handleDeleteVoiceProfile(profile.id)}
                  aria-label={`Delete ${profile.displayName} voice profile`}
                  title={`Delete ${profile.displayName}`}
                  className="inline-flex items-center gap-1 px-2 py-1 rounded-md border text-[12px] cursor-pointer shrink-0"
                  style={{
                    backgroundColor: "var(--bg-canvas)",
                    borderColor: "var(--border-hairline)",
                    color: "var(--ink-secondary)",
                  }}
                >
                  <Trash2 className="w-3.5 h-3.5" />
                  Delete
                </button>
              </li>
            ))}
          </ul>
        )}
      </div>
    </section>
  );
};
