import React, { useState } from "react";
import {
  AlertCircle,
  CheckCircle2,
  FolderOpen,
  Globe,
  Link2,
  Loader2,
  Lock,
  Pencil,
  Plus,
  RefreshCw,
  Search,
  Trash2,
  Webhook,
} from "lucide-react";
import type {
  AppSettings,
  NotionSearchTarget,
  SyncTarget,
  SyncTargetKind,
  SyncTestResult,
} from "../../types";
import { api } from "../../lib";
import { INPUT_STYLE } from "./constants";

interface SyncTabProps {
  form: AppSettings;
  onChangeForm: React.Dispatch<React.SetStateAction<AppSettings>>;
  onPickVaultFolder: () => void;
  syncTargets: SyncTarget[];
  onSyncTargetsUpdated: (targets: SyncTarget[]) => void;
}

interface DraftTargetForm {
  id?: string;
  kind: SyncTargetKind;
  name: string;
  enabled: boolean;
  autoSync: boolean;
  syncExistingAfterSave: boolean;
  filterTagsText: string;
  hasExistingSecret: boolean;
  secret: string;
  // Notion
  notionTargetId: string;
  notionTargetType?: string;
  notionTargetTitle?: string;
  // Webhook
  webhookUrl: string;
  webhookFormat: "json" | "slack" | "discord";
  webhookAuthType: "none" | "bearer" | "header";
  webhookAuthHeaderName: string;
}

function emptyDraft(kind: SyncTargetKind): DraftTargetForm {
  return {
    kind,
    name: kind === "notion" ? "Notion Meeting Notes" : "Webhook",
    enabled: true,
    autoSync: true,
    syncExistingAfterSave: true,
    filterTagsText: "",
    hasExistingSecret: false,
    secret: "",
    notionTargetId: "",
    notionTargetType: undefined,
    notionTargetTitle: undefined,
    webhookUrl: "",
    webhookFormat: "json",
    webhookAuthType: "none",
    webhookAuthHeaderName: "X-Webhook-Secret",
  };
}

function draftFromTarget(t: SyncTarget): DraftTargetForm {
  const cfg = (t.config ?? {}) as Record<string, unknown>;
  return {
    id: t.id,
    kind: t.kind,
    name: t.name,
    enabled: t.enabled,
    autoSync: t.autoSync,
    syncExistingAfterSave: false,
    filterTagsText: t.filterTags.join(", "),
    hasExistingSecret: t.hasSecret,
    secret: "",
    notionTargetId: typeof cfg.targetId === "string" ? cfg.targetId : "",
    notionTargetType: typeof cfg.targetType === "string" ? cfg.targetType : undefined,
    notionTargetTitle: typeof cfg.targetTitle === "string" ? cfg.targetTitle : undefined,
    webhookUrl: typeof cfg.url === "string" ? cfg.url : "",
    webhookFormat:
      cfg.format === "slack" || cfg.format === "discord" ? cfg.format : "json",
    webhookAuthType:
      cfg.authType === "bearer" || cfg.authType === "header" ? cfg.authType : "none",
    webhookAuthHeaderName:
      typeof cfg.authHeaderName === "string" && cfg.authHeaderName.trim()
        ? cfg.authHeaderName
        : "X-Webhook-Secret",
  };
}

function buildTargetConfig(draft: DraftTargetForm): Record<string, unknown> {
  if (draft.kind === "notion") {
    return {
      targetId: draft.notionTargetId.trim(),
      ...(draft.notionTargetType ? { targetType: draft.notionTargetType } : {}),
      ...(draft.notionTargetTitle ? { targetTitle: draft.notionTargetTitle } : {}),
    };
  }
  return {
    url: draft.webhookUrl.trim(),
    format: draft.webhookFormat,
    authType: draft.webhookAuthType,
    ...(draft.webhookAuthType === "header"
      ? { authHeaderName: draft.webhookAuthHeaderName.trim() || "X-Webhook-Secret" }
      : {}),
  };
}

