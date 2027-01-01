import React, { useEffect, useState } from "react";
import { RefreshCw } from "lucide-react";
import type { AppSettings, ReindexProgressPayload, ReindexSummary } from "../../types";
import { api, listenEvent } from "../../lib";
import { INPUT_STYLE, LLM_PRESETS } from "./constants";

interface LlmSectionProps {
  form: AppSettings;
  llmApiKey: string;
  discoveredModels: string[];
  discoverStatus: string | null;
  onChangeForm: React.Dispatch<React.SetStateAction<AppSettings>>;
  onChangeLlmApiKey: (value: string) => void;
  onFetchModels: () => void;
  onResetDiscoveredModels: () => void;
}

function LlmModelField({
  llmModel,
  discoveredModels,
  discoverStatus,
  onChangeModel,
  onFetchModels,
}: {
  llmModel: string;
  discoveredModels: string[];
  discoverStatus: string | null;
  onChangeModel: (model: string) => void;
  onFetchModels: () => void;
}) {
  return (
    <div className="space-y-1 text-[13px]">
      <span style={{ color: "var(--ink-secondary)" }}>Model</span>
      <div className="flex gap-1.5">
        {discoveredModels.length > 0 ? (
          <select
            value={llmModel}
            onChange={(e) => onChangeModel(e.target.value)}
            className="flex-1 min-w-0 px-3 py-2 rounded-lg border outline-none"
            style={INPUT_STYLE}
          >
            {discoveredModels.map((m) => (
              <option key={m} value={m}>
                {m}
              </option>
            ))}
          </select>
        ) : (
          <input
            type="text"
            value={llmModel}
            onChange={(e) => onChangeModel(e.target.value)}
            className="flex-1 min-w-0 px-3 py-2 rounded-lg border outline-none"
            style={INPUT_STYLE}
          />
        )}
        <button
          type="button"
          onClick={onFetchModels}
          title="Discover available models"
          className="px-2.5 py-2 rounded-lg border shrink-0 cursor-pointer"
          style={INPUT_STYLE}
        >
          <RefreshCw className="w-4 h-4" />
        </button>
      </div>
      {discoverStatus && (
        <div className="text-[11.5px]" style={{ color: "var(--ink-muted)" }}>
          {discoverStatus}
        </div>
      )}
    </div>
  );
}

function LlmAutomationOptions({
  form,
  onChangeForm,
}: {
  form: AppSettings;
  onChangeForm: React.Dispatch<React.SetStateAction<AppSettings>>;
}) {
  return (
    <>
      <div className="pt-2 grid grid-cols-1 sm:grid-cols-2 gap-3 items-center">
        <label className="flex items-center gap-2 text-[13px] cursor-pointer">
          <input
            type="checkbox"
            checked={form.liveNotesEnabled}
            onChange={(e) =>
              onChangeForm((f) => ({ ...f, liveNotesEnabled: e.target.checked }))
            }
          />
          Auto-update meeting notes while recording
        </label>

        <label className="block space-y-1 text-[13px]">
          <span style={{ color: "var(--ink-secondary)" }}>Live Update Interval</span>
          <select
            value={form.liveNotesIntervalSecs}
            onChange={(e) =>
              onChangeForm((f) => ({
                ...f,
                liveNotesIntervalSecs: Number(e.target.value),
              }))
            }
            disabled={!form.liveNotesEnabled}
            className="w-full px-3 py-2 rounded-lg border outline-none disabled:opacity-50"
            style={INPUT_STYLE}
          >
            <option value={30}>Every 30 seconds</option>
            <option value={60}>Every 1 minute</option>
            <option value={120}>Every 2 minutes</option>
            <option value={180}>Every 3 minutes</option>
          </select>
        </label>
      </div>

      <div className="pt-1 space-y-2">
        <label className="flex items-center gap-2 text-[13px] cursor-pointer">
          <input
            type="checkbox"
            checked={form.autoEnhanceAfterTranscription}
            onChange={(e) =>
              onChangeForm((f) => ({
                ...f,
                autoEnhanceAfterTranscription: e.target.checked,
              }))
            }
          />
          Auto-enhance notes after transcription finishes
        </label>
        <label className="flex items-center gap-2 text-[13px] cursor-pointer">
          <input
            type="checkbox"
            checked={form.autoTitleEnabled}
            onChange={(e) =>
              onChangeForm((f) => ({ ...f, autoTitleEnabled: e.target.checked }))
            }
          />
          Auto-generate title for untitled meetings
        </label>
      </div>
    </>
  );
}

