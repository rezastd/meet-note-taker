import React from "react";
import { FolderOpen, Lock } from "lucide-react";
import type { AppSettings } from "../../types";
import { AUDIO_LANGUAGES, SUMMARY_LANGUAGES } from "../../lib";
import { INPUT_STYLE } from "./constants";

interface PrivacyTabProps {
  form: AppSettings;
  onChangeForm: React.Dispatch<React.SetStateAction<AppSettings>>;
  onPickVaultFolder: () => void;
}

export const PrivacyTab: React.FC<PrivacyTabProps> = ({
  form,
  onChangeForm,
  onPickVaultFolder,
}) => {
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

      <div className="space-y-1.5 text-[13px]">
        <span style={{ color: "var(--ink-secondary)" }}>
          Obsidian Vault Auto-Sync Folder (Optional)
        </span>
        <div className="flex gap-2">
          <input
            type="text"
            value={form.obsidianVaultPath}
            onChange={(e) =>
              onChangeForm((f) => ({ ...f, obsidianVaultPath: e.target.value }))
            }
            placeholder="C:\Users\You\Obsidian\Meetings"
            className="flex-1 min-w-0 px-3 py-2 rounded-lg border outline-none"
            style={INPUT_STYLE}
          />
          <button
            type="button"
            onClick={onPickVaultFolder}
            className="inline-flex items-center gap-1.5 px-3 py-2 rounded-lg border shrink-0 whitespace-nowrap cursor-pointer"
            style={INPUT_STYLE}
          >
            <FolderOpen className="w-4 h-4" />
            Browse
          </button>
        </div>
      </div>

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
    </section>
  );
};
