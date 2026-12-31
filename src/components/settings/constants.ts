import type { AppSettings } from "../../types";

export type SettingsTabId =
  | "providers"
  | "audio"
  | "templates"
  | "sync"
  | "privacy"
  | "calendar"
  | "about";

export const SETTINGS_TABS: ReadonlyArray<{ id: SettingsTabId; label: string }> = [
  { id: "providers", label: "AI Providers" },
  { id: "audio", label: "Audio & Detection" },
  { id: "templates", label: "Templates" },
  { id: "sync", label: "Sync & Integrations" },
  { id: "privacy", label: "Privacy & General" },
  { id: "calendar", label: "Calendar" },
  { id: "about", label: "About" },
];

export const LLM_PRESETS: ReadonlyArray<{
  id: string;
  label: string;
  baseUrl: string;
  defaultModel?: string;
}> = [
  { id: "local_ollama", label: "Ollama (Local)", baseUrl: "http://localhost:11434/v1", defaultModel: "llama3.2" },
  { id: "local_lmstudio", label: "LM Studio (Local)", baseUrl: "http://localhost:1234/v1" },
  { id: "local_llamacpp", label: "llama-server (Local)", baseUrl: "http://localhost:8080/v1" },
  { id: "openai", label: "OpenAI", baseUrl: "https://api.openai.com/v1", defaultModel: "gpt-4o-mini" },
  {
    id: "gemini",
    label: "Google Gemini",
    baseUrl: "https://generativelanguage.googleapis.com/v1beta/openai",
    defaultModel: "gemini-2.5-flash",
  },
  { id: "openrouter", label: "OpenRouter", baseUrl: "https://openrouter.ai/api/v1", defaultModel: "openai/gpt-4o-mini" },
  { id: "groq", label: "Groq", baseUrl: "https://api.groq.com/openai/v1", defaultModel: "llama-3.3-70b-versatile" },
  { id: "deepseek", label: "DeepSeek", baseUrl: "https://api.deepseek.com/v1", defaultModel: "deepseek-chat" },
  { id: "custom", label: "Custom OpenAI-Compatible", baseUrl: "" },
];

export const STT_PRESETS = [
  { id: "local", label: "Local whisper.cpp + sherpa-onnx", baseUrl: "" },
  {
    id: "gemini",
    label: "Google Gemini Audio (Multimodal + Diarization)",
    baseUrl: "https://generativelanguage.googleapis.com/v1beta",
  },
  {
    id: "openai_compat",
    label: "OpenAI / Groq / Whisper API",
    baseUrl: "https://api.openai.com/v1",
  },
];

export const DEFAULT_STT_MODEL_BY_PROVIDER: Record<string, string> = {
  gemini: "gemini-2.5-flash",
  openai_compat: "whisper-1",
  local: "whisper-large-v3-turbo-q5_0",
};

export const INPUT_STYLE = {
  backgroundColor: "var(--bg-surface)",
  borderColor: "var(--border-hairline)",
};

export function buildSettingsPatch(
  form: AppSettings,
  sttApiKey: string,
  llmApiKey: string
): Record<string, string> {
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
    backup_folder: form.backupFolder,
    backup_interval: form.backupInterval,
    embedding_model: form.embeddingModel,
    embedding_backend: form.embeddingBackend,
    calendar_google_client_id: form.calendarGoogleClientId,
    calendar_ms_client_id: form.calendarMsClientId,
    action_reminders_enabled: String(form.actionRemindersEnabled),
    global_shortcut_record: form.globalShortcutRecord,
    global_shortcut_bookmark: form.globalShortcutBookmark,
    global_shortcut_pause: form.globalShortcutPause,
    mini_pill_mode: form.miniPillMode,
    mini_pill_x: form.miniPillX,
    mini_pill_y: form.miniPillY,
  };
  if (sttApiKey.trim()) patch.stt_api_key = sttApiKey.trim();
  if (llmApiKey.trim()) patch.llm_api_key = llmApiKey.trim();
  return patch;
}