function SemanticEmbeddingsSection({
  form,
  onChangeForm,
}: {
  form: AppSettings;
  onChangeForm: React.Dispatch<React.SetStateAction<AppSettings>>;
}) {
  const [reindexing, setReindexing] = useState(false);
  const [progress, setProgress] = useState<ReindexProgressPayload | null>(null);
  const [summary, setSummary] = useState<ReindexSummary | null>(null);
  const [reindexError, setReindexError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    let unlisten: (() => void) | undefined;
    listenEvent<ReindexProgressPayload>("reindex-progress", (p) => {
      if (!cancelled) setProgress(p);
    }).then((fn) => {
      if (cancelled) fn();
      else unlisten = fn;
    });
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, []);

  const handleReindex = async () => {
    setReindexing(true);
    setProgress(null);
    setSummary(null);
    setReindexError(null);
    try {
      const result = await api.reindexAllMeetings();
      setSummary(result);
    } catch (err) {
      setReindexError(err instanceof Error ? err.message : String(err));
    } finally {
      setReindexing(false);
      setProgress(null);
    }
  };

  return (
    <div
      className="pt-3 mt-2 border-t space-y-3"
      style={{ borderColor: "var(--border-hairline)" }}
    >
      <div className="space-y-0.5">
        <div className="text-[13.5px] font-semibold">Semantic Search &amp; Embeddings</div>
        <p className="text-[12px] m-0" style={{ color: "var(--ink-secondary)" }}>
          Download the built-in Multilingual E5 Small model in Local Models for offline semantic
          search across languages with zero external API calls.
        </p>
      </div>

      <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
        <div className="space-y-1 text-[13px]">
          <label htmlFor="embedding-backend-select" style={{ color: "var(--ink-secondary)" }}>
            Embedding Backend
          </label>
          <select
            id="embedding-backend-select"
            value={form.embeddingBackend}
            onChange={(e) =>
              onChangeForm((f) => ({ ...f, embeddingBackend: e.target.value }))
            }
            className="w-full px-3 py-2 rounded-lg border outline-none"
            style={INPUT_STYLE}
          >
            <option value="auto">Auto (prefer local model)</option>
            <option value="local">Local only (Candle E5 Small)</option>
            <option value="provider">Provider API</option>
            <option value="off">Off (BM25 keyword only)</option>
          </select>
        </div>

        <div className="space-y-1 text-[13px]">
          <label htmlFor="embedding-model-input" style={{ color: "var(--ink-secondary)" }}>
            Provider Embedding Model (optional)
          </label>
          <input
            id="embedding-model-input"
            type="text"
            value={form.embeddingModel}
            onChange={(e) =>
              onChangeForm((f) => ({ ...f, embeddingModel: e.target.value }))
            }
            placeholder="Auto (e.g. text-embedding-3-small)"
            autoCorrect="off"
            autoCapitalize="none"
            spellCheck={false}
            className="w-full px-3 py-2 rounded-lg border outline-none"
            style={INPUT_STYLE}
          />
        </div>
      </div>

      <div className="flex flex-wrap items-center gap-3">
        <button
          type="button"
          onClick={() => void handleReindex()}
          disabled={reindexing}
          className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg border text-[12.5px] font-medium cursor-pointer disabled:opacity-60"
          style={{
            backgroundColor: "var(--bg-surface)",
            borderColor: "var(--border-hairline)",
            color: "var(--ink-primary)",
          }}
        >
          <RefreshCw className={`w-3.5 h-3.5 ${reindexing ? "animate-spin" : ""}`} />
          {reindexing
            ? progress
              ? `Re-indexing ${progress.current}/${progress.total}...`
              : "Re-indexing..."
            : "Re-index meetings"}
        </button>

        {summary && (
          <span className="text-[12px]" style={{ color: "var(--accent)" }}>
            Indexed {summary.indexedMeetings} of {summary.totalMeetings} meetings (
            {summary.backendUsed})
          </span>
        )}
        {reindexError && (
          <span className="text-[12px]" style={{ color: "var(--recording)" }}>
            {reindexError}
          </span>
        )}
      </div>
    </div>
  );
}

