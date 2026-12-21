import React, { useEffect, useRef, useState } from "react";
import {
  AlertCircle,
  CheckCircle2,
  CloudUpload,
  ExternalLink,
  Globe,
  Loader2,
  RefreshCw,
  Settings,
  Webhook,
} from "lucide-react";
import type { MeetingDetail, MeetingSyncState, SyncTarget } from "../../types";
import { api } from "../../lib";

interface SyncPopoverProps {
  meeting: MeetingDetail;
  syncTargets: SyncTarget[];
  syncStates: MeetingSyncState[];
  isSyncing: boolean;
  onSyncNow: (targetId?: string) => Promise<void>;
  onOpenSyncSettings: () => void;
}

function formatSyncTime(iso: string | null): string | null {
  if (!iso) return null;
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return null;
  return d.toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });
}

function targetMatchesMeetingTags(filterTags: string[], meetingTags: string[]): boolean {
  if (filterTags.length === 0) return true;
  const normalizedMeeting = new Set(meetingTags.map((t) => t.trim().toLowerCase()));
  return filterTags.some((t) => normalizedMeeting.has(t.trim().toLowerCase()));
}

function resolveStatusLabel(status: string | undefined): {
  label: string;
  color: string;
  bg: string;
} {
  switch (status) {
    case "synced":
      return { label: "Synced", color: "var(--accent)", bg: "var(--accent-subtle)" };
    case "syncing":
      return { label: "Syncing...", color: "var(--accent)", bg: "var(--accent-subtle)" };
    case "pending":
      return { label: "Pending", color: "var(--ink-secondary)", bg: "var(--bg-sidebar)" };
    case "error":
      return { label: "Failed", color: "var(--recording)", bg: "var(--recording-subtle)" };
    case "skipped_local":
      return { label: "Local-only", color: "var(--ink-muted)", bg: "var(--bg-sidebar)" };
    default:
      return { label: "Not synced", color: "var(--ink-muted)", bg: "var(--bg-sidebar)" };
  }
}

