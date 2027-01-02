import React from "react";
import {
  Check,
  Copy,
  Lock,
  Mail,
  PanelLeftOpen,
  PanelRightOpen,
  Sparkles,
  Square,
  Unlock,
} from "lucide-react";
import type {
  MeetingDetail,
  MeetingPatch,
  MeetingSyncState,
  SyncTarget,
  Template,
  TranscriptExportFormat,
} from "../../types";
import type { WorkspaceViewMode } from "./useWorkspaceDrafts";
import { ExportMenu } from "./ExportMenu";
import { SyncPopover } from "./SyncPopover";

const VIEW_MODES: ReadonlyArray<{ id: WorkspaceViewMode; label: string }> = [
  { id: "enhanced", label: "Enhanced" },
  { id: "manual", label: "My notes" },
  { id: "split", label: "Split" },
];

function LocalOnlyToggleButton({
  localOnly,
  onToggle,
}: {
  localOnly: boolean;
  onToggle: () => void;
}) {
  const pillStyle = localOnly
    ? {
        backgroundColor: "var(--accent-subtle)",
        borderColor: "var(--accent)",
        color: "var(--accent)",
      }
    : {
        backgroundColor: "transparent",
        borderColor: "var(--border-hairline)",
        color: "var(--ink-secondary)",
      };
  const label = localOnly ? "Local only" : "Hybrid allowed";
  const title = localOnly
    ? "This meeting is locked to local models only"
    : "Click to lock this meeting to local-only processing";

  return (
    <button
      type="button"
      onClick={onToggle}
      title={title}
      aria-label={label}
      className="inline-flex items-center gap-1.5 px-2 @[820px]/workspace:px-2.5 py-1 rounded-full text-[12px] border cursor-pointer transition-colors whitespace-nowrap shrink-0"
      style={pillStyle}
    >
      {localOnly ? (
        <Lock className="w-3 h-3 shrink-0" />
      ) : (
        <Unlock className="w-3 h-3 shrink-0" />
      )}
      <span className="hidden @[820px]/workspace:inline">{label}</span>
    </button>
  );
}

function LiveAutoNotesButton({
  enabled,
  intervalSecs,
  statusText,
  errorText,
  onToggle,
}: {
  enabled: boolean;
  intervalSecs: number;
  statusText: string | null;
  errorText: string | null;
  onToggle: () => void;
}) {
  const defaultLabel = enabled ? `Auto-notes (${intervalSecs}s)` : "Auto-notes off";
  const label = statusText ?? defaultLabel;
  const pillStyle = errorText
    ? {
        backgroundColor: "var(--recording-subtle)",
        borderColor: "var(--recording)",
        color: "var(--recording)",
      }
    : enabled
    ? {
        backgroundColor: "var(--accent-subtle)",
        borderColor: "var(--accent)",
        color: "var(--accent)",
      }
    : {
        backgroundColor: "transparent",
        borderColor: "var(--border-hairline)",
        color: "var(--ink-secondary)",
      };

  return (
    <button
      type="button"
      onClick={onToggle}
      title={
        errorText
          ? `${errorText} (click to toggle auto-notes)`
          : "Toggle near-realtime automatic note updates while recording"
      }
      className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-full text-[12px] border cursor-pointer transition-colors whitespace-nowrap shrink-0 max-w-[190px]"
      style={pillStyle}
    >
      <Sparkles className="w-3 h-3 shrink-0" />
      <span className="truncate">{label}</span>
    </button>
  );
}

function WorkspaceModeControls({
  meeting,
  viewMode,
  isSidebarOpen,
  liveNotesEnabled,
  liveNotesIntervalSecs,
  liveNotesStatusText,
  liveNotesErrorText,
  onOpenSidebar,
  onChangeViewMode,
  onToggleLocalOnly,
  onToggleLiveNotes,
}: {
  meeting: MeetingDetail;
  viewMode: WorkspaceViewMode;
  isSidebarOpen: boolean;
  liveNotesEnabled: boolean;
  liveNotesIntervalSecs: number;
  liveNotesStatusText: string | null;
  liveNotesErrorText: string | null;
  onOpenSidebar: () => void;
  onChangeViewMode: (mode: WorkspaceViewMode) => void;
  onToggleLocalOnly: () => void;
  onToggleLiveNotes: () => void;
}) {
  return (
    <div className="flex flex-wrap items-center gap-2 min-w-0">
      {!isSidebarOpen && (
        <button
          type="button"
          onClick={onOpenSidebar}
          title="Open sidebar"
          aria-label="Open sidebar"
          className="p-1.5 rounded-lg border cursor-pointer shrink-0"
          style={{
            borderColor: "var(--border-hairline)",
            color: "var(--ink-secondary)",
          }}
        >
          <PanelLeftOpen className="w-4 h-4" />
        </button>
      )}

      <div
        className="inline-flex items-center p-0.5 rounded-lg border shrink-0"
        style={{
          backgroundColor: "var(--bg-sidebar)",
          borderColor: "var(--border-hairline)",
        }}
      >
        {VIEW_MODES.map((m) => (
          <button
            key={m.id}
            type="button"
            onClick={() => onChangeViewMode(m.id)}
            className="px-2.5 @[640px]/workspace:px-3 py-1 rounded-md text-[13px] font-medium cursor-pointer transition-colors whitespace-nowrap shrink-0"
            style={{
              backgroundColor: viewMode === m.id ? "var(--bg-surface)" : "transparent",
              color: viewMode === m.id ? "var(--ink-primary)" : "var(--ink-secondary)",
            }}
          >
            {m.label}
          </button>
        ))}
      </div>

      <LocalOnlyToggleButton localOnly={meeting.localOnly} onToggle={onToggleLocalOnly} />

      {meeting.status === "recording" && (
        <LiveAutoNotesButton
          enabled={liveNotesEnabled}
          intervalSecs={liveNotesIntervalSecs}
          statusText={liveNotesStatusText}
          errorText={liveNotesErrorText}
          onToggle={onToggleLiveNotes}
        />
      )}
    </div>
  );
}

