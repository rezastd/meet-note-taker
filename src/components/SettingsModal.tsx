import React, { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { X } from "lucide-react";
import type { AppSettings, AudioDeviceInfo, ModelStatus, Template } from "../types";
import { api, isTauriEnv } from "../lib";
import { buildSettingsPatch, SETTINGS_TABS, type SettingsTabId } from "./settings/constants";
import { SttSection } from "./settings/SttSection";
import { LlmSection } from "./settings/LlmSection";
import { AudioTab } from "./settings/AudioTab";
import { TemplatesTab } from "./settings/TemplatesTab";
import { PrivacyTab } from "./settings/PrivacyTab";

interface SettingsModalProps {
  isOpen: boolean;
  onClose: () => void;
  settings: AppSettings;
  templates: Template[];
  onSettingsUpdated: (s: AppSettings) => void;
  onTemplatesUpdated: (t: Template[]) => void;
}

export const SettingsModal: React.FC<SettingsModalProps> = ({
  isOpen,
  onClose,
  settings,
  templates,
  onSettingsUpdated,
  onTemplatesUpdated,
}) => {
  const [tab, setTab] = useState<SettingsTabId>("providers");
  const [form, setForm] = useState<AppSettings>(settings);
  const [sttApiKey, setSttApiKey] = useState("");
  const [llmApiKey, setLlmApiKey] = useState("");
  const [discoveredModels, setDiscoveredModels] = useState<string[]>([]);
  const [discoverStatus, setDiscoverStatus] = useState<string | null>(null);
  const [devices, setDevices] = useState<AudioDeviceInfo[]>([]);
  const [localModels, setLocalModels] = useState<ModelStatus[]>([]);
  const [saving, setSaving] = useState(false);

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
      const patch = buildSettingsPatch(form, sttApiKey, llmApiKey);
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
      const list = await api.discoverLlmModels(form.llmBaseUrl, llmApiKey.trim() || undefined);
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

  const handleCreateTemplate = async (tpl: {
    name: string;
    description: string;
    systemPrompt: string;
  }) => {
    await api.upsertTemplate(tpl);
    onTemplatesUpdated(await api.listTemplates());
  };

  const handleDeleteTemplate = async (id: string) => {
    await api.deleteTemplate(id);
    onTemplatesUpdated(await api.listTemplates());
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

        <div
          className="px-6 py-2.5 border-b flex flex-wrap items-center gap-2"
          style={{
            backgroundColor: "var(--bg-sidebar)",
            borderColor: "var(--border-hairline)",
          }}
        >
          {SETTINGS_TABS.map((t) => (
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
              <SttSection
                form={form}
                sttApiKey={sttApiKey}
                whisperModels={whisperModels}
                onChangeForm={setForm}
                onChangeSttApiKey={setSttApiKey}
              />
              <hr style={{ borderColor: "var(--border-hairline)" }} />
              <LlmSection
                form={form}
                llmApiKey={llmApiKey}
                discoveredModels={discoveredModels}
                discoverStatus={discoverStatus}
                onChangeForm={setForm}
                onChangeLlmApiKey={setLlmApiKey}
                onFetchModels={() => void handleFetchModels()}
              />
            </>
          )}

          {tab === "audio" && (
            <AudioTab form={form} mics={mics} loopbacks={loopbacks} onChangeForm={setForm} />
          )}

          {tab === "templates" && (
            <TemplatesTab
              templates={templates}
              onCreateTemplate={handleCreateTemplate}
              onDeleteTemplate={handleDeleteTemplate}
            />
          )}

          {tab === "privacy" && (
            <PrivacyTab
              form={form}
              onChangeForm={setForm}
              onPickVaultFolder={() => void handlePickVaultFolder()}
            />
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
            onClick={() => void handleSave()}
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