export const SyncPopover: React.FC<SyncPopoverProps> = ({
  meeting,
  syncTargets,
  syncStates,
  isSyncing,
  onSyncNow,
  onOpenSyncSettings,
}) => {
  const [open, setOpen] = useState(false);
  const containerRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (e: MouseEvent) => {
      if (containerRef.current && !containerRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOpen(false);
    };
    document.addEventListener("mousedown", onPointerDown);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("mousedown", onPointerDown);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, [open]);

  const stateByTarget = new Map(syncStates.map((s) => [s.targetId, s]));
  const enabledTargets = syncTargets.filter((t) => t.enabled);
  const anySyncing = isSyncing || syncStates.some((s) => s.status === "syncing");
  const anyError = enabledTargets.some((t) => stateByTarget.get(t.id)?.status === "error");
  const anySynced = enabledTargets.some((t) => stateByTarget.get(t.id)?.status === "synced");

  const buttonTitle =
    enabledTargets.length === 0
      ? "Sync meeting notes (configure destinations)"
      : anySyncing
      ? "Syncing meeting notes..."
      : anyError
      ? "Sync issue — click for details"
      : anySynced
      ? "Synced — click to view or re-sync"
      : "Sync to Notion or Webhook";

  const canSyncContent = meeting.enhancedNotes.trim().length > 0;

  return (
    <div ref={containerRef} className="relative shrink-0">
      <button
        type="button"
        onClick={() => setOpen((v) => !v)}
        title={buttonTitle}
        aria-label="Sync meeting notes"
        aria-expanded={open}
        className="relative inline-flex items-center gap-1.5 px-2 py-1.5 rounded-lg border text-[12.5px] cursor-pointer shrink-0 transition-colors"
        style={{
          borderColor: anyError
            ? "var(--recording)"
            : open
            ? "var(--accent)"
            : "var(--border-hairline)",
          backgroundColor: open ? "var(--bg-surface)" : "transparent",
          color: anyError
            ? "var(--recording)"
            : anySynced
            ? "var(--accent)"
            : "var(--ink-secondary)",
        }}
      >
        {anySyncing ? (
          <Loader2 className="w-4 h-4 animate-spin shrink-0" />
        ) : anyError ? (
          <AlertCircle className="w-4 h-4 shrink-0" />
        ) : anySynced ? (
          <CheckCircle2 className="w-4 h-4 shrink-0" />
        ) : (
          <CloudUpload className="w-4 h-4 shrink-0" />
        )}
        <span className="hidden @[860px]/workspace:inline">Sync</span>
      </button>

      {open && (
        <div
          className="absolute right-0 mt-2 w-80 max-w-[90vw] rounded-xl border p-3 z-40 space-y-2.5"
          style={{
            backgroundColor: "var(--bg-canvas)",
            borderColor: "var(--border-strong)",
            boxShadow: "var(--shadow-modal)",
          }}
        >
          <div className="flex items-center justify-between">
            <span className="text-[13px] font-semibold">Sync Destinations</span>
            <button
              type="button"
              onClick={() => {
                setOpen(false);
                onOpenSyncSettings();
              }}
              className="inline-flex items-center gap-1 text-[11.5px] cursor-pointer"
              style={{ color: "var(--ink-secondary)" }}
            >
              <Settings className="w-3 h-3" />
              Manage
            </button>
          </div>

          {!canSyncContent ? (
            <div
              className="px-2.5 py-2 rounded-lg text-[11.5px]"
              style={{
                backgroundColor: "var(--bg-sidebar)",
                color: "var(--ink-secondary)",
              }}
            >
              {meeting.status === "recording"
                ? "Auto-sync runs as live notes are generated, and again when recording finishes."
                : "Generate Enhanced Notes first to enable syncing."}
            </div>
          ) : (
            meeting.status === "recording" && (
              <div
                className="px-2.5 py-2 rounded-lg text-[11.5px]"
                style={{
                  backgroundColor: "var(--bg-sidebar)",
                  color: "var(--ink-secondary)",
                }}
              >
                Recording in progress — live notes sync automatically as they update to
                destinations with Auto-sync on. You can also sync manually now.
              </div>
            )
          )}

          {syncTargets.length === 0 ? (
            <div className="py-2 space-y-2.5 text-[12px]" style={{ color: "var(--ink-secondary)" }}>
              <p className="m-0">
                Connect Notion or a Webhook (n8n, Zapier, Slack, Discord) to automatically sync
                enhanced meeting notes.
              </p>
              <button
                type="button"
                onClick={() => {
                  setOpen(false);
                  onOpenSyncSettings();
                }}
                className="w-full py-1.5 px-3 rounded-lg text-[12.5px] font-medium cursor-pointer"
                style={{
                  backgroundColor: "var(--accent)",
                  color: "var(--accent-ink)",
                }}
              >
                Configure in Settings
              </button>
            </div>
          ) : (
            <div className="space-y-2 max-h-64 overflow-y-auto">
              {syncTargets.map((target) => {
                const state = stateByTarget.get(target.id);
                const pill = resolveStatusLabel(state?.status);
                const timeStr = formatSyncTime(state?.lastSyncedAt ?? null);
                const tagMatched = targetMatchesMeetingTags(target.filterTags, meeting.tags);
                const targetSyncing = isSyncing || state?.status === "syncing";

                return (
                  <div
                    key={target.id}
                    className="p-2.5 rounded-lg border space-y-1.5"
                    style={{
                      backgroundColor: "var(--bg-surface)",
                      borderColor: "var(--border-hairline)",
                      opacity: target.enabled ? 1 : 0.65,
                    }}
                  >
                    <div className="flex items-center justify-between gap-2">
                      <div className="flex items-center gap-1.5 min-w-0">
                        {target.kind === "notion" ? (
                          <Globe className="w-3.5 h-3.5 shrink-0" />
                        ) : (
                          <Webhook className="w-3.5 h-3.5 shrink-0" />
                        )}
                        <span className="text-[12.5px] font-medium truncate">{target.name}</span>
                      </div>
                      <span
                        className="px-1.5 py-0.5 rounded text-[10.5px] font-medium shrink-0"
                        style={{
                          backgroundColor: pill.bg,
                          color: pill.color,
                        }}
                      >
                        {target.enabled ? pill.label : "Disabled"}
                      </span>
                    </div>

                    {!tagMatched && target.enabled && (
                      <div className="text-[11px]" style={{ color: "var(--ink-muted)" }}>
                        Tag filter ({target.filterTags.map((t) => `#${t}`).join(", ")}) doesn&apos;t
                        match this meeting.
                      </div>
                    )}

                    {state?.lastError && (
                      <div
                        className="text-[11px] break-words"
                        style={{
                          color:
                            state.status === "skipped_local"
                              ? "var(--ink-secondary)"
                              : "var(--recording)",
                        }}
                      >
                        {state.lastError}
                      </div>
                    )}

                    <div className="flex items-center justify-between gap-2 pt-0.5">
                      <span className="text-[11px]" style={{ color: "var(--ink-muted)" }}>
                        {timeStr ? `Last synced ${timeStr}` : target.autoSync ? "Auto-sync on" : "Manual sync"}
                      </span>
                      <div className="flex items-center gap-1.5">
                        {state?.remoteUrl && (
                          <button
                            type="button"
                            onClick={() => void api.openExternalUrl(state.remoteUrl!)}
                            className="inline-flex items-center gap-1 px-2 py-1 rounded border text-[11px] cursor-pointer"
                            style={{
                              borderColor: "var(--border-hairline)",
                              color: "var(--ink-secondary)",
                            }}
                          >
                            <ExternalLink className="w-3 h-3" />
                            Open
                          </button>
                        )}
                        {target.enabled && (
                          <button
                            type="button"
                            disabled={!canSyncContent || targetSyncing}
                            onClick={() => void onSyncNow(target.id)}
                            className="inline-flex items-center gap-1 px-2 py-1 rounded border text-[11px] cursor-pointer disabled:opacity-50"
                            style={{
                              borderColor: "var(--border-hairline)",
                              color: "var(--ink-primary)",
                            }}
                          >
                            <RefreshCw
                              className={`w-3 h-3 ${targetSyncing ? "animate-spin" : ""}`}
                            />
                            {state?.status === "error" ? "Retry" : "Sync"}
                          </button>
                        )}
                      </div>
                    </div>
                  </div>
                );
              })}
            </div>
          )}

          {enabledTargets.length > 0 && (
            <div
              className="pt-2 border-t flex items-center justify-end"
              style={{ borderColor: "var(--border-hairline)" }}
            >
              <button
                type="button"
                disabled={!canSyncContent || anySyncing}
                onClick={() => void onSyncNow()}
                className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-[12px] font-medium cursor-pointer disabled:opacity-50"
                style={{
                  backgroundColor: "var(--accent)",
                  color: "var(--accent-ink)",
                }}
              >
                <RefreshCw className={`w-3.5 h-3.5 ${anySyncing ? "animate-spin" : ""}`} />
                Sync all matching
              </button>
            </div>
          )}
        </div>
      )}
    </div>
  );
};
