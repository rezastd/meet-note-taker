import React, { useEffect, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { X } from "lucide-react";
import type { AppSettings, AudioDeviceInfo, ModelStatus, Template } from "../types";
import { api, isTauriEnv } from "../lib";
import { buildSettingsPatch, SETTINGS_TABS, type SettingsTabId } from "./settings/constants";
import { SttSection } from "./settings/SttSection";
import { LlmSection } from "./settings/LlmSection";
import { AudioTab } from "./settings/AudioTab";
import { TemplatesTab } from "./settings/TemplatesTab";
import { SyncTab } from "./settings/SyncTab";
import { PrivacyTab } from "./settings/PrivacyTab";
import { AboutTab } from "./settings/AboutTab";
import { CalendarTab } from "./settings/CalendarTab";
import type { UseUpdaterReturn } from "../useUpdater";
import type { SyncTarget } from "../types";

interface SettingsModalProps {
  isOpen: boolean;
  initialTab?: SettingsTabId;
  onClose: () => void;
  settings: AppSettings;
  templates: Template[];
  activeRecordingLocalOnly?: boolean;
  syncTargets: SyncTarget[];
  updater?: UseUpdaterReturn;
  onSettingsUpdated: (s: AppSettings) => void;
  onTemplatesUpdated: (t: Template[]) => void;
  onSyncTargetsUpdated: (targets: SyncTarget[]) => void;
}

export const SettingsModal: React.FC<SettingsModalProps> = ({
  isOpen,
  initialTab = "providers",
  onClose,
  settings,
  templates,
  activeRecordingLocalOnly = false,
  syncTargets,
  updater,
  onSettingsUpdated,
  onTemplatesUpdated,
  onSyncTargetsUpdated,
}) => {
  const [tab, setTab] = useState<SettingsTabId>("providers");
  const [form, setForm] = useState<AppSettings>(settings);
  const settingsRef = useRef(settings);
  settingsRef.current = settings;
  const [sttApiKey, setSttApiKey] = useState("");
  const [llmApiKey, setLlmApiKey] = useState("");
  const [discoveredModels, setDiscoveredModels] = useState<string[]>([]);
  const [discoverStatus, setDiscoverStatus] = useState<string | null>(null);
  const [devices, setDevices] = useState<AudioDeviceInfo[]>([]);
  const [localModels, setLocalModels] = useState<ModelStatus[]>([]);
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);

  useEffect(() => {
    if (!isOpen) return;
    setTab(initialTab);
    setForm(settingsRef.current);
    setSttApiKey("");
    setLlmApiKey("");
    setDiscoveredModels([]);
    setDiscoverStatus(null);
    setSaveError(null);
    api.getAudioDevices().then(setDevices).catch(() => {});
    api.listModels().then(setLocalModels).catch(() => {});
  }, [isOpen, initialTab]);

  if (!isOpen) return null;

  const handleSave = async () => {
    setSaving(true);
    setSaveError(null);
    try {
      const patch = buildSettingsPatch(form, sttApiKey, llmApiKey);
      const updated = await api.updateSettings(patch);
      onSettingsUpdated(updated);
      onClose();
    } catch (e) {
      setSaveError(String(e));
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

  const handlePickBackupFolder = async () => {
    if (!isTauriEnv()) return;
    const selected = await api.pickBackupFolder();
    if (selected) {
      setForm((f) => ({ ...f, backupFolder: selected }));
      onSettingsUpdated(await api.getSettings());
    }
  };

  const handlePickCalendarFile = async (): Promise<string | null> => {
    if (!isTauriEnv()) return null;
    const selected = await open({
      directory: false,
      multiple: false,
      filters: [{ name: "Calendar file", extensions: ["ics"] }],
    });
    return typeof selected === "string" ? selected : null;
  };

  const handlePickBackupFile = async (): Promise<string | null> => {
    if (!isTauriEnv()) return null;
    const selected = await open({
      directory: false,
      multiple: false,
      filters: [{ name: "Folio backup", extensions: ["folio-backup", "enc", "zip"] }],
    });
    return typeof selected === "string" ? selected : null;
  };

  const handleSaveTemplate = async (tpl: {
    id?: string;
    name: string;
    description: string;
    systemPrompt: string;
  }): Promise<Template> => {
    const saved = await api.upsertTemplate(tpl);
    onTemplatesUpdated(await api.listTemplates());
    return saved;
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
                onResetDiscoveredModels={() => {
                  setDiscoveredModels([]);
                  setDiscoverStatus(null);
                }}
              />
              {(form.sttProvider !== "local" || !form.llmProvider.startsWith("local_")) &&
                (form.strictLocalOnly ? (
                  <div
                    className="p-3 rounded-xl border text-[12.5px]"
                    style={{
                      backgroundColor: "var(--warning-subtle)",
                      borderColor: "var(--warning)",
                      color: "var(--warning)",
                    }}
                  >
                    Global Strict Local-Only Mode is enabled in Privacy &amp; Export and will block
                    external 3rd-party API calls until turned off.
                  </div>
                ) : activeRecordingLocalOnly ? (
                  <div
                    className="p-3 rounded-xl border text-[12.5px]"
                    style={{
                      backgroundColor: "var(--warning-subtle)",
                      borderColor: "var(--warning)",
                      color: "var(--warning)",
                    }}
                  >
                    The active recording has its per-meeting Local-only lock enabled. Unlock
                    &ldquo;Local only&rdquo; in the meeting toolbar to allow 3rd-party API calls
                    for this call.
                  </div>
                ) : null)}
            </>
          )}

          {tab === "audio" && (
            <AudioTab form={form} mics={mics} loopbacks={loopbacks} onChangeForm={setForm} />
          )}

          {tab === "templates" && (
            <TemplatesTab
              templates={templates}
              onSaveTemplate={handleSaveTemplate}
              onDeleteTemplate={handleDeleteTemplate}
            />
          )}

          {tab === "sync" && (
            <SyncTab
              form={form}
              onChangeForm={setForm}
              onPickVaultFolder={() => void handlePickVaultFolder()}
              syncTargets={syncTargets}
              onSyncTargetsUpdated={onSyncTargetsUpdated}
            />
          )}

          {tab === "privacy" && (
            <PrivacyTab
              form={form}
              onChangeForm={setForm}
              onPickBackupFolder={handlePickBackupFolder}
              onPickBackupFile={handlePickBackupFile}
            />
          )}

          {tab === "calendar" && (
            <CalendarTab
              form={form}
              onChangeForm={setForm}
              onPickCalendarFile={handlePickCalendarFile}
              onCalendarChanged={async () => {
                onSettingsUpdated(await api.getSettings());
              }}
            />
          )}

          {tab === "about" && (
            <AboutTab updater={updater} strictLocalOnly={form.strictLocalOnly} />
          )}
        </div>

        {saveError && (
          <div
            className="mx-6 mb-3 px-3 py-2 rounded-lg border text-[12.5px]"
            style={{
              backgroundColor: "var(--recording-subtle)",
              borderColor: "var(--recording)",
              color: "var(--recording)",
            }}
          >
            {saveError}
          </div>
        )}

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