export const LlmSection: React.FC<LlmSectionProps> = ({
  form,
  llmApiKey,
  discoveredModels,
  discoverStatus,
  onChangeForm,
  onChangeLlmApiKey,
  onFetchModels,
  onResetDiscoveredModels,
}) => {
  const savedLabel = form.llmHasApiKey ? " — saved" : "";
  const apiKeyPlaceholder = form.llmHasApiKey
    ? "••••••••••••"
    : "Optional for Ollama / LM Studio";

  return (
    <section className="space-y-3">
      <h3 className="text-[14px] font-semibold m-0">Summarization &amp; Ask AI (LLM)</h3>
      <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
        <label className="block space-y-1 text-[13px]">
          <span style={{ color: "var(--ink-secondary)" }}>Provider Preset</span>
          <select
            value={form.llmProvider}
            onChange={(e) => {
              const nextProvider = e.target.value;
              const preset = LLM_PRESETS.find((p) => p.id === nextProvider);
              onResetDiscoveredModels();
              onChangeForm((f) => ({
                ...f,
                llmProvider: nextProvider,
                llmBaseUrl: preset?.baseUrl || f.llmBaseUrl,
                llmModel: preset?.defaultModel || f.llmModel,
              }));
            }}
            className="w-full px-3 py-2 rounded-lg border outline-none"
            style={INPUT_STYLE}
          >
            {LLM_PRESETS.map((p) => (
              <option key={p.id} value={p.id}>
                {p.label}
              </option>
            ))}
          </select>
        </label>

        <label className="block space-y-1 text-[13px]">
          <span style={{ color: "var(--ink-secondary)" }}>Base URL</span>
          <input
            type="url"
            value={form.llmBaseUrl}
            onChange={(e) => onChangeForm((f) => ({ ...f, llmBaseUrl: e.target.value }))}
            placeholder="http://localhost:11434/v1"
            className="w-full px-3 py-2 rounded-lg border outline-none"
            style={INPUT_STYLE}
          />
        </label>
      </div>

      <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
        <LlmModelField
          llmModel={form.llmModel}
          discoveredModels={discoveredModels}
          discoverStatus={discoverStatus}
          onChangeModel={(llmModel) => onChangeForm((f) => ({ ...f, llmModel }))}
          onFetchModels={onFetchModels}
        />

        <label className="block space-y-1 text-[13px]">
          <span style={{ color: "var(--ink-secondary)" }}>API Key (OS Keychain{savedLabel})</span>
          <input
            type="password"
            value={llmApiKey}
            onChange={(e) => onChangeLlmApiKey(e.target.value)}
            placeholder={apiKeyPlaceholder}
            className="w-full px-3 py-2 rounded-lg border outline-none"
            style={INPUT_STYLE}
          />
        </label>
      </div>

      <LlmAutomationOptions form={form} onChangeForm={onChangeForm} />
      <SemanticEmbeddingsSection form={form} onChangeForm={onChangeForm} />
    </section>
  );
};