function WorkspaceActionControls({
  meeting,
  templates,
  isEnhancing,
  copied,
  isDrawerOpen,
  syncTargets,
  syncStates,
  isSyncing,
  onSelectTemplate,
  onEnhance,
  onCancelEnhance,
  onCopy,
  onExportMarkdown,
  onExportHtml,
  onExportTranscript,
  onPrintMeeting,
  onSyncNow,
  onOpenSyncSettings,
  onOpenDrawer,
  onEmailSummary,
}: {
  meeting: MeetingDetail;
  templates: Template[];
  isEnhancing: boolean;
  copied: boolean;
  isDrawerOpen: boolean;
  syncTargets: SyncTarget[];
  syncStates: MeetingSyncState[];
  isSyncing: boolean;
  onSelectTemplate: (templateId: string) => void;
  onEnhance: () => void;
  onCancelEnhance: () => void;
  onCopy: () => void;
  onExportMarkdown: () => void;
  onExportHtml: () => void;
  onExportTranscript?: (format: TranscriptExportFormat) => void;
  onPrintMeeting: () => void;
  onSyncNow: (targetId?: string) => Promise<void>;
  onOpenSyncSettings: () => void;
  onOpenDrawer: () => void;
  onEmailSummary?: () => void;
}) {
  return (
    <div className="flex flex-wrap @[520px]/workspace:flex-nowrap items-center gap-2 min-w-0 max-w-full">
      <select
        value={meeting.templateId}
        onChange={(e) => onSelectTemplate(e.target.value)}
        aria-label="Note template"
        className="min-w-0 max-w-[165px] @[820px]/workspace:max-w-[210px] truncate px-2.5 py-1.5 rounded-lg border text-[13px] cursor-pointer outline-none"
        style={{
          backgroundColor: "var(--bg-surface)",
          borderColor: "var(--border-hairline)",
        }}
      >
        {templates.map((t) => (
          <option key={t.id} value={t.id}>
            {t.name}
          </option>
        ))}
      </select>

      {isEnhancing ? (
        <button
          type="button"
          onClick={onCancelEnhance}
          className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-[13px] font-medium cursor-pointer border transition-opacity hover:opacity-90 whitespace-nowrap shrink-0"
          style={{
            backgroundColor: "var(--recording-subtle)",
            borderColor: "var(--recording)",
            color: "var(--recording)",
          }}
        >
          <Square className="w-3 h-3 fill-current shrink-0" />
          Stop generating
        </button>
      ) : (
        <button
          type="button"
          onClick={onEnhance}
          className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-[13px] font-medium cursor-pointer transition-opacity hover:opacity-90 whitespace-nowrap shrink-0"
          style={{
            backgroundColor: "var(--accent)",
            color: "var(--accent-ink)",
          }}
        >
          <Sparkles className="w-3.5 h-3.5 shrink-0" />
          Enhance notes
        </button>
      )}

      <button
        type="button"
        onClick={onCopy}
        title="Copy Markdown"
        className="p-1.5 rounded-lg border cursor-pointer shrink-0"
        style={{
          borderColor: "var(--border-hairline)",
          color: "var(--ink-secondary)",
        }}
      >
        {copied ? <Check className="w-4 h-4" /> : <Copy className="w-4 h-4" />}
      </button>

      {onEmailSummary && (
        <button
          type="button"
          onClick={onEmailSummary}
          disabled={!meeting.enhancedNotes.trim()}
          title={
            meeting.enhancedNotes.trim()
              ? "Email the summary to the meeting attendees"
              : "Enhance the notes first, then email the summary"
          }
          aria-label="Email summary"
          className="inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg border text-[13px] cursor-pointer whitespace-nowrap shrink-0 disabled:opacity-40 disabled:cursor-not-allowed"
          style={{
            borderColor: "var(--border-hairline)",
            color: "var(--ink-primary)",
          }}
        >
          <Mail className="w-4 h-4 shrink-0" aria-hidden="true" />
          <span className="hidden @[560px]/workspace:inline">Email summary</span>
        </button>
      )}

      <ExportMenu
        onExportMarkdown={onExportMarkdown}
        onExportHtml={onExportHtml}
        onExportTranscript={onExportTranscript}
        hasTranscript={meeting.segments.length > 0}
        onPrintMeeting={onPrintMeeting}
      />

      <SyncPopover
        meeting={meeting}
        syncTargets={syncTargets}
        syncStates={syncStates}
        isSyncing={isSyncing}
        onSyncNow={onSyncNow}
        onOpenSyncSettings={onOpenSyncSettings}
      />

      {!isDrawerOpen && (
        <button
          type="button"
          onClick={onOpenDrawer}
          title="Open transcript & Ask AI"
          className="inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg border text-[13px] cursor-pointer whitespace-nowrap shrink-0"
          style={{
            borderColor: "var(--border-hairline)",
            color: "var(--ink-primary)",
          }}
        >
          <PanelRightOpen className="w-4 h-4 shrink-0" />
          <span className="hidden @[560px]/workspace:inline">Transcript</span>
        </button>
      )}
    </div>
  );
}

