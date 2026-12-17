import React from "react";
import type { AppSettings, AudioDeviceInfo } from "../../types";
import { INPUT_STYLE } from "./constants";

interface AudioTabProps {
  form: AppSettings;
  mics: AudioDeviceInfo[];
  loopbacks: AudioDeviceInfo[];
  onChangeForm: React.Dispatch<React.SetStateAction<AppSettings>>;
}

export const AudioTab: React.FC<AudioTabProps> = ({
  form,
  mics,
  loopbacks,
  onChangeForm,
}) => {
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
    </section>
  );
};