function parseTagList(raw: string): string[] {
  return raw
    .split(",")
    .map((s) => s.trim().replace(/^#+/, ""))
    .filter(Boolean);
}

export const SyncTab: React.FC<SyncTabProps> = ({
  form,
  onChangeForm,
  onPickVaultFolder,
  syncTargets,
  onSyncTargetsUpdated,
}) => {
  const [draft, setDraft] = useState<DraftTargetForm | null>(null);
  const [savingTarget, setSavingTarget] = useState(false);
  const [formError, setFormError] = useState<string | null>(null);
  const [testResult, setTestResult] = useState<SyncTestResult | null>(null);
  const [testingDraft, setTestingDraft] = useState(false);

  const [notionResults, setNotionResults] = useState<NotionSearchTarget[]>([]);
  const [searchingNotion, setSearchingNotion] = useState(false);
  const [notionQuery, setNotionQuery] = useState("");
  const [showNotionBrowser, setShowNotionBrowser] = useState(false);

  const [cardTests, setCardTests] = useState<
    Record<string, { loading: boolean; ok?: boolean; message?: string }>
  >({});
  const [cardSyncs, setCardSyncs] = useState<
    Record<string, { loading: boolean; ok?: boolean; message?: string }>
  >({});

  const openEditor = (next: DraftTargetForm) => {
    setDraft(next);
    setFormError(null);
    setTestResult(null);
    setNotionResults([]);
    setShowNotionBrowser(false);
    setNotionQuery("");
  };

  const handleBrowseNotion = async (queryOverride?: string) => {
    if (!draft) return;
    setSearchingNotion(true);
    setFormError(null);
    setShowNotionBrowser(true);
    try {
      const items = await api.searchNotionTargets({
        targetId: draft.id,
        tokenOverride: draft.secret.trim() || undefined,
        query: (queryOverride ?? notionQuery).trim() || undefined,
      });
      setNotionResults(items);
    } catch (e) {
      setFormError(String(e));
    } finally {
      setSearchingNotion(false);
    }
  };

  const handleTestDraft = async () => {
    if (!draft) return;
    setTestingDraft(true);
    setFormError(null);
    setTestResult(null);
    try {
      const res = await api.testSyncTarget({
        kind: draft.kind,
        targetId: draft.id,
        config: buildTargetConfig(draft),
        secretOverride: draft.secret.trim() || undefined,
      });
      setTestResult(res);
      if (draft.kind === "notion" && res.targetType && res.targetTitle) {
        setDraft((prev) =>
          prev
            ? {
                ...prev,
                notionTargetType: res.targetType ?? prev.notionTargetType,
                notionTargetTitle: res.targetTitle ?? prev.notionTargetTitle,
              }
            : prev
        );
      }
    } catch (e) {
      setFormError(String(e));
    } finally {
      setTestingDraft(false);
    }
  };

  const handleSaveDraft = async () => {
    if (!draft) return;
    setFormError(null);
    if (!draft.name.trim()) {
      setFormError("Please enter a name for this destination.");
      return;
    }
    if (draft.kind === "notion") {
      if (!draft.notionTargetId.trim()) {
        setFormError("Please select or paste a Notion page or database URL/ID.");
        return;
      }
      if (!draft.hasExistingSecret && !draft.secret.trim()) {
        setFormError("Please paste your Notion Internal Integration Token.");
        return;
      }
    } else if (!draft.webhookUrl.trim()) {
      setFormError("Please enter a webhook URL.");
      return;
    }

    setSavingTarget(true);
    try {
      const saved = await api.upsertSyncTarget({
        id: draft.id,
        kind: draft.kind,
        name: draft.name.trim(),
        enabled: draft.enabled,
        autoSync: draft.autoSync,
        filterTags: parseTagList(draft.filterTagsText),
        config: buildTargetConfig(draft),
        secret: draft.secret.trim() || undefined,
        clearSecret:
          draft.kind === "webhook" && draft.webhookAuthType === "none" ? true : undefined,
      });
      onSyncTargetsUpdated(await api.listSyncTargets());
      const shouldSyncExisting = draft.enabled && draft.syncExistingAfterSave;
      setDraft(null);
      setTestResult(null);
      if (shouldSyncExisting) {
        void handleSyncCard(saved);
      }
    } catch (e) {
      setFormError(String(e));
    } finally {
      setSavingTarget(false);
    }
  };

  const handleDeleteTarget = async (id: string) => {
    await api.deleteSyncTarget(id);
    onSyncTargetsUpdated(await api.listSyncTargets());
    if (draft?.id === id) setDraft(null);
  };

  const handleSyncCard = async (t: SyncTarget) => {
    setCardSyncs((prev) => ({ ...prev, [t.id]: { loading: true } }));
    try {
      const res = await api.syncTargetAllMeetings(t.id, false);
      let ok = true;
      let message: string;
      if (res.total === 0) {
        message = "No completed meetings with enhanced notes to sync.";
      } else if (res.failed > 0) {
        ok = false;
        message = `${res.synced} synced, ${res.failed} failed${res.firstError ? `: ${res.firstError}` : ""}`;
      } else if (res.synced === 0 && res.alreadyUpToDate > 0) {
        message = `All ${res.alreadyUpToDate} matching meetings are already up to date.`;
      } else if (res.synced === 0 && res.skipped > 0) {
        message = `Skipped ${res.skipped} local-only meeting${res.skipped === 1 ? "" : "s"}.`;
      } else {
        message = `Synced ${res.synced} meeting${res.synced === 1 ? "" : "s"}${res.alreadyUpToDate > 0 ? ` (${res.alreadyUpToDate} already up to date)` : ""}${res.skipped > 0 ? ` (${res.skipped} local-only skipped)` : ""}.`;
      }
      setCardSyncs((prev) => ({
        ...prev,
        [t.id]: { loading: false, ok, message },
      }));
    } catch (e) {
      setCardSyncs((prev) => ({
        ...prev,
        [t.id]: { loading: false, ok: false, message: String(e) },
      }));
    }
  };

  const handleTestCard = async (t: SyncTarget) => {
    setCardTests((prev) => ({ ...prev, [t.id]: { loading: true } }));
    try {
      const res = await api.testSyncTarget({
        kind: t.kind,
        targetId: t.id,
        config: t.config as Record<string, unknown>,
      });
      setCardTests((prev) => ({
        ...prev,
        [t.id]: { loading: false, ok: res.ok, message: res.message },
      }));
    } catch (e) {
      setCardTests((prev) => ({
        ...prev,
        [t.id]: { loading: false, ok: false, message: String(e) },
      }));
    }
  };

  return (
    <section className="space-y-6">
      {/* Cloud & Webhook Destinations */}
      <div className="space-y-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h3 className="text-[14px] font-semibold m-0">Cloud &amp; Webhook Destinations</h3>
            <p className="text-[12px] m-0 mt-0.5" style={{ color: "var(--ink-secondary)" }}>
              Automatically sync Enhanced Notes &amp; metadata after meetings finish.
            </p>
          </div>
          {!draft && (
            <div className="flex items-center gap-2">
              <button
                type="button"
                onClick={() => openEditor(emptyDraft("notion"))}
                className="inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg border text-[12.5px] font-medium cursor-pointer"
                style={INPUT_STYLE}
              >
                <Plus className="w-3.5 h-3.5" />
                Add Notion
              </button>
              <button
                type="button"
                onClick={() => openEditor(emptyDraft("webhook"))}
                className="inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg border text-[12.5px] font-medium cursor-pointer"
                style={INPUT_STYLE}
              >
                <Plus className="w-3.5 h-3.5" />
                Add Webhook
              </button>
            </div>
          )}
        </div>

        {/* Configured Target List */}
        {syncTargets.length === 0 && !draft && (
          <div
            className="p-4 rounded-xl border text-[12.5px]"
            style={{
              backgroundColor: "var(--bg-surface)",
              borderColor: "var(--border-hairline)",
              color: "var(--ink-secondary)",
            }}
          >
            No Notion pages or webhooks configured yet. Add one above to auto-sync enhanced notes.
          </div>
        )}

        <div className="space-y-2.5">
          {syncTargets.map((target) => {
            const cfg = (target.config ?? {}) as Record<string, unknown>;
            const subtitle =
              target.kind === "notion"
                ? typeof cfg.targetTitle === "string" && cfg.targetTitle
                  ? `${cfg.targetType === "database" ? "Database" : "Page"}: ${cfg.targetTitle}`
                  : `Target ID: ${String(cfg.targetId || "Not set")}`
                : `${String(cfg.format || "json").toUpperCase()} → ${String(cfg.url || "")}`;
            const testState = cardTests[target.id];
            const syncState = cardSyncs[target.id];

            return (
              <div
                key={target.id}
                className="p-3.5 rounded-xl border space-y-2"
                style={{
                  backgroundColor: "var(--bg-surface)",
                  borderColor: "var(--border-hairline)",
                  opacity: target.enabled ? 1 : 0.72,
                }}
              >
                <div className="flex items-start justify-between gap-2">
                  <div className="min-w-0 flex-1">
                    <div className="flex flex-wrap items-center gap-1.5">
                      <span
                        className="inline-flex items-center gap-1 px-2 py-0.5 rounded-md text-[11px] font-medium"
                        style={{
                          backgroundColor: "var(--bg-sidebar)",
                          color: "var(--ink-primary)",
                        }}
                      >
                        {target.kind === "notion" ? (
                          <Globe className="w-3 h-3" />
                        ) : (
                          <Webhook className="w-3 h-3" />
                        )}
                        {target.kind === "notion" ? "Notion" : "Webhook"}
                      </span>
                      <span className="text-[13.5px] font-medium truncate">{target.name}</span>
                      {target.autoSync && target.enabled && (
                        <span
                          className="px-1.5 py-0.5 rounded text-[10.5px] font-medium"
                          style={{
                            backgroundColor: "var(--accent-subtle)",
                            color: "var(--accent)",
                          }}
                        >
                          Auto-sync
                        </span>
                      )}
                      {!target.enabled && (
                        <span
                          className="px-1.5 py-0.5 rounded text-[10.5px]"
                          style={{
                            backgroundColor: "var(--bg-sidebar)",
                            color: "var(--ink-muted)",
                          }}
                        >
                          Disabled
                        </span>
                      )}
                    </div>
                    <p
                      className="text-[12px] m-0 mt-1 truncate"
                      style={{ color: "var(--ink-secondary)" }}
                      title={subtitle}
                    >
                      {subtitle}
                    </p>
                    {target.filterTags.length > 0 && (
                      <div className="flex flex-wrap items-center gap-1 mt-1.5">
                        <span className="text-[11px]" style={{ color: "var(--ink-muted)" }}>
                          Tags:
                        </span>
                        {target.filterTags.map((tag) => (
                          <span
                            key={tag}
                            className="px-1.5 py-0.5 rounded-full border text-[10.5px]"
                            style={{
                              borderColor: "var(--border-hairline)",
                              color: "var(--ink-secondary)",
                            }}
                          >
                            #{tag}
                          </span>
                        ))}
                      </div>
                    )}
                  </div>

                  <div className="flex items-center gap-1 shrink-0">
                    <button
                      type="button"
                      onClick={() => void handleSyncCard(target)}
                      disabled={!target.enabled || syncState?.loading}
                      className="inline-flex items-center gap-1 px-2 py-1 rounded-md border text-[11.5px] cursor-pointer disabled:opacity-50"
                      style={{
                        borderColor: "var(--border-hairline)",
                        color: "var(--ink-primary)",
                      }}
                    >
                      {syncState?.loading ? (
                        <Loader2 className="w-3 h-3 animate-spin" />
                      ) : (
                        <RefreshCw className="w-3 h-3" />
                      )}
                      {syncState?.loading ? "Syncing..." : "Sync notes"}
                    </button>
                    <button
                      type="button"
                      onClick={() => void handleTestCard(target)}
                      disabled={testState?.loading}
                      className="px-2 py-1 rounded-md border text-[11.5px] cursor-pointer"
                      style={{
                        borderColor: "var(--border-hairline)",
                        color: "var(--ink-secondary)",
                      }}
                    >
                      {testState?.loading ? "Testing..." : "Test"}
                    </button>
                    <button
                      type="button"
                      onClick={() => openEditor(draftFromTarget(target))}
                      title="Edit destination"
                      className="p-1.5 rounded-md border cursor-pointer"
                      style={{
                        borderColor: "var(--border-hairline)",
                        color: "var(--ink-secondary)",
                      }}
                    >
                      <Pencil className="w-3.5 h-3.5" />
                    </button>
                    <button
                      type="button"
                      onClick={() => void handleDeleteTarget(target.id)}
                      title="Delete destination"
                      className="p-1.5 rounded-md border cursor-pointer"
                      style={{
                        borderColor: "var(--border-hairline)",
                        color: "var(--recording)",
                      }}
                    >
                      <Trash2 className="w-3.5 h-3.5" />
                    </button>
                  </div>
                </div>

                {testState && !testState.loading && testState.message && (
                  <div
                    className="flex items-center gap-1.5 text-[11.5px] pt-1"
                    style={{
                      color: testState.ok ? "var(--accent)" : "var(--recording)",
                    }}
                  >
                    {testState.ok ? (
                      <CheckCircle2 className="w-3.5 h-3.5 shrink-0" />
                    ) : (
                      <AlertCircle className="w-3.5 h-3.5 shrink-0" />
                    )}
                    <span>{testState.message}</span>
                  </div>
                )}

                {syncState && !syncState.loading && syncState.message && (
                  <div
                    className="flex items-center gap-1.5 text-[11.5px] pt-1"
                    style={{
                      color: syncState.ok ? "var(--accent)" : "var(--recording)",
                    }}
                  >
                    {syncState.ok ? (
                      <CheckCircle2 className="w-3.5 h-3.5 shrink-0" />
                    ) : (
                      <AlertCircle className="w-3.5 h-3.5 shrink-0" />
                    )}
                    <span>{syncState.message}</span>
                  </div>
                )}
              </div>
            );
          })}
        </div>

        {/* Add / Edit Form */}
        {draft && (
          <div
            className="p-4 rounded-xl border space-y-3.5"
            style={{
              backgroundColor: "var(--bg-sidebar)",
              borderColor: "var(--border-strong)",
            }}
          >
            <div className="flex items-center justify-between">
              <span className="text-[13.5px] font-semibold">
                {draft.id ? "Edit" : "New"} {draft.kind === "notion" ? "Notion Destination" : "Webhook Destination"}
              </span>
              <button
                type="button"
                onClick={() => setDraft(null)}
                className="text-[12px] cursor-pointer"
                style={{ color: "var(--ink-secondary)" }}
              >
                Cancel
              </button>
            </div>

            <label className="block space-y-1 text-[12.5px]">
              <span style={{ color: "var(--ink-secondary)" }}>Destination Name</span>
              <input
                type="text"
                value={draft.name}
                onChange={(e) => setDraft({ ...draft, name: e.target.value })}
                placeholder={draft.kind === "notion" ? "Team Notion Notes" : "n8n Automation"}
                className="w-full px-3 py-1.5 rounded-lg border outline-none"
                style={INPUT_STYLE}
              />
            </label>

            {draft.kind === "notion" ? (
              <>
                <div
                  className="p-2.5 rounded-lg border text-[11.5px] space-y-1"
                  style={{
                    backgroundColor: "var(--bg-surface)",
                    borderColor: "var(--border-hairline)",
                    color: "var(--ink-secondary)",
                  }}
                >
                  <div className="font-medium" style={{ color: "var(--ink-primary)" }}>
                    Notion Setup (Internal Integration)
                  </div>
                  <ol className="m-0 pl-4 space-y-0.5">
                    <li>Create an Internal Integration in Notion and copy its Secret token.</li>
                    <li>
                      Open your target Notion Page or Database → <strong>··· → Connections</strong>{" "}
                      and invite that integration.
                    </li>
                    <li>Paste the token below, then browse or paste your Notion Page/Database URL.</li>
                  </ol>
                </div>

                <label className="block space-y-1 text-[12.5px]">
                  <span style={{ color: "var(--ink-secondary)" }}>
                    Notion Integration Token (stored in OS Keychain)
                  </span>
                  <input
                    type="password"
                    value={draft.secret}
                    onChange={(e) => setDraft({ ...draft, secret: e.target.value })}
                    placeholder={
                      draft.hasExistingSecret
                        ? "Saved in keychain — leave blank to keep existing"
                        : "ntn_... or secret_..."
                    }
                    className="w-full px-3 py-1.5 rounded-lg border outline-none"
                    style={INPUT_STYLE}
                  />
                </label>

                <div className="space-y-1.5 text-[12.5px]">
                  <div className="flex items-center justify-between gap-2">
                    <span style={{ color: "var(--ink-secondary)" }}>
                      Target Notion Page or Database URL / ID
                    </span>
                    <button
                      type="button"
                      onClick={() => void handleBrowseNotion()}
                      disabled={searchingNotion}
                      className="inline-flex items-center gap-1 px-2 py-1 rounded-md border text-[11.5px] cursor-pointer"
                      style={INPUT_STYLE}
                    >
                      {searchingNotion ? (
                        <Loader2 className="w-3 h-3 animate-spin" />
                      ) : (
                        <Search className="w-3 h-3" />
                      )}
                      Browse shared pages &amp; databases
                    </button>
                  </div>
                  <input
                    type="text"
                    value={draft.notionTargetId}
                    onChange={(e) =>
                      setDraft({
                        ...draft,
                        notionTargetId: e.target.value,
                        notionTargetTitle: undefined,
                        notionTargetType: undefined,
                      })
                    }
                    placeholder="https://www.notion.so/... or 32-character ID"
                    className="w-full px-3 py-1.5 rounded-lg border outline-none"
                    style={INPUT_STYLE}
                  />
                  {draft.notionTargetTitle && (
                    <div className="text-[11.5px]" style={{ color: "var(--accent)" }}>
                      Selected {draft.notionTargetType === "database" ? "Database" : "Parent Page"}:{" "}
                      <strong>{draft.notionTargetTitle}</strong>
                    </div>
                  )}

                  {showNotionBrowser && (
                    <div
                      className="p-2.5 rounded-lg border space-y-2"
                      style={{
                        backgroundColor: "var(--bg-surface)",
                        borderColor: "var(--border-hairline)",
                      }}
                    >
                      <div className="flex gap-1.5">
                        <input
                          type="text"
                          value={notionQuery}
                          onChange={(e) => setNotionQuery(e.target.value)}
                          onKeyDown={(e) => {
                            if (e.key === "Enter") {
                              e.preventDefault();
                              void handleBrowseNotion();
                            }
                          }}
                          placeholder="Filter pages/databases..."
                          className="flex-1 px-2.5 py-1 rounded-md border text-[12px] outline-none"
                          style={INPUT_STYLE}
                        />
                        <button
                          type="button"
                          onClick={() => void handleBrowseNotion()}
                          className="px-2.5 py-1 rounded-md border text-[12px] cursor-pointer"
                          style={INPUT_STYLE}
                        >
                          Search
                        </button>
                      </div>

                      {searchingNotion ? (
                        <div className="text-[12px] py-2" style={{ color: "var(--ink-muted)" }}>
                          Loading shared Notion targets...
                        </div>
                      ) : notionResults.length === 0 ? (
                        <div className="text-[12px] py-2" style={{ color: "var(--ink-muted)" }}>
                          No shared pages or databases found. Make sure the integration was added via
                          ··· → Connections in Notion.
                        </div>
                      ) : (
                        <div className="max-h-40 overflow-y-auto space-y-1">
                          {notionResults.map((item) => (
                            <button
                              key={item.id}
                              type="button"
                              onClick={() => {
                                setDraft((prev) =>
                                  prev
                                    ? {
                                        ...prev,
                                        notionTargetId: item.id,
                                        notionTargetType: item.targetType,
                                        notionTargetTitle: item.title,
                                        name:
                                          prev.name === "Notion Meeting Notes" || !prev.name.trim()
                                            ? item.title
                                            : prev.name,
                                      }
                                    : prev
                                );
                                setShowNotionBrowser(false);
                              }}
                              className="w-full text-left px-2.5 py-1.5 rounded-md border flex items-center justify-between gap-2 text-[12px] cursor-pointer hover:opacity-90"
                              style={{
                                borderColor: "var(--border-hairline)",
                                backgroundColor: "var(--bg-canvas)",
                              }}
                            >
                              <span className="truncate font-medium">{item.title}</span>
                              <span
                                className="px-1.5 py-0.5 rounded text-[10.5px] shrink-0"
                                style={{
                                  backgroundColor: "var(--bg-sidebar)",
                                  color: "var(--ink-secondary)",
                                }}
                              >
                                {item.targetType === "database" ? "Database" : "Page"}
                              </span>
                            </button>
                          ))}
                        </div>
                      )}
                    </div>
                  )}
                </div>
              </>
            ) : (
              <>
                <label className="block space-y-1 text-[12.5px]">
                  <span style={{ color: "var(--ink-secondary)" }}>Webhook Endpoint URL</span>
                  <input
                    type="url"
                    value={draft.webhookUrl}
                    onChange={(e) => setDraft({ ...draft, webhookUrl: e.target.value })}
                    placeholder="https://... or http://localhost:5678/webhook/..."
                    className="w-full px-3 py-1.5 rounded-lg border outline-none"
                    style={INPUT_STYLE}
                  />
                </label>

                <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                  <label className="block space-y-1 text-[12.5px]">
                    <span style={{ color: "var(--ink-secondary)" }}>Payload Format</span>
                    <select
                      value={draft.webhookFormat}
                      onChange={(e) =>
                        setDraft({
                          ...draft,
                          webhookFormat: e.target.value as DraftTargetForm["webhookFormat"],
                        })
                      }
                      className="w-full px-3 py-1.5 rounded-lg border outline-none"
                      style={INPUT_STYLE}
                    >
                      <option value="json">Structured JSON (n8n / Zapier / Make / API)</option>
                      <option value="slack">Slack Incoming Webhook</option>
                      <option value="discord">Discord Webhook</option>
                    </select>
                  </label>

                  <label className="block space-y-1 text-[12.5px]">
                    <span style={{ color: "var(--ink-secondary)" }}>Authentication</span>
                    <select
                      value={draft.webhookAuthType}
                      onChange={(e) =>
                        setDraft({
                          ...draft,
                          webhookAuthType: e.target.value as DraftTargetForm["webhookAuthType"],
                        })
                      }
                      className="w-full px-3 py-1.5 rounded-lg border outline-none"
                      style={INPUT_STYLE}
                    >
                      <option value="none">None</option>
                      <option value="bearer">Bearer Token (Authorization header)</option>
                      <option value="header">Custom Header</option>
                    </select>
                  </label>
                </div>

                {draft.webhookAuthType !== "none" && (
                  <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                    {draft.webhookAuthType === "header" && (
                      <label className="block space-y-1 text-[12.5px]">
                        <span style={{ color: "var(--ink-secondary)" }}>Header Name</span>
                        <input
                          type="text"
                          value={draft.webhookAuthHeaderName}
                          onChange={(e) =>
                            setDraft({ ...draft, webhookAuthHeaderName: e.target.value })
                          }
                          placeholder="X-Webhook-Secret"
                          className="w-full px-3 py-1.5 rounded-lg border outline-none"
                          style={INPUT_STYLE}
                        />
                      </label>
                    )}
                    <label
                      className={`block space-y-1 text-[12.5px] ${
                        draft.webhookAuthType === "bearer" ? "sm:col-span-2" : ""
                      }`}
                    >
                      <span style={{ color: "var(--ink-secondary)" }}>
                        Secret / Token (stored in OS Keychain)
                      </span>
                      <input
                        type="password"
                        value={draft.secret}
                        onChange={(e) => setDraft({ ...draft, secret: e.target.value })}
                        placeholder={
                          draft.hasExistingSecret
                            ? "Saved in keychain — leave blank to keep existing"
                            : "Enter secret token"
                        }
                        className="w-full px-3 py-1.5 rounded-lg border outline-none"
                        style={INPUT_STYLE}
                      />
                    </label>
                  </div>
                )}
              </>
            )}

            <label className="block space-y-1 text-[12.5px]">
              <span style={{ color: "var(--ink-secondary)" }}>
                Tag Filter (optional, comma-separated — leave blank to sync all meetings)
              </span>
              <input
                type="text"
                value={draft.filterTagsText}
                onChange={(e) => setDraft({ ...draft, filterTagsText: e.target.value })}
                placeholder="engineering, 1on1, client"
                className="w-full px-3 py-1.5 rounded-lg border outline-none"
                style={INPUT_STYLE}
              />
            </label>

            <div className="flex flex-wrap items-center gap-5 text-[12.5px]">
              <label className="inline-flex items-center gap-2 cursor-pointer">
                <input
                  type="checkbox"
                  checked={draft.enabled}
                  onChange={(e) => setDraft({ ...draft, enabled: e.target.checked })}
                />
                <span>Enabled</span>
              </label>
              <label className="inline-flex items-center gap-2 cursor-pointer">
                <input
                  type="checkbox"
                  checked={draft.autoSync}
                  onChange={(e) => setDraft({ ...draft, autoSync: e.target.checked })}
                />
                <span>Auto-sync when notes update</span>
              </label>
              {draft.enabled && (
                <label className="inline-flex items-center gap-2 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={draft.syncExistingAfterSave}
                    onChange={(e) =>
                      setDraft({ ...draft, syncExistingAfterSave: e.target.checked })
                    }
                  />
                  <span>Sync existing completed meetings after saving</span>
                </label>
              )}
            </div>

            {formError && (
              <div
                className="flex items-start gap-1.5 text-[12px]"
                style={{ color: "var(--recording)" }}
              >
                <AlertCircle className="w-4 h-4 shrink-0 mt-0.5" />
                <span>{formError}</span>
              </div>
            )}

            {testResult && (
              <div
                className="flex items-start gap-1.5 text-[12px]"
                style={{ color: "var(--accent)" }}
              >
                <CheckCircle2 className="w-4 h-4 shrink-0 mt-0.5" />
                <span>{testResult.message}</span>
              </div>
            )}

            <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
              <button
                type="button"
                onClick={() => void handleTestDraft()}
                disabled={testingDraft}
                className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg border text-[12.5px] cursor-pointer"
                style={INPUT_STYLE}
              >
                {testingDraft ? (
                  <Loader2 className="w-3.5 h-3.5 animate-spin" />
                ) : (
                  <Link2 className="w-3.5 h-3.5" />
                )}
                Test connection
              </button>

              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={() => setDraft(null)}
                  className="px-3 py-1.5 rounded-lg border text-[12.5px] cursor-pointer"
                  style={{
                    borderColor: "var(--border-strong)",
                    color: "var(--ink-secondary)",
                  }}
                >
                  Cancel
                </button>
                <button
                  type="button"
                  onClick={() => void handleSaveDraft()}
                  disabled={savingTarget}
                  className="px-3.5 py-1.5 rounded-lg text-[12.5px] font-medium cursor-pointer"
                  style={{
                    backgroundColor: "var(--accent)",
                    color: "var(--accent-ink)",
                  }}
                >
                  {savingTarget ? "Saving..." : "Save destination"}
                </button>
              </div>
            </div>
          </div>
        )}
      </div>

      <hr style={{ borderColor: "var(--border-hairline)" }} />

      {/* Local Obsidian Vault Auto-Sync */}
      <div className="space-y-2 text-[13px]">
        <h3 className="text-[14px] font-semibold m-0">Local Folder Sync (Obsidian / Markdown)</h3>
        <p className="text-[12px] m-0" style={{ color: "var(--ink-secondary)" }}>
          Writes a Markdown file with frontmatter and transcript into a local folder whenever a
          meeting changes.
        </p>
        <div className="flex gap-2 pt-1">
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

      {/* Privacy Notice */}
      <div
        className="flex items-start gap-2.5 p-3 rounded-xl border text-[12px]"
        style={{
          backgroundColor: "var(--bg-surface)",
          borderColor: "var(--border-hairline)",
          color: "var(--ink-secondary)",
        }}
      >
        <Lock className="w-4 h-4 shrink-0 mt-0.5" style={{ color: "var(--accent)" }} />
        <div>
          External destinations sync <strong>Enhanced Notes and metadata only</strong> — raw
          transcripts and rough notes never leave your device. Global Strict Local-Only Mode and
          per-meeting Local-Only locks block cloud destinations while still permitting loopback
          webhooks (such as local n8n).
        </div>
      </div>
    </section>
  );
};
