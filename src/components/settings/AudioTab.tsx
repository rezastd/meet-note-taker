import React, { useState } from "react";
import type { AppSettings, AudioDeviceInfo } from "../../types";
import { INPUT_STYLE } from "./constants";

interface AudioTabProps {
  form: AppSettings;
  mics: AudioDeviceInfo[];
  loopbacks: AudioDeviceInfo[];
  onChangeForm: React.Dispatch<React.SetStateAction<AppSettings>>;
}

function isMacPlatform(): boolean {
  return (
    typeof navigator !== "undefined" &&
    /Mac|iPhone|iPad|iPod/i.test(navigator.platform || navigator.userAgent)
  );
}

function formatAcceleratorLabel(accel: string): string {
  if (!accel.trim()) return "Not set";
  const mac = isMacPlatform();
  return accel
    .split("+")
    .map((part) => {
      if (part === "CommandOrControl") return mac ? "⌘" : "Ctrl";
      if (part === "Shift") return mac ? "⇧" : "Shift";
      if (part === "Alt") return mac ? "⌥" : "Alt";
      return part;
    })
    .join(mac ? " " : " + ");
}

function keyEventToAccelerator(e: React.KeyboardEvent): string | null {
  const key = e.key;
  if (["Control", "Shift", "Alt", "Meta", "OS"].includes(key)) return null;
  const parts: string[] = [];
  if (e.metaKey || e.ctrlKey) parts.push("CommandOrControl");
  if (e.altKey) parts.push("Alt");
  if (e.shiftKey) parts.push("Shift");
  if (parts.length === 0) return null;

  let normalizedKey = key.length === 1 ? key.toUpperCase() : key;
  if (normalizedKey === " ") normalizedKey = "Space";
  parts.push(normalizedKey);
  return parts.join("+");
}

type ShortcutField =
  | "globalShortcutRecord"
  | "globalShortcutBookmark"
  | "globalShortcutPause";

const SHORTCUT_ROWS: ReadonlyArray<{
  field: ShortcutField;
  label: string;
  description: string;
}> = [
  {
    field: "globalShortcutRecord",
    label: "Start / Stop Recording",
    description: "Toggle live recording from any app.",
  },
  {
    field: "globalShortcutBookmark",
    label: "Bookmark Key Moment",
    description: "Drop a ★ timestamp into the active recording's notes.",
  },
  {
    field: "globalShortcutPause",
    label: "Pause / Resume Recording",
    description: "Optional hotkey to pause or resume capture.",
  },
];