interface WorkspaceToolbarProps {
  meeting: MeetingDetail;
  templates: Template[];
  viewMode: WorkspaceViewMode;
  isSidebarOpen: boolean;
  isDrawerOpen: boolean;
  isEnhancing: boolean;
  copied: boolean;
  liveNotesEnabled: boolean;
  liveNotesIntervalSecs: number;
  liveNotesStatusText: string | null;
  liveNotesErrorText: string | null;
  syncTargets: SyncTarget[];
  syncStates: MeetingSyncState[];
  isSyncing: boolean;
  onOpenSidebar: () => void;
  onOpenDrawer: () => void;
  onChangeViewMode: (mode: WorkspaceViewMode) => void;
  onUpdateMeeting: (meetingId: string, patch: MeetingPatch) => Promise<void>;
  onEnhanceNotes: (templateId: string) => Promise<void>;
  onCancelEnhance: () => void;
  onToggleLiveNotes: () => Promise<void>;
  onCopy: () => Promise<void>;
  onExportMarkdown: () => Promise<void>;
  onExportHtml: () => Promise<void>;
  onExportTranscript?: (format: TranscriptExportFormat) => Promise<void>;
  onPrintMeeting: () => void;
  onSyncNow: (targetId?: string) => Promise<void>;
  onOpenSyncSettings: () => void;
  onEmailSummary?: () => void;
}

export const WorkspaceToolbar: React.FC<WorkspaceToolbarProps> = ({
  meeting,
  templates,
  viewMode,
  isSidebarOpen,
  isDrawerOpen,
  isEnhancing,
  copied,
  liveNotesEnabled,
  liveNotesIntervalSecs,
  liveNotesStatusText,
  liveNotesErrorText,
  syncTargets,
  syncStates,
  isSyncing,
  onOpenSidebar,
  onOpenDrawer,
  onChangeViewMode,
  onUpdateMeeting,
  onEnhanceNotes,
  onCancelEnhance,
  onToggleLiveNotes,
  onCopy,
  onExportMarkdown,
  onExportHtml,
  onExportTranscript,
  onPrintMeeting,
  onSyncNow,
  onOpenSyncSettings,
  onEmailSummary,
}) => {
  return (
    <header
      className="px-4 @[780px]/workspace:px-6 py-2.5 border-b flex flex-wrap items-center justify-between gap-x-3 gap-y-2 shrink-0"
      style={{ borderColor: "var(--border-hairline)" }}
    >
      <WorkspaceModeControls
        meeting={meeting}
        viewMode={viewMode}
        isSidebarOpen={isSidebarOpen}
        liveNotesEnabled={liveNotesEnabled}
        liveNotesIntervalSecs={liveNotesIntervalSecs}
        liveNotesStatusText={liveNotesStatusText}
        liveNotesErrorText={liveNotesErrorText}
        onOpenSidebar={onOpenSidebar}
        onChangeViewMode={onChangeViewMode}
        onToggleLocalOnly={() => void onUpdateMeeting(meeting.id, { localOnly: !meeting.localOnly })}
        onToggleLiveNotes={() => void onToggleLiveNotes()}
      />

      <WorkspaceActionControls
        meeting={meeting}
        templates={templates}
        isEnhancing={isEnhancing}
        copied={copied}
        isDrawerOpen={isDrawerOpen}
        syncTargets={syncTargets}
        syncStates={syncStates}
        isSyncing={isSyncing}
        onSelectTemplate={(templateId) => void onUpdateMeeting(meeting.id, { templateId })}
        onEnhance={() => {
          onChangeViewMode("enhanced");
          void onEnhanceNotes(meeting.templateId);
        }}
        onCancelEnhance={onCancelEnhance}
        onCopy={() => void onCopy()}
        onExportMarkdown={() => void onExportMarkdown()}
        onExportHtml={() => void onExportHtml()}
        onExportTranscript={
          onExportTranscript ? (format) => void onExportTranscript(format) : undefined
        }
        onPrintMeeting={onPrintMeeting}
        onSyncNow={onSyncNow}
        onOpenSyncSettings={onOpenSyncSettings}
        onOpenDrawer={onOpenDrawer}
        onEmailSummary={onEmailSummary}
      />
    </header>
  );
};
