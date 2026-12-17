import React, { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import {
  FolderOpen,
  Lock,
  Plus,
  RefreshCw,
  Trash2,
  X,
} from "lucide-react";
import type { AppSettings, AudioDeviceInfo, ModelStatus, Template } from "../types";
import { api, isTauriEnv } from "../lib/tauri";
import { AUDIO_LANGUAGES, SUMMARY_LANGUAGES } from "../lib/languages";

interface SettingsModalProps {
  isOpen: boolean;
  onClose: () => void;
  settings: AppSettings;
  templates: Template[];
  onSettingsUpdated: (s: AppSettings) => void;
  onTemplatesUpdated: (t: Template[]) => void;
}

const LLM_PRESETS = [
  { id: "local_ollama", label: "Ollama (Local)", baseUrl: "http://localhost:11434/v1" },
  { id: "local_lmstudio", label: "LM Studio (Local)", baseUrl: "http://localhost:1234/v1" },
  { id: "local_llamacpp", label: "llama-server (Local)", baseUrl: "http://localhost:8080/v1" },
  { id: "openai", label: "OpenAI", baseUrl: "https://api.openai.com/v1" },
  { id: "gemini", label: "Google Gemini", baseUrl: "https://generativelanguage.googleapis.com/v1beta/openai" },
  { id: "openrouter", label: "OpenRouter", baseUrl: "https://openrouter.ai/api/v1" },
  { id: "groq", label: "Groq", baseUrl: "https://api.groq.com/openai/v1" },
  { id: "deepseek", label: "DeepSeek", baseUrl: "https://api.deepseek.com/v1" },
  { id: "custom", label: "Custom OpenAI-Compatible", baseUrl: "" },
];

const STT_PRESETS = [
  { id: "local", label: "Local whisper.cpp + sherpa-onnx", baseUrl: "" },
  { id: "gemini", label: "Google Gemini Audio (Multimodal + Diarization)", baseUrl: "https://generativelanguage.googleapis.com/v1beta" },
  { id: "openai_compat", label: "OpenAI / Groq / Whisper API", baseUrl: "https://api.openai.com/v1" },
];

export const SettingsModal: React.FC<SettingsModalProps> = ({
  isOpen,
  onClose,
  settings,
  templates,
  onSettingsUpdated,
  onTemplatesUpdated,
}) => {
  const [tab, setTab] = useState<"providers" | "audio" | "templates" | "privacy">("providers");
  const [form, setForm] = useState<AppSettings>(settings);
  const [sttApiKey, setSttApiKey] = useState("");
  const [llmApiKey, setLlmApiKey] = useState("");
  const [discoveredModels, setDiscoveredModels] = useState<string[]>([]);
  const [discoverStatus, setDiscoverStatus] = useState<string | null>(null);
  const [devices, setDevices] = useState<AudioDeviceInfo[]>([]);
  const [localModels, setLocalModels] = useState<ModelStatus[]>([]);
  const [saving, setSaving] = useState(false);

  // Template editor state
  const [tplName, setTplName] = useState("");
  const [tplDesc, setTplDesc] = useState("");
  const [tplPrompt, setTplPrompt] = useState("");

  useEffect(() => {
    if (!isOpen) return;
    setForm(settings);
    setSttApiKey("");
    setLlmApiKey("");
    setDiscoverStatus(null);
    api.getAudioDevices().then(setDevices).catch(() => {});
    api.listModels().then(setLocalModels).catch(() => {});
  }, [isOpen, settings]);

  if (!isOpen) return null;

  const handleSave = async () => {
    setSaving(true);
    try {
      const patch: Record<string, string> = {
        stt_provider: form.sttProvider,
        stt_base_url: form.sttBaseUrl,
        stt_model: form.sttModel,
        stt_live_model: form.sttLiveModel,
        stt_prompt: form.sttPrompt,
        llm_provider: form.llmProvider,
        llm_base_url: form.llmBaseUrl,
        llm_model: form.llmModel,
        strict_local_only: String(form.strictLocalOnly),
        theme: form.theme,
        audio_retention: form.audioRetention,
        obsidian_vault_path: form.obsidianVaultPath,
        meeting_detection_enabled: String(form.meetingDetectionEnabled),
        default_language: form.defaultLanguage,
        default_summary_language: form.defaultSummaryLanguage,
        mic_device_id: form.micDeviceId,
        loopback_device_id: form.loopbackDeviceId,
        diarization_enabled: String(form.diarizationEnabled),
        live_stt_use_local: String(form.liveSttUseLocal),
        live_notes_enabled: String(form.liveNotesEnabled),
        live_notes_interval_secs: String(form.liveNotesIntervalSecs),
        auto_enhance_after_transcription: String(form.autoEnhanceAfterTranscription),
        auto_title_enabled: String(form.autoTitleEnabled),
      };
      if (sttApiKey.trim()) patch.stt_api_key = sttApiKey.trim();
      if (llmApiKey.trim()) patch.llm_api_key = llmApiKey.trim();

      const updated = await api.updateSettings(patch);
      onSettingsUpdated(updated);
      onClose();
    } finally {
      setSaving(false);
    }
  };

  const handleFetchModels = async () => {
    setDiscoverStatus("Fetching models...");
    try {
      const list = await api.discoverLlmModels(
        form.llmBaseUrl,
        llmApiKey.trim() || undefined
      );
      setDiscoveredModels(list);
      if (list.length > 0 && !list.includes(form.llmModel)) {
        setForm((f) => ({ ...f, llmModel: list[0] }));
      }
      setDiscoverStatus(`Found ${list.length} models`);
    } catch (e) {
      setDiscoverStatus(String(e));
    }
  };

  const handlePickVaultFolder = async () => {
    if (!isTauriEnv()) return;
    const selected = await open({ directory: true, multiple: false });
    if (typeof selected === "string") {
      setForm((f) => ({ ...f, obsidianVaultPath: selected }));
    }
  };

  const handleCreateTemplate = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!tplName.trim() || !tplPrompt.trim()) return;
    await api.upsertTemplate({
      name: tplName.trim(),
      description: tplDesc.trim() || "Custom template",
      systemPrompt: tplPrompt.trim(),
    });
    const list = await api.listTemplates();
    onTemplatesUpdated(list);
    setTplName("");
    setTplDesc("");
    setTplPrompt("");
  };

  const handleDeleteTemplate = async (id: string) => {
    await api.deleteTemplate(id);
    const list = await api.listTemplates();
    onTemplatesUpdated(list);
  };

  const mics = devices.filter((d) => d.kind === "mic");
  const loopbacks = devices.filter((d) => d.kind === "loopback");
  const whisperModels = localModels.filter((m) => m.artifact.kind === "whisper");

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center p-4 bg-black/45 backdrop-blur-[2px]">
      <div
        className="w-full max-w-2xl max-h-[86vh] flex flex-col rounded-2xl border overflow-hidden"
        style={{
          backgroundColor: "var(--bg-canvas)",
          borderColor: "var(--border-hairline)",
          boxShadow: "var(--shadow-modal)",
        }}
      >
        <div
          className="px-6 py-4 border-b flex items-center justify-between"
          style={{ borderColor: "var(--border-hairline)" }}
        >
          <h2 className="font-serif-display text-[22px] font-medium m-0">Settings</h2>
          <button
            type="button"
            onClick={onClose}
            className="p-1.5 rounded-lg cursor-pointer"
            style={{ color: "var(--ink-secondary)" }}
          >
            <X className="w-5 h-5" />
          </button>
        </div>

        {/* Sub-nav */}
        <div
          className="px-6 py-2.5 border-b flex flex-wrap items-center gap-2"
          style={{
            backgroundColor: "var(--bg-sidebar)",
            borderColor: "var(--border-hairline)",
          }}
        >
          {(
            [
              { id: "providers", label: "AI Providers" },
              { id: "audio", label: "Audio & Detection" },
              { id: "templates", label: "Templates" },
              { id: "privacy", label: "Privacy & Export" },
            ] as const
          ).map((t) => (
            <button
              key={t.id}
              type="button"
              onClick={() => setTab(t.id)}
              className="px-3 py-1.5 rounded-lg text-[13px] font-medium whitespace-nowrap cursor-pointer transition-colors"
              style={{
                backgroundColor: tab === t.id ? "var(--bg-surface)" : "transparent",
                color: tab === t.id ? "var(--ink-primary)" : "var(--ink-secondary)",
              }}
            >
              {t.label}
            </button>
          ))}
        </div>

        <div className="flex-1 overflow-y-auto px-6 py-5 space-y-6">
          {tab === "providers" && (
            <>
              {/* Transcription section */}
              <section className="space-y-3">
                <h3 className="text-[14px] font-semibold m-0">Transcription (STT)</h3>
                <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                  <label className="block space-y-1 text-[13px]">
                    <span style={{ color: "var(--ink-secondary)" }}>Provider</span>
                    <select
                      value={form.sttProvider}
                      onChange={(e) => {
                        const p = STT_PRESETS.find((x) => x.id === e.target.value);
                        setForm((f) => ({
                          ...f,
                          sttProvider: e.target.value,
                          sttBaseUrl: p?.baseUrl || f.sttBaseUrl,
                          sttModel:
                            e.target.value === "gemini"
                              ? "gemini-2.5-flash"
                              : e.target.value === "openai_compat"
                              ? "whisper-1"
                              : "whisper-large-v3-turbo-q5_0",
                        }));
                      }}
                      className="w-full px-3 py-2 rounded-lg border outline-none"
                      style={{
                        backgroundColor: "var(--bg-surface)",
                        borderColor: "var(--border-hairline)",
                      }}
                    >
                      {STT_PRESETS.map((p) => (
                        <option key={p.id} value={p.id}>
                          {p.label}
                        </option>
                      ))}
                    </select>
                  </label>

                  <label className="block space-y-1 text-[13px]">
                    <span style={{ color: "var(--ink-secondary)" }}>
                      {form.sttProvider === "local" ? "Final Pass Model" : "API Model Name"}
                    </span>
                    {form.sttProvider === "local" && whisperModels.length > 0 ? (
                      <select
                        value={form.sttModel}
                        onChange={(e) => setForm((f) => ({ ...f, sttModel: e.target.value }))}
                        className="w-full px-3 py-2 rounded-lg border outline-none"
                        style={{
                          backgroundColor: "var(--bg-surface)",
                          borderColor: "var(--border-hairline)",
                        }}
                      >
                        {whisperModels.map((m) => (
                          <option key={m.artifact.id} value={m.artifact.id}>
                            {m.artifact.name}
                            {m.installed ? " (Installed)" : " (Not installed)"}
                          </option>
                        ))}
                        {!whisperModels.some((m) => m.artifact.id === form.sttModel) && (
                          <option value={form.sttModel}>{form.sttModel}</option>
                        )}
                      </select>
                    ) : (
                      <input
                        type="text"
                        value={form.sttModel}
                        onChange={(e) => setForm((f) => ({ ...f, sttModel: e.target.value }))}
                        className="w-full px-3 py-2 rounded-lg border outline-none"
                        style={{
                          backgroundColor: "var(--bg-surface)",
                          borderColor: "var(--border-hairline)",
                        }}
                      />
                    )}
                  </label>
                </div>

                {form.sttProvider === "local" ? (
                  <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                    <label className="block space-y-1 text-[13px]">
                      <span style={{ color: "var(--ink-secondary)" }}>Live Streaming Model</span>
                      {whisperModels.length > 0 ? (
                        <select
                          value={form.sttLiveModel}
                          onChange={(e) =>
                            setForm((f) => ({ ...f, sttLiveModel: e.target.value }))
                          }
                          className="w-full px-3 py-2 rounded-lg border outline-none"
                          style={{
                            backgroundColor: "var(--bg-surface)",
                            borderColor: "var(--border-hairline)",
                          }}
                        >
                          {whisperModels.map((m) => (
                            <option key={m.artifact.id} value={m.artifact.id}>
                              {m.artifact.name}
                              {m.installed ? " (Installed)" : " (Not installed)"}
                            </option>
                          ))}
                          {!whisperModels.some((m) => m.artifact.id === form.sttLiveModel) && (
                            <option value={form.sttLiveModel}>{form.sttLiveModel}</option>
                          )}
                        </select>
                      ) : (
                        <input
                          type="text"
                          value={form.sttLiveModel}
                          onChange={(e) =>
                            setForm((f) => ({ ...f, sttLiveModel: e.target.value }))
                          }
                          className="w-full px-3 py-2 rounded-lg border outline-none"
                          style={{
                            backgroundColor: "var(--bg-surface)",
                            borderColor: "var(--border-hairline)",
                          }}
                        />
                      )}
                    </label>

                    <label className="flex items-center gap-2 sm:pt-6 text-[13px] cursor-pointer">
                      <input
                        type="checkbox"
                        checked={form.diarizationEnabled}
                        onChange={(e) =>
                          setForm((f) => ({ ...f, diarizationEnabled: e.target.checked }))
                        }
                      />
                      Enable local multi-speaker diarization (sherpa-onnx)
                    </label>
                  </div>
                ) : (
                  <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                    <label className="block space-y-1 text-[13px]">
                      <span style={{ color: "var(--ink-secondary)" }}>Base URL</span>
                      <input
                        type="url"
                        value={form.sttBaseUrl}
                        onChange={(e) => setForm((f) => ({ ...f, sttBaseUrl: e.target.value }))}
                        placeholder="https://api.openai.com/v1"
                        className="w-full px-3 py-2 rounded-lg border outline-none"
                        style={{
                          backgroundColor: "var(--bg-surface)",
                          borderColor: "var(--border-hairline)",
                        }}
                      />
                    </label>
                    <label className="block space-y-1 text-[13px]">
                      <span style={{ color: "var(--ink-secondary)" }}>
                        API Key (OS Keychain{form.sttHasApiKey ? " — saved" : ""})
                      </span>
                      <input
                        type="password"
                        value={sttApiKey}
                        onChange={(e) => setSttApiKey(e.target.value)}
                        placeholder={
                          form.sttHasApiKey
                            ? "••••••••••••"
                            : form.sttProvider === "gemini"
                            ? "AIza..."
                            : "sk-..."
                        }
                        className="w-full px-3 py-2 rounded-lg border outline-none"
                        style={{
                          backgroundColor: "var(--bg-surface)",
                          borderColor: "var(--border-hairline)",
                        }}
                      />
                    </label>
                  </div>
                )}

                <label className="block space-y-1 text-[13px]">
                  <span style={{ color: "var(--ink-secondary)" }}>
                    Vocabulary / Context Prompt (Optional)
                  </span>
                  <input
                    type="text"
                    value={form.sttPrompt}
                    onChange={(e) => setForm((f) => ({ ...f, sttPrompt: e.target.value }))}
                    placeholder="e.g. Bahasa Indonesia & English terms: sprint, staging, Folio, KPI..."
                    className="w-full px-3 py-2 rounded-lg border outline-none"
                    style={{
                      backgroundColor: "var(--bg-surface)",
                      borderColor: "var(--border-hairline)",
                    }}
                  />
                  <span className="block text-[11.5px]" style={{ color: "var(--ink-muted)" }}>
                    Guides Whisper spelling for mixed Bahasa Indonesia + English jargon, names, and acronyms.
                  </span>
                </label>

                <label className="flex items-center gap-2 pt-1 text-[13px] cursor-pointer">
                  <input
                    type="checkbox"
                    checked={form.liveSttUseLocal}
                    onChange={(e) =>
                      setForm((f) => ({ ...f, liveSttUseLocal: e.target.checked }))
                    }
                  />
                  Always use local Whisper for real-time live captions while recording
                </label>
              </section>

              <hr style={{ borderColor: "var(--border-hairline)" }} />

              {/* Summarization LLM section */}
              <section className="space-y-3">
                <h3 className="text-[14px] font-semibold m-0">
                  Summarization &amp; Ask AI (LLM)
                </h3>
                <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                  <label className="block space-y-1 text-[13px]">
                    <span style={{ color: "var(--ink-secondary)" }}>Provider Preset</span>
                    <select
                      value={form.llmProvider}
                      onChange={(e) => {
                        const preset = LLM_PRESETS.find((p) => p.id === e.target.value);
                        setForm((f) => ({
                          ...f,
                          llmProvider: e.target.value,
                          llmBaseUrl: preset?.baseUrl || f.llmBaseUrl,
                          llmModel:
                            e.target.value === "gemini"
                              ? "gemini-2.5-flash"
                              : f.llmModel,
                        }));
                      }}
                      className="w-full px-3 py-2 rounded-lg border outline-none"
                      style={{
                        backgroundColor: "var(--bg-surface)",
                        borderColor: "var(--border-hairline)",
                      }}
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
                      onChange={(e) => setForm((f) => ({ ...f, llmBaseUrl: e.target.value }))}
                      placeholder="http://localhost:11434/v1"
                      className="w-full px-3 py-2 rounded-lg border outline-none"
                      style={{
                        backgroundColor: "var(--bg-surface)",
                        borderColor: "var(--border-hairline)",
                      }}
                    />
                  </label>
                </div>

                <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                  <div className="space-y-1 text-[13px]">
                    <span style={{ color: "var(--ink-secondary)" }}>Model</span>
                    <div className="flex gap-1.5">
                      {discoveredModels.length > 0 ? (
                        <select
                          value={form.llmModel}
                          onChange={(e) => setForm((f) => ({ ...f, llmModel: e.target.value }))}
                          className="flex-1 min-w-0 px-3 py-2 rounded-lg border outline-none"
                          style={{
                            backgroundColor: "var(--bg-surface)",
                            borderColor: "var(--border-hairline)",
                          }}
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
                          value={form.llmModel}
                          onChange={(e) => setForm((f) => ({ ...f, llmModel: e.target.value }))}
                          className="flex-1 min-w-0 px-3 py-2 rounded-lg border outline-none"
                          style={{
                            backgroundColor: "var(--bg-surface)",
                            borderColor: "var(--border-hairline)",
                          }}
                        />
                      )}
                      <button
                        type="button"
                        onClick={handleFetchModels}
                        title="Discover available models"
                        className="px-2.5 py-2 rounded-lg border shrink-0 cursor-pointer"
                        style={{
                          borderColor: "var(--border-hairline)",
                          backgroundColor: "var(--bg-surface)",
                        }}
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

                  <label className="block space-y-1 text-[13px]">
                    <span style={{ color: "var(--ink-secondary)" }}>
                      API Key (OS Keychain{form.llmHasApiKey ? " — saved" : ""})
                    </span>
                    <input
                      type="password"
                      value={llmApiKey}
                      onChange={(e) => setLlmApiKey(e.target.value)}
                      placeholder={
                        form.llmHasApiKey ? "••••••••••••" : "Optional for Ollama / LM Studio"
                      }
                      className="w-full px-3 py-2 rounded-lg border outline-none"
                      style={{
                        backgroundColor: "var(--bg-surface)",
                        borderColor: "var(--border-hairline)",
                      }}
                    />
                  </label>
                </div>

                <div className="pt-2 grid grid-cols-1 sm:grid-cols-2 gap-3 items-center">
                  <label className="flex items-center gap-2 text-[13px] cursor-pointer">
                    <input
                      type="checkbox"
                      checked={form.liveNotesEnabled}
                      onChange={(e) =>
                        setForm((f) => ({ ...f, liveNotesEnabled: e.target.checked }))
                      }
                    />
                    Auto-update meeting notes while recording
                  </label>

                  <label className="block space-y-1 text-[13px]">
                    <span style={{ color: "var(--ink-secondary)" }}>Live Update Interval</span>
                    <select
                      value={form.liveNotesIntervalSecs}
                      onChange={(e) =>
                        setForm((f) => ({
                          ...f,
                          liveNotesIntervalSecs: Number(e.target.value),
                        }))
                      }
                      disabled={!form.liveNotesEnabled}
                      className="w-full px-3 py-2 rounded-lg border outline-none disabled:opacity-50"
                      style={{
                        backgroundColor: "var(--bg-surface)",
                        borderColor: "var(--border-hairline)",
                      }}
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
                        setForm((f) => ({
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
                        setForm((f) => ({ ...f, autoTitleEnabled: e.target.checked }))
                      }
                    />
                    Auto-generate title for untitled meetings
                  </label>
                </div>
              </section>
            </>
          )}

          {tab === "audio" && (
            <section className="space-y-4">
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                <label className="block space-y-1 text-[13px]">
                  <span style={{ color: "var(--ink-secondary)" }}>Microphone Input</span>
                  <select
                    value={form.micDeviceId}
                    onChange={(e) => setForm((f) => ({ ...f, micDeviceId: e.target.value }))}
                    className="w-full px-3 py-2 rounded-lg border outline-none"
                    style={{
                      backgroundColor: "var(--bg-surface)",
                      borderColor: "var(--border-hairline)",
                    }}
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
                  <span style={{ color: "var(--ink-secondary)" }}>
                    System Audio Output (Loopback)
                  </span>
                  <select
                    value={form.loopbackDeviceId}
                    onChange={(e) =>
                      setForm((f) => ({ ...f, loopbackDeviceId: e.target.value }))
                    }
                    className="w-full px-3 py-2 rounded-lg border outline-none"
                    style={{
                      backgroundColor: "var(--bg-surface)",
                      borderColor: "var(--border-hairline)",
                    }}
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
                    setForm((f) => ({ ...f, meetingDetectionEnabled: e.target.checked }))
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
                  onChange={(e) => setForm((f) => ({ ...f, audioRetention: e.target.value }))}
                  className="w-full px-3 py-2 rounded-lg border outline-none"
                  style={{
                    backgroundColor: "var(--bg-surface)",
                    borderColor: "var(--border-hairline)",
                  }}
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
          )}

          {tab === "templates" && (
            <section className="space-y-4">
              <div className="space-y-2">
                {templates.map((t) => (
                  <div
                    key={t.id}
                    className="p-3 rounded-xl border flex items-start justify-between gap-3"
                    style={{
                      backgroundColor: "var(--bg-surface)",
                      borderColor: "var(--border-hairline)",
                    }}
                  >
                    <div>
                      <div className="text-[13.5px] font-medium">
                        {t.name}{" "}
                        {t.isBuiltin && (
                          <span
                            className="text-[11px] font-normal ml-1"
                            style={{ color: "var(--ink-muted)" }}
                          >
                            (Built-in)
                          </span>
                        )}
                      </div>
                      <div className="text-[12.5px]" style={{ color: "var(--ink-secondary)" }}>
                        {t.description}
                      </div>
                    </div>
                    {!t.isBuiltin && (
                      <button
                        type="button"
                        onClick={() => handleDeleteTemplate(t.id)}
                        className="p-1.5 rounded-lg cursor-pointer"
                        style={{ color: "var(--ink-muted)" }}
                      >
                        <Trash2 className="w-4 h-4" />
                      </button>
                    )}
                  </div>
                ))}
              </div>

              <form
                onSubmit={handleCreateTemplate}
                className="p-4 rounded-xl border space-y-3"
                style={{
                  backgroundColor: "var(--bg-sidebar)",
                  borderColor: "var(--border-hairline)",
                }}
              >
                <div className="text-[13.5px] font-medium">New Custom Markdown Template</div>
                <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
                  <input
                    type="text"
                    value={tplName}
                    onChange={(e) => setTplName(e.target.value)}
                    placeholder="Template name (e.g. Weekly Ops)"
                    className="px-3 py-1.5 rounded-lg border text-[13px] outline-none"
                    style={{
                      backgroundColor: "var(--bg-surface)",
                      borderColor: "var(--border-hairline)",
                    }}
                  />
                  <input
                    type="text"
                    value={tplDesc}
                    onChange={(e) => setTplDesc(e.target.value)}
                    placeholder="Short description"
                    className="px-3 py-1.5 rounded-lg border text-[13px] outline-none"
                    style={{
                      backgroundColor: "var(--bg-surface)",
                      borderColor: "var(--border-hairline)",
                    }}
                  />
                </div>
                <textarea
                  value={tplPrompt}
                  onChange={(e) => setTplPrompt(e.target.value)}
                  rows={3}
                  placeholder="Markdown structure instructions for the AI..."
                  className="w-full px-3 py-2 rounded-lg border text-[13px] outline-none"
                  style={{
                    backgroundColor: "var(--bg-surface)",
                    borderColor: "var(--border-hairline)",
                  }}
                />
                <button
                  type="submit"
                  className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-[13px] font-medium cursor-pointer"
                  style={{
                    backgroundColor: "var(--accent)",
                    color: "var(--accent-ink)",
                  }}
                >
                  <Plus className="w-3.5 h-3.5" />
                  Add template
                </button>
              </form>
            </section>
          )}

          {tab === "privacy" && (
            <section className="space-y-5">
              <label
                className="flex items-start gap-3 p-3.5 rounded-xl border cursor-pointer"
                style={{
                  backgroundColor: form.strictLocalOnly
                    ? "var(--accent-subtle)"
                    : "var(--bg-surface)",
                  borderColor: form.strictLocalOnly
                    ? "var(--accent)"
                    : "var(--border-hairline)",
                }}
              >
                <input
                  type="checkbox"
                  className="mt-1"
                  checked={form.strictLocalOnly}
                  onChange={(e) =>
                    setForm((f) => ({ ...f, strictLocalOnly: e.target.checked }))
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
                      setForm((f) => ({ ...f, obsidianVaultPath: e.target.value }))
                    }
                    placeholder="C:\Users\You\Obsidian\Meetings"
                    className="flex-1 min-w-0 px-3 py-2 rounded-lg border outline-none"
                    style={{
                      backgroundColor: "var(--bg-surface)",
                      borderColor: "var(--border-hairline)",
                    }}
                  />
                  <button
                    type="button"
                    onClick={handlePickVaultFolder}
                    className="inline-flex items-center gap-1.5 px-3 py-2 rounded-lg border shrink-0 whitespace-nowrap cursor-pointer"
                    style={{
                      borderColor: "var(--border-hairline)",
                      backgroundColor: "var(--bg-surface)",
                    }}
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
                      setForm((f) => ({ ...f, defaultLanguage: e.target.value }))
                    }
                    className="w-full px-3 py-2 rounded-lg border outline-none"
                    style={{
                      backgroundColor: "var(--bg-surface)",
                      borderColor: "var(--border-hairline)",
                    }}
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
                      setForm((f) => ({ ...f, defaultSummaryLanguage: e.target.value }))
                    }
                    className="w-full px-3 py-2 rounded-lg border outline-none"
                    style={{
                      backgroundColor: "var(--bg-surface)",
                      borderColor: "var(--border-hairline)",
                    }}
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
                  onChange={(e) => setForm((f) => ({ ...f, theme: e.target.value }))}
                  className="w-full px-3 py-2 rounded-lg border outline-none"
                  style={{
                    backgroundColor: "var(--bg-surface)",
                    borderColor: "var(--border-hairline)",
                  }}
                >
                  <option value="system">Match system</option>
                  <option value="light">Warm paper light</option>
                  <option value="dark">Deep spruce dark</option>
                </select>
              </label>
            </section>
          )}
        </div>

        <div
          className="px-6 py-3.5 border-t flex items-center justify-end gap-2"
          style={{ borderColor: "var(--border-hairline)" }}
        >
          <button
            type="button"
            onClick={onClose}
            className="px-4 py-1.5 rounded-lg border text-[13px] cursor-pointer"
            style={{
              borderColor: "var(--border-strong)",
              color: "var(--ink-secondary)",
            }}
          >
            Cancel
          </button>
          <button
            type="button"
            onClick={handleSave}
            disabled={saving}
            className="px-4 py-1.5 rounded-lg text-[13px] font-medium cursor-pointer"
            style={{
              backgroundColor: "var(--accent)",
              color: "var(--accent-ink)",
            }}
          >
            {saving ? "Saving..." : "Save changes"}
          </button>
        </div>
      </div>
    </div>
  );
};