export const AudioTab: React.FC<AudioTabProps> = ({
  form,
  mics,
  loopbacks,
  onChangeForm,
}) => {
  const [capturing, setCapturing] = useState<ShortcutField | null>(null);

  return (
    <section className="space-y-4">
      <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
        <label className="block space-y-1 text-[13px]">
          <span style={{ color: "var(--ink-secondary)" }}>Microphone Input</span>
          <select
            value={form.micDeviceId}
            onChange={(e) => onChangeForm((f) => ({ ...f, micDeviceId: e.target.value }))}
            className="w-full px-3 py-2 rounded-lg border outline-none"
            style={INPUT_STYLE}
          >
            <option value="">System Default Microphone</option>
            {mics.map((d) => (
              <option key={d.id} value={d.id}>
                {d.name}
              </option>
            ))}
          </select>
        </label>

        <label className="block space-y-1 text-[13px]">
          <span style={{ color: "var(--ink-secondary)" }}>System Audio Output (Loopback)</span>
          <select
            value={form.loopbackDeviceId}
            onChange={(e) => onChangeForm((f) => ({ ...f, loopbackDeviceId: e.target.value }))}
            className="w-full px-3 py-2 rounded-lg border outline-none"
            style={INPUT_STYLE}
          >
            <option value="">System Default Output</option>
            {loopbacks.map((d) => (
              <option key={d.id} value={d.id}>
                {d.name}
              </option>
            ))}
          </select>
        </label>
      </div>

      <label className="flex items-start gap-2.5 text-[13.5px] cursor-pointer">
        <input
          type="checkbox"
          className="mt-1"
          checked={form.meetingDetectionEnabled}
          onChange={(e) =>
            onChangeForm((f) => ({ ...f, meetingDetectionEnabled: e.target.checked }))
          }
        />
        <span>
          <span className="font-medium block">Non-intrusive meeting detection</span>
          <span style={{ color: "var(--ink-secondary)" }}>
            Show a prompt when Zoom, Teams, Discord, Slack, or a browser call activates your
            microphone.
          </span>
        </span>
      </label>

      <label className="block space-y-1 text-[13px]">
        <span style={{ color: "var(--ink-secondary)" }}>Audio Retention Policy</span>
        <select
          value={form.audioRetention}
          onChange={(e) => onChangeForm((f) => ({ ...f, audioRetention: e.target.value }))}
          className="w-full px-3 py-2 rounded-lg border outline-none"
          style={INPUT_STYLE}
        >
          <option value="keep_forever">Keep recordings indefinitely</option>
          <option value="30_days">Auto-delete audio after 30 days</option>
          <option value="7_days">Auto-delete audio after 7 days</option>
          <option value="after_transcription">
            Delete audio immediately after final transcription
          </option>
        </select>
      </label>

      <div
        className="space-y-3 p-3.5 rounded-xl border"
        style={{
          backgroundColor: "var(--bg-surface)",
          borderColor: "var(--border-hairline)",
        }}
      >
        <div>
          <div className="text-[14px] font-medium">Global Keyboard Shortcuts</div>
          <p className="text-[12.5px] m-0 mt-0.5" style={{ color: "var(--ink-secondary)" }}>
            Work system-wide even while Folio is minimized. Leave empty to disable.
          </p>
        </div>

        <div className="space-y-2.5">
          {SHORTCUT_ROWS.map((row) => {
            const isCapturing = capturing === row.field;
            const value = form[row.field];
            return (
              <div
                key={row.field}
                className="flex flex-wrap items-center justify-between gap-2 pt-2 first:pt-0 border-t first:border-t-0"
                style={{ borderColor: "var(--border-hairline)" }}
              >
                <div className="min-w-0">
                  <div className="text-[13px] font-medium">{row.label}</div>
                  <div className="text-[12px]" style={{ color: "var(--ink-muted)" }}>
                    {row.description}
                  </div>
                </div>

                <div className="flex items-center gap-1.5 shrink-0">
                  <button
                    type="button"
                    onClick={() => setCapturing(isCapturing ? null : row.field)}
                    onBlur={() => {
                      if (isCapturing) setCapturing(null);
                    }}
                    onKeyDown={(e) => {
                      if (!isCapturing) return;
                      e.preventDefault();
                      e.stopPropagation();
                      if (e.key === "Escape") {
                        setCapturing(null);
                        return;
                      }
                      const accel = keyEventToAccelerator(e);
                      if (accel) {
                        onChangeForm((f) => ({ ...f, [row.field]: accel }));
                        setCapturing(null);
                      }
                    }}
                    className="font-mono-time px-2.5 py-1 rounded-lg border text-[12px] cursor-pointer min-w-[128px] text-center"
                    style={{
                      backgroundColor: isCapturing ? "var(--accent-subtle)" : "var(--bg-canvas)",
                      borderColor: isCapturing ? "var(--accent)" : "var(--border-hairline)",
                      color: isCapturing ? "var(--accent)" : "var(--ink-primary)",
                    }}
                  >
                    {isCapturing ? "Press combo..." : formatAcceleratorLabel(value)}
                  </button>
                  {value && (
                    <button
                      type="button"
                      onClick={() => onChangeForm((f) => ({ ...f, [row.field]: "" }))}
                      className="px-2 py-1 rounded-lg border text-[12px] cursor-pointer"
                      style={{
                        backgroundColor: "var(--bg-canvas)",
                        borderColor: "var(--border-hairline)",
                        color: "var(--ink-secondary)",
                      }}
                    >
                      Clear
                    </button>
                  )}
                </div>
              </div>
            );
          })}
        </div>
      </div>

      <div
        className="space-y-3 p-3.5 rounded-xl border"
        style={{
          backgroundColor: "var(--bg-surface)",
          borderColor: "var(--border-hairline)",
        }}
      >
        <div>
          <div className="text-[14px] font-medium">Floating Mini Call Pill</div>
          <p className="text-[12.5px] m-0 mt-0.5" style={{ color: "var(--ink-secondary)" }}>
            Always-on-top compact bar for Pause, Bookmark, Quick Jot, and Stop while you are
            in Zoom, Teams, or Google Meet.
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <select
            value={form.miniPillMode}
            onChange={(e) => onChangeForm((f) => ({ ...f, miniPillMode: e.target.value }))}
            aria-label="Mini call pill behavior"
            className="flex-1 min-w-[200px] px-3 py-2 rounded-lg border outline-none text-[13px]"
            style={INPUT_STYLE}
          >
            <option value="auto_unfocused">Show automatically when Folio loses focus</option>
            <option value="always_recording">Always show while recording</option>
            <option value="manual">Manual only (open from recording bar or ⌘K)</option>
          </select>
          <button
            type="button"
            onClick={() => onChangeForm((f) => ({ ...f, miniPillX: "", miniPillY: "" }))}
            className="px-3 py-2 rounded-lg border text-[12.5px] cursor-pointer shrink-0"
            style={{
              backgroundColor: "var(--bg-canvas)",
              borderColor: "var(--border-hairline)",
              color: "var(--ink-secondary)",
            }}
          >
            Reset position
          </button>
        </div>
      </div>
    </section>
  );
};
