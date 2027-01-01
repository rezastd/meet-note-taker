import React from "react";
import type { AppSettings, ModelStatus } from "../../types";
import {
  DEFAULT_STT_MODEL_BY_PROVIDER,
  INPUT_STYLE,
  STT_PRESETS,
} from "./constants";
import { GlossarySection } from "./GlossarySection";

interface SttSectionProps {
  form: AppSettings;
  sttApiKey: string;
  whisperModels: ModelStatus[];
  onChangeForm: React.Dispatch<React.SetStateAction<AppSettings>>;
  onChangeSttApiKey: (value: string) => void;
}

function WhisperModelField({
  label,
  value,
  whisperModels,
  allowSelect,
  onChange,
}: {
  label: string;
  value: string;
  whisperModels: ModelStatus[];
  allowSelect: boolean;
  onChange: (val: string) => void;
}) {
  const showSelect = allowSelect && whisperModels.length > 0;
  const hasCurrent = whisperModels.some((m) => m.artifact.id === value);

  return (
    <label className="block space-y-1 text-[13px]">
      <span style={{ color: "var(--ink-secondary)" }}>{label}</span>
      {showSelect ? (
        <select
          value={value}
          onChange={(e) => onChange(e.target.value)}
          className="w-full px-3 py-2 rounded-lg border outline-none"
          style={INPUT_STYLE}
        >
          {whisperModels.map((m) => (
            <option key={m.artifact.id} value={m.artifact.id}>
              {m.artifact.name}
              {m.installed ? " (Installed)" : " (Not installed)"}
            </option>
          ))}
          {!hasCurrent && <option value={value}>{value}</option>}
        </select>
      ) : (
        <input
          type="text"
          value={value}
          onChange={(e) => onChange(e.target.value)}
          className="w-full px-3 py-2 rounded-lg border outline-none"
          style={INPUT_STYLE}
        />
      )}
    </label>
  );
}

function LocalSttOptions({
  form,
  whisperModels,
  onChangeForm,
}: {
  form: AppSettings;
  whisperModels: ModelStatus[];
  onChangeForm: React.Dispatch<React.SetStateAction<AppSettings>>;
}) {
  return (
    <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
      <WhisperModelField
        label="Live Streaming Model"
        value={form.sttLiveModel}
        whisperModels={whisperModels}
        allowSelect={true}
        onChange={(sttLiveModel) => onChangeForm((f) => ({ ...f, sttLiveModel }))}
      />
      <label className="flex items-center gap-2 sm:pt-6 text-[13px] cursor-pointer">
        <input
          type="checkbox"
          checked={form.diarizationEnabled}
          onChange={(e) =>
            onChangeForm((f) => ({ ...f, diarizationEnabled: e.target.checked }))
          }
        />
        Enable local multi-speaker diarization (sherpa-onnx)
      </label>
    </div>
  );
}

function CloudSttOptions({
  form,
  sttApiKey,
  onChangeForm,
  onChangeSttApiKey,
}: {
  form: AppSettings;
  sttApiKey: string;
  onChangeForm: React.Dispatch<React.SetStateAction<AppSettings>>;
  onChangeSttApiKey: (value: string) => void;
}) {
  const savedLabel = form.sttHasApiKey ? " — saved" : "";
  const placeholder = form.sttHasApiKey
    ? "••••••••••••"
    : form.sttProvider === "gemini"
    ? "AIza..."
    : "sk-...";

  return (
    <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
      <label className="block space-y-1 text-[13px]">
        <span style={{ color: "var(--ink-secondary)" }}>Base URL</span>
        <input
          type="url"
          value={form.sttBaseUrl}
          onChange={(e) => onChangeForm((f) => ({ ...f, sttBaseUrl: e.target.value }))}
          placeholder="https://api.openai.com/v1"
          className="w-full px-3 py-2 rounded-lg border outline-none"
          style={INPUT_STYLE}
        />
      </label>
      <label className="block space-y-1 text-[13px]">
        <span style={{ color: "var(--ink-secondary)" }}>API Key (OS Keychain{savedLabel})</span>
        <input
          type="password"
          value={sttApiKey}
          onChange={(e) => onChangeSttApiKey(e.target.value)}
          placeholder={placeholder}
          className="w-full px-3 py-2 rounded-lg border outline-none"
          style={INPUT_STYLE}
        />
      </label>
    </div>
  );
}

export const SttSection: React.FC<SttSectionProps> = ({
  form,
  sttApiKey,
  whisperModels,
  onChangeForm,
  onChangeSttApiKey,
}) => {
  const isLocal = form.sttProvider === "local";

  return (
    <section className="space-y-3">
      <h3 className="text-[14px] font-semibold m-0">Transcription (STT)</h3>
      <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
        <label className="block space-y-1 text-[13px]">
          <span style={{ color: "var(--ink-secondary)" }}>Provider</span>
          <select
            value={form.sttProvider}
            onChange={(e) => {
              const providerId = e.target.value;
              const p = STT_PRESETS.find((x) => x.id === providerId);
              onChangeForm((f) => ({
                ...f,
                sttProvider: providerId,
                sttBaseUrl: p?.baseUrl || f.sttBaseUrl,
                liveSttUseLocal: providerId === "local" ? f.liveSttUseLocal : false,
                sttModel: DEFAULT_STT_MODEL_BY_PROVIDER[providerId] ?? f.sttModel,
              }));
            }}
            className="w-full px-3 py-2 rounded-lg border outline-none"
            style={INPUT_STYLE}
          >
            {STT_PRESETS.map((p) => (
              <option key={p.id} value={p.id}>
                {p.label}
              </option>
            ))}
          </select>
        </label>

        <WhisperModelField
          label={isLocal ? "Final Pass Model" : "API Model Name"}
          value={form.sttModel}
          whisperModels={whisperModels}
          allowSelect={isLocal}
          onChange={(sttModel) => onChangeForm((f) => ({ ...f, sttModel }))}
        />
      </div>

      {isLocal ? (
        <LocalSttOptions form={form} whisperModels={whisperModels} onChangeForm={onChangeForm} />
      ) : (
        <CloudSttOptions
          form={form}
          sttApiKey={sttApiKey}
          onChangeForm={onChangeForm}
          onChangeSttApiKey={onChangeSttApiKey}
        />
      )}

      <label className="block space-y-1 text-[13px]">
        <span style={{ color: "var(--ink-secondary)" }}>
          Vocabulary / Context Prompt (Optional)
        </span>
        <input
          type="text"
          value={form.sttPrompt}
          onChange={(e) => onChangeForm((f) => ({ ...f, sttPrompt: e.target.value }))}
          placeholder="e.g. Bahasa Indonesia & English terms: sprint, staging, Folio, KPI..."
          className="w-full px-3 py-2 rounded-lg border outline-none"
          style={INPUT_STYLE}
        />
        <span className="block text-[11.5px]" style={{ color: "var(--ink-muted)" }}>
          Guides Whisper spelling for mixed Bahasa Indonesia + English jargon, names, and acronyms.
        </span>
      </label>

      <GlossarySection />

      {!isLocal && (
        <label className="flex items-center gap-2 pt-1 text-[13px] cursor-pointer">
          <input
            type="checkbox"
            checked={form.liveSttUseLocal}
            onChange={(e) =>
              onChangeForm((f) => ({ ...f, liveSttUseLocal: e.target.checked }))
            }
          />
          Use local Whisper for live captions while recording (cloud API used for final pass only)
        </label>
      )}
    </section>
  );
};
