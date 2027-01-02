import React, { useMemo, useState } from "react";
import {
  CalendarClock,
  CheckSquare,
  Command,
  Cpu,
  FileAudio,
  Keyboard,
  ListChecks,
  Lock,
  PanelLeftClose,
  Pin,
  Plus,
  Search,
  Settings,
  Sparkles,
  Trash2,
  X,
} from "lucide-react";
import type { CalendarEvent, Folder, MeetingSummary, SemanticHit, Template } from "../types";
import type { AudioImportQueueItem } from "../useAudioImportQueue";
import { SidebarBulkBar } from "./SidebarBulkBar";
import { SidebarFolders } from "./SidebarFolders";

interface SidebarProps {
  meetings: MeetingSummary[];
  allTags: string[];
  selectedTag: string | null;
  onSelectTag: (tag: string | null) => void;
  folders?: Folder[];
  templates?: Template[];
  selectedFolderId?: string | null;
  onSelectFolder?: (folderId: string | null) => void;
  onUpsertFolder?: (params: {
    id?: string | null;
    name: string;
    color?: string;
    defaultTemplateId?: string | null;
  }) => Promise<void>;
  onDeleteFolder?: (id: string) => Promise<void>;
  onExportFolder?: (folderId: string) => void;
  onTogglePin?: (meetingId: string, pinned: boolean) => Promise<void>;
  onBulkMoveToFolder?: (ids: string[], folderId: string | null) => Promise<void>;
  onBulkAddTag?: (ids: string[], tag: string) => Promise<void>;
  onBulkExportBundle?: (ids: string[], format: "markdown" | "html") => Promise<void>;
  onRequestBulkDelete?: (ids: string[]) => void;
  upcomingEvents?: CalendarEvent[];
  onPrepCalendarEvent?: (eventId: string) => Promise<void>;
  activeMeetingId: string | null;
  recordingMeetingId: string | null;
  searchQuery: string;
  isOpen: boolean;
  onClose: () => void;
  onSearchChange: (q: string) => void;
  onSelectMeeting: (id: string) => void;
  onNewMeeting: () => void;
  onImportAudio: () => void;
  onRequestDeleteMeeting: (meeting: MeetingSummary) => void;
  onOpenModels: () => void;
  onOpenSettings: () => void;
  onOpenShortcuts?: () => void;
  strictLocalOnly: boolean;
  overdueActionCount?: number;
  semanticEnabled?: boolean;
  onSemanticToggle?: (enabled: boolean) => void;
  workspaceMode?: "meetings" | "actions";
  onOpenActionItems?: () => void;
  onOpenCommandPalette?: () => void;
  isSemanticActive?: boolean;
  semanticHits?: Record<string, SemanticHit>;
  onOpenCitation?: (meetingId: string, startMs: number | null) => void;
  importQueue?: AudioImportQueueItem[];
  onCancelImport?: (jobId: string) => void;
  onClearFinishedImports?: () => void;
}

function groupMeetings(items: MeetingSummary[]) {
  const now = new Date();
  const startOfToday = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
  const startOfYesterday = startOfToday - 86_400_000;

  const pinned: MeetingSummary[] = [];
  const today: MeetingSummary[] = [];
  const yesterday: MeetingSummary[] = [];
  const earlier: MeetingSummary[] = [];

  for (const m of items) {
    if (m.isPinned) {
      pinned.push(m);
      continue;
    }
    const t = new Date(m.createdAt).getTime();
    if (t >= startOfToday) today.push(m);
    else if (t >= startOfYesterday) yesterday.push(m);
    else earlier.push(m);
  }

  return [
    { label: "Pinned", items: pinned },
    { label: "Today", items: today },
    { label: "Yesterday", items: yesterday },
    { label: "Earlier", items: earlier },
  ].filter((g) => g.items.length > 0);
}

function formatShortTime(iso: string, isEarlier: boolean): string {
  const d = new Date(iso);
  if (isEarlier) {
    return d.toLocaleDateString(undefined, { month: "short", day: "numeric" });
  }
  return d.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
}

function formatInlineDate(iso: string): string {
  const now = new Date();
  const startOfToday = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
  const startOfYesterday = startOfToday - 86_400_000;
  const d = new Date(iso);
  const t = d.getTime();
  if (t >= startOfToday) return "Today";
  if (t >= startOfYesterday) return "Yesterday";
  return d.toLocaleDateString(undefined, { month: "short", day: "numeric" });
}

function formatCitationTime(ms: number): string {
  const safe = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(safe / 3600);
  const m = Math.floor((safe % 3600) / 60);
  const s = safe % 60;
  const pad = (n: number) => String(n).padStart(2, "0");
  return h > 0 ? `${h}:${pad(m)}:${pad(s)}` : `${pad(m)}:${pad(s)}`;
}

function isMacPlatform(): boolean {
  return typeof navigator !== "undefined" && /Mac|iPhone|iPad|iPod/i.test(navigator.platform || navigator.userAgent);
}

function SidebarHeader({
  strictLocalOnly,
  onImportAudio,
  onNewMeeting,
  onClose,
}: {
  strictLocalOnly: boolean;
  onImportAudio: () => void;
  onNewMeeting: () => void;
  onClose: () => void;
}) {
  return (
    <div className="px-3 xl:px-4 pt-4 pb-3 flex items-center justify-between gap-1.5">
      <div className="flex items-center gap-2 min-w-0">
        <span
          className="w-2.5 h-2.5 rounded-full inline-block shrink-0"
          style={{ backgroundColor: "var(--accent)" }}
        />
        <div className="flex flex-col leading-none min-w-0">
          <span className="font-serif-display text-[19px] font-medium tracking-tight">
            Folio
          </span>
          <span
            className="text-[10px] tracking-wide mt-0.5 truncate"
            style={{ color: "var(--ink-secondary)" }}
          >
            by Za-Labs
          </span>
        </div>
        {strictLocalOnly && (
          <span
            title="Strict Local-Only Mode active"
            className="inline-flex items-center gap-1 text-[11px] px-1.5 py-0.5 rounded-full shrink-0 whitespace-nowrap"
            style={{
              backgroundColor: "var(--accent-subtle)",
              color: "var(--accent)",
            }}
          >
            <Lock className="w-2.5 h-2.5" />
            <span className="hidden xl:inline">Local</span>
          </span>
        )}
      </div>
      <div className="flex items-center gap-0.5 shrink-0">
        <button
          type="button"
          onClick={onImportAudio}
          title="Import audio or video files"
          className="p-1.5 rounded-md transition-colors cursor-pointer"
          style={{ color: "var(--ink-secondary)" }}
          onMouseEnter={(e) => (e.currentTarget.style.backgroundColor = "var(--bg-hover)")}
          onMouseLeave={(e) => (e.currentTarget.style.backgroundColor = "transparent")}
        >
          <FileAudio className="w-4 h-4" />
        </button>
        <button
          type="button"
          onClick={onNewMeeting}
          title="New meeting note"
          className="p-1.5 rounded-md transition-colors cursor-pointer"
          style={{ color: "var(--ink-primary)" }}
          onMouseEnter={(e) => (e.currentTarget.style.backgroundColor = "var(--bg-hover)")}
          onMouseLeave={(e) => (e.currentTarget.style.backgroundColor = "transparent")}
        >
          <Plus className="w-4 h-4" />
        </button>
        <button
          type="button"
          onClick={onClose}
          title="Collapse sidebar"
          aria-label="Collapse sidebar"
          className="p-1.5 rounded-md transition-colors cursor-pointer"
          style={{ color: "var(--ink-secondary)" }}
          onMouseEnter={(e) => (e.currentTarget.style.backgroundColor = "var(--bg-hover)")}
          onMouseLeave={(e) => (e.currentTarget.style.backgroundColor = "transparent")}
        >
          <PanelLeftClose className="w-4 h-4" />
        </button>
      </div>
    </div>
  );
}

function SidebarSearchAndTags({
  searchQuery,
  allTags,
  selectedTag,
  onSearchChange,
  onSelectTag,
  semanticEnabled = false,
  onSemanticToggle,
  onOpenCommandPalette,
}: {
  searchQuery: string;
  allTags: string[];
  selectedTag: string | null;
  onSearchChange: (q: string) => void;
  onSelectTag: (tag: string | null) => void;
  semanticEnabled?: boolean;
  onSemanticToggle?: (enabled: boolean) => void;
  onOpenCommandPalette?: () => void;
}) {
  const mac = isMacPlatform();
  return (
    <div className="px-3 pb-3 space-y-2">
      {onOpenCommandPalette && (
        <button
          type="button"
          onClick={onOpenCommandPalette}
          aria-label="Open command palette"
          className="w-full flex items-center justify-between gap-2 px-2.5 py-1.5 rounded-lg border text-[12.5px] cursor-pointer transition-colors"
          style={{
            backgroundColor: "var(--bg-surface)",
            borderColor: "var(--border-hairline)",
            color: "var(--ink-secondary)",
          }}
        >
          <span className="flex items-center gap-1.5 truncate">
            <Command className="w-3.5 h-3.5 shrink-0" style={{ color: "var(--ink-muted)" }} />
            Quick actions...
          </span>
          <kbd
            className="font-mono-time text-[10.5px] px-1.5 py-0.5 rounded border shrink-0"
            style={{
              backgroundColor: "var(--bg-canvas)",
              borderColor: "var(--border-hairline)",
              color: "var(--ink-muted)",
            }}
          >
            {mac ? "⌘K" : "Ctrl+K"}
          </kbd>
        </button>
      )}
      <div
        className="flex items-center gap-2 px-2.5 py-1.5 rounded-lg border"
        style={{
          backgroundColor: "var(--bg-canvas)",
          borderColor: "var(--border-hairline)",
        }}
      >
        <Search className="w-3.5 h-3.5 shrink-0" style={{ color: "var(--ink-muted)" }} />
        <input
          type="search"
          value={searchQuery}
          onChange={(e) => onSearchChange(e.target.value)}
          placeholder="Search notes & transcripts..."
          className="w-full min-w-0 bg-transparent text-[13px] border-none outline-none placeholder:opacity-60"
        />
        {onSemanticToggle && (
          <button
            type="button"
            onClick={() => onSemanticToggle(!semanticEnabled)}
            aria-pressed={semanticEnabled}
            title={
              semanticEnabled
                ? "Semantic search on: results ranked across all meetings"
                : "Semantic search: rank results by meaning across all meetings"
            }
            className="p-0.5 rounded cursor-pointer shrink-0"
            style={{
              color: semanticEnabled ? "var(--accent)" : "var(--ink-muted)",
              backgroundColor: semanticEnabled ? "var(--bg-active)" : "transparent",
            }}
          >
            <Sparkles className="w-3.5 h-3.5" />
          </button>
        )}
      </div>
      {allTags.length > 0 && (
        <div className="flex flex-wrap items-center gap-1 max-h-[64px] overflow-y-auto">
          <button
            type="button"
            onClick={() => onSelectTag(null)}
            className="px-2 py-0.5 rounded-full text-[11px] border cursor-pointer transition-colors"
            style={{
              backgroundColor: selectedTag === null ? "var(--bg-active)" : "transparent",
              borderColor: selectedTag === null ? "var(--accent)" : "var(--border-hairline)",
              color: selectedTag === null ? "var(--accent)" : "var(--ink-secondary)",
            }}
          >
            All
          </button>
          {allTags.map((tag) => {
            const active = selectedTag === tag;
            return (
              <button
                key={tag}
                type="button"
                onClick={() => onSelectTag(active ? null : tag)}
                className="px-2 py-0.5 rounded-full text-[11px] border cursor-pointer transition-colors truncate max-w-[120px]"
                style={{
                  backgroundColor: active ? "var(--bg-active)" : "transparent",
                  borderColor: active ? "var(--accent)" : "var(--border-hairline)",
                  color: active ? "var(--accent)" : "var(--ink-secondary)",
                }}
              >
                #{tag}
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
}

function SidebarImportQueue({
  items,
  onCancel,
  onClearFinished,
}: {
  items: AudioImportQueueItem[];
  onCancel?: (jobId: string) => void;
  onClearFinished?: () => void;
}) {
  if (items.length === 0) return null;
  const hasFinished = items.some(
    (it) => it.status === "done" || it.status === "error" || it.status === "cancelled"
  );

  return (
    <div
      className="mx-3 mb-2 p-2.5 rounded-xl border space-y-1.5"
      style={{
        backgroundColor: "var(--bg-surface)",
        borderColor: "var(--border-hairline)",
      }}
    >
      <div className="flex items-center justify-between gap-2">
        <span className="text-[11px] font-medium uppercase tracking-wider" style={{ color: "var(--ink-muted)" }}>
          Import Queue ({items.length})
        </span>
        {hasFinished && onClearFinished && (
          <button
            type="button"
            onClick={onClearFinished}
            className="text-[11px] underline cursor-pointer"
            style={{ color: "var(--accent)" }}
          >
            Clear
          </button>
        )}
      </div>
      <div className="space-y-1.5 max-h-[140px] overflow-y-auto">
        {items.map((item) => {
          const canCancel = item.status === "queued" || item.status === "decoding";
          const label =
            item.status === "queued"
              ? "Queued"
              : item.status === "decoding"
                ? `Decoding ${item.percent}%`
                : item.status === "transcribing"
                  ? "Transcribing…"
                  : item.status === "done"
                    ? "Done"
                    : item.status === "cancelled"
                      ? "Cancelled"
                      : "Failed";
          const statusColor =
            item.status === "error"
              ? "var(--recording)"
              : item.status === "done"
                ? "var(--accent)"
                : "var(--ink-muted)";
          return (
            <div key={item.jobId} className="space-y-1">
              <div className="flex items-center justify-between gap-1.5 text-[12px]">
                <span className="truncate" style={{ color: "var(--ink-primary)" }}>
                  {item.fileName}
                </span>
                <div className="flex items-center gap-1 shrink-0">
                  <span className="text-[10.5px]" style={{ color: statusColor }}>
                    {label}
                  </span>
                  {canCancel && onCancel && (
                    <button
                      type="button"
                      onClick={() => onCancel(item.jobId)}
                      aria-label={`Cancel import ${item.fileName}`}
                      className="p-0.5 rounded cursor-pointer"
                      style={{ color: "var(--ink-muted)" }}
                    >
                      <X className="w-3 h-3" />
                    </button>
                  )}
                </div>
              </div>
              {item.status === "decoding" && (
                <div
                  className="h-1 w-full rounded-full overflow-hidden"
                  style={{ backgroundColor: "var(--bg-canvas)" }}
                >
                  <div
                    className="h-full transition-all duration-150"
                    style={{
                      width: `${Math.max(4, item.percent)}%`,
                      backgroundColor: "var(--accent)",
                    }}
                  />
                </div>
              )}
            </div>
          );
        })}
      </div>
    </div>
  );
}

function SidebarMeetingTags({ tags }: { tags: string[] }) {
  if (tags.length === 0) return null;
  return (
    <div className="flex flex-wrap items-center gap-1 mt-1">
      {tags.slice(0, 3).map((tag) => (
        <span
          key={tag}
          className="text-[10.5px] px-1.5 py-0 rounded-full border truncate max-w-[96px]"
          style={{
            backgroundColor: "var(--bg-canvas)",
            borderColor: "var(--border-hairline)",
            color: "var(--ink-muted)",
          }}
        >
          #{tag}
        </span>
      ))}
      {tags.length > 3 && (
        <span className="text-[10.5px]" style={{ color: "var(--ink-muted)" }}>
          +{tags.length - 3}
        </span>
      )}
    </div>
  );
}

function SidebarMeetingItem({
  meeting,
  isActive,
  isLive,
  isEarlier,
  isSelecting = false,
  isSelected = false,
  dateLabelOverride,
  snippetOverride,
  citationStartMs,
  onOpenCitation,
  onToggleSelect,
  onTogglePin,
  onSelect,
  onRequestDelete,
}: {
  meeting: MeetingSummary;
  isActive: boolean;
  isLive: boolean;
  isEarlier: boolean;
  isSelecting?: boolean;
  isSelected?: boolean;
  dateLabelOverride?: string;
  snippetOverride?: string;
  citationStartMs?: number | null;
  onOpenCitation?: (meetingId: string, startMs: number | null) => void;
  onToggleSelect?: (id: string) => void;
  onTogglePin?: (meetingId: string, pinned: boolean) => Promise<void>;
  onSelect: (id: string) => void;
  onRequestDelete: (meeting: MeetingSummary) => void;
}) {
  const snippet = snippetOverride || meeting.preview;
  const handleRowActivate = () => {
    if (isSelecting) {
      if (!isLive && onToggleSelect) onToggleSelect(meeting.id);
      return;
    }
    onSelect(meeting.id);
  };

  return (
    <div
      onClick={handleRowActivate}
      role="button"
      tabIndex={0}
      onKeyDown={(e) => {
        if (e.key === "Enter" || e.key === " ") {
          e.preventDefault();
          handleRowActivate();
        }
      }}
      className="group relative px-2.5 py-2 rounded-lg cursor-pointer transition-colors"
      style={{
        backgroundColor: isSelected
          ? "var(--accent-subtle)"
          : isActive
            ? "var(--bg-active)"
            : "transparent",
      }}
      onMouseEnter={(e) => {
        if (!isActive && !isSelected) e.currentTarget.style.backgroundColor = "var(--bg-hover)";
      }}
      onMouseLeave={(e) => {
        if (!isActive && !isSelected) e.currentTarget.style.backgroundColor = "transparent";
      }}
    >
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-1.5 min-w-0">
          {isSelecting && !isLive && onToggleSelect && (
            <input
              type="checkbox"
              checked={isSelected}
              aria-label={`Select ${meeting.title}`}
              onClick={(e) => e.stopPropagation()}
              onChange={() => onToggleSelect(meeting.id)}
              className="w-3.5 h-3.5 shrink-0 cursor-pointer accent-[var(--accent)]"
            />
          )}
          {isLive && (
            <span
              className="w-2 h-2 rounded-full shrink-0 animate-pulse"
              style={{ backgroundColor: "var(--recording)" }}
            />
          )}
          <span
            className="text-[13.5px] font-medium truncate"
            style={{ color: "var(--ink-primary)" }}
          >
            {meeting.title}
          </span>
        </div>
        <div className="flex items-center gap-1 shrink-0">
          {meeting.localOnly && (
            <Lock className="w-3 h-3" style={{ color: "var(--ink-muted)" }} />
          )}
          <span className="text-[11.5px]" style={{ color: "var(--ink-muted)" }}>
            {dateLabelOverride ?? formatShortTime(meeting.createdAt, isEarlier)}
          </span>
          {!isSelecting && onTogglePin && (
            <button
              type="button"
              aria-label={meeting.isPinned ? `Unpin ${meeting.title}` : `Pin ${meeting.title}`}
              aria-pressed={meeting.isPinned}
              title={meeting.isPinned ? "Unpin meeting" : "Pin meeting"}
              onClick={(e) => {
                e.stopPropagation();
                void onTogglePin(meeting.id, !meeting.isPinned);
              }}
              className={`p-0.5 rounded transition-opacity cursor-pointer ${
                meeting.isPinned
                  ? "opacity-100"
                  : "opacity-0 group-hover:opacity-100 focus:opacity-100"
              }`}
              style={{ color: meeting.isPinned ? "var(--accent)" : "var(--ink-muted)" }}
            >
              <Pin className="w-3 h-3" aria-hidden="true" />
            </button>
          )}
          {!isSelecting && !isLive && (
            <button
              type="button"
              aria-label="Delete meeting"
              onClick={(e) => {
                e.stopPropagation();
                onRequestDelete(meeting);
              }}
              className="opacity-0 group-hover:opacity-100 focus:opacity-100 p-0.5 rounded transition-opacity cursor-pointer"
              style={{ color: "var(--ink-muted)" }}
            >
              <Trash2 className="w-3.5 h-3.5" aria-hidden="true" />
            </button>
          )}
        </div>
      </div>
      {snippet && (
        <p className="text-[12px] truncate mt-0.5 m-0" style={{ color: "var(--ink-secondary)" }}>
          {snippet}
        </p>
      )}
      <div className="flex items-center justify-between gap-2">
        <SidebarMeetingTags tags={meeting.tags} />
        {citationStartMs != null && onOpenCitation && (
          <button
            type="button"
            onClick={(e) => {
              e.stopPropagation();
              onOpenCitation(meeting.id, citationStartMs);
            }}
            className="mt-1 font-mono-time text-[10.5px] px-1.5 py-0 rounded border cursor-pointer shrink-0"
            style={{
              backgroundColor: "var(--accent-subtle)",
              borderColor: "transparent",
              color: "var(--accent)",
            }}
            title="Jump to matching timestamp"
          >
            [{formatCitationTime(citationStartMs)}]
          </button>
        )}
      </div>
    </div>
  );
}

function SidebarMeetingList({
  groups,
  flatMeetings,
  isSemanticActive,
  semanticHits,
  hasFilter,
  selectedTag,
  selectedFolderId,
  activeMeetingId,
  recordingMeetingId,
  isSelecting,
  selectedIds,
  onToggleSelect,
  onTogglePin,
  onSelectTag,
  onSelectFolder,
  onSelectMeeting,
  onRequestDeleteMeeting,
  onOpenCitation,
}: {
  groups: { label: string; items: MeetingSummary[] }[];
  flatMeetings: MeetingSummary[];
  isSemanticActive: boolean;
  semanticHits?: Record<string, SemanticHit>;
  hasFilter: boolean;
  selectedTag: string | null;
  selectedFolderId?: string | null;
  activeMeetingId: string | null;
  recordingMeetingId: string | null;
  isSelecting: boolean;
  selectedIds: Set<string>;
  onToggleSelect: (id: string) => void;
  onTogglePin?: (meetingId: string, pinned: boolean) => Promise<void>;
  onSelectTag: (tag: string | null) => void;
  onSelectFolder?: (folderId: string | null) => void;
  onSelectMeeting: (id: string) => void;
  onRequestDeleteMeeting: (meeting: MeetingSummary) => void;
  onOpenCitation?: (meetingId: string, startMs: number | null) => void;
}) {
  const isEmpty = isSemanticActive ? flatMeetings.length === 0 : groups.length === 0;
  if (isEmpty) {
    return (
      <div className="flex-1 overflow-y-auto px-2 space-y-4 pb-4">
        <div className="px-3 py-8 text-center text-[13px] space-y-2" style={{ color: "var(--ink-muted)" }}>
          <div>
            {hasFilter
              ? "No meetings match your search, folder, or tag filter."
              : "No meetings yet. Start recording or import a file."}
          </div>
          {(selectedTag || selectedFolderId) && (
            <button
              type="button"
              onClick={() => {
                if (selectedTag) onSelectTag(null);
                if (selectedFolderId && onSelectFolder) onSelectFolder(null);
              }}
              className="text-[12px] underline cursor-pointer"
              style={{ color: "var(--accent)" }}
            >
              Clear filters
            </button>
          )}
        </div>
      </div>
    );
  }

  if (isSemanticActive) {
    return (
      <div className="flex-1 overflow-y-auto px-2 space-y-4 pb-4">
        <div>
          <div className="px-2.5 pb-1 text-[12px] font-medium" style={{ color: "var(--ink-muted)" }}>
            Best matches
          </div>
          <div className="space-y-0.5">
            {flatMeetings.map((m) => {
              const hit = semanticHits?.[m.id];
              return (
                <SidebarMeetingItem
                  key={m.id}
                  meeting={m}
                  isActive={m.id === activeMeetingId}
                  isLive={m.id === recordingMeetingId}
                  isEarlier={false}
                  isSelecting={isSelecting}
                  isSelected={selectedIds.has(m.id)}
                  dateLabelOverride={formatInlineDate(m.createdAt)}
                  snippetOverride={hit?.snippet}
                  citationStartMs={hit?.startMs ?? null}
                  onOpenCitation={onOpenCitation}
                  onToggleSelect={onToggleSelect}
                  onTogglePin={onTogglePin}
                  onSelect={onSelectMeeting}
                  onRequestDelete={onRequestDeleteMeeting}
                />
              );
            })}
          </div>
        </div>
      </div>
    );
  }

  return (
    <div className="flex-1 overflow-y-auto px-2 space-y-4 pb-4">
      {groups.map((group) => (
        <div key={group.label}>
          <div className="px-2.5 pb-1 text-[12px] font-medium" style={{ color: "var(--ink-muted)" }}>
            {group.label}
          </div>
          <div className="space-y-0.5">
            {group.items.map((m) => (
              <SidebarMeetingItem
                key={m.id}
                meeting={m}
                isActive={m.id === activeMeetingId}
                isLive={m.id === recordingMeetingId}
                isEarlier={group.label === "Earlier" || group.label === "Pinned"}
                isSelecting={isSelecting}
                isSelected={selectedIds.has(m.id)}
                onToggleSelect={onToggleSelect}
                onTogglePin={onTogglePin}
                onSelect={onSelectMeeting}
                onRequestDelete={onRequestDeleteMeeting}
              />
            ))}
          </div>
        </div>
      ))}
    </div>
  );
}

function SidebarUpcomingEvents({
  events,
  onPrepCalendarEvent,
}: {
  events: CalendarEvent[];
  onPrepCalendarEvent?: (eventId: string) => Promise<void>;
}) {
  if (events.length === 0) return null;

  const formatTime = (iso: string) =>
    new Date(iso).toLocaleString([], {
      weekday: "short",
      hour: "numeric",
      minute: "2-digit",
    });

  return (
    <details className="mx-2 mb-2 rounded-xl border px-2.5 py-1.5" style={{ borderColor: "var(--border-hairline)", backgroundColor: "var(--bg-surface)" }}>
      <summary
        className="text-[11.5px] font-medium uppercase tracking-wider cursor-pointer select-none py-0.5"
        style={{ color: "var(--ink-muted)" }}
      >
        <span className="inline-flex items-center gap-1.5 align-middle">
          <CalendarClock className="w-3.5 h-3.5 shrink-0" aria-hidden="true" />
          Upcoming ({events.length})
        </span>
      </summary>
      <div className="pt-1.5 pb-0.5 space-y-1.5 max-h-[160px] overflow-y-auto">
        {events.slice(0, 5).map((event) => (
          <div key={event.id} className="flex items-center justify-between gap-2 text-[12px]">
            <div className="min-w-0">
              <div className="truncate font-medium" style={{ color: "var(--ink-primary)" }}>
                {event.title}
              </div>
              <div className="truncate text-[11px]" style={{ color: "var(--ink-muted)" }}>
                {formatTime(event.startAt)}
              </div>
            </div>
            {onPrepCalendarEvent && (
              <button
                type="button"
                onClick={() => void onPrepCalendarEvent(event.id)}
                aria-label={`Prep note for ${event.title}`}
                className="px-2 py-0.5 rounded-md border text-[11px] font-medium shrink-0 cursor-pointer"
                style={{
                  backgroundColor: "var(--bg-canvas)",
                  borderColor: "var(--border-hairline)",
                  color: "var(--accent)",
                }}
              >
                Prep
              </button>
            )}
          </div>
        ))}
      </div>
    </details>
  );
}

function SidebarFooter({
  onOpenModels,
  onOpenSettings,
  onOpenShortcuts,
}: {
  onOpenModels: () => void;
  onOpenSettings: () => void;
  onOpenShortcuts?: () => void;
}) {
  return (
    <div
      className="p-2.5 border-t flex items-center justify-between gap-1"
      style={{ borderColor: "var(--border-hairline)" }}
    >
      <button
        type="button"
        onClick={onOpenModels}
        className="flex-1 flex items-center justify-center gap-1.5 px-2 py-1.5 rounded-lg text-[13px] whitespace-nowrap transition-colors cursor-pointer"
        style={{ color: "var(--ink-secondary)" }}
        onMouseEnter={(e) => (e.currentTarget.style.backgroundColor = "var(--bg-hover)")}
        onMouseLeave={(e) => (e.currentTarget.style.backgroundColor = "transparent")}
      >
        <Cpu className="w-3.5 h-3.5 shrink-0" aria-hidden="true" />
        Models
      </button>
      <button
        type="button"
        onClick={onOpenSettings}
        className="flex-1 flex items-center justify-center gap-1.5 px-2 py-1.5 rounded-lg text-[13px] whitespace-nowrap transition-colors cursor-pointer"
        style={{ color: "var(--ink-secondary)" }}
        onMouseEnter={(e) => (e.currentTarget.style.backgroundColor = "var(--bg-hover)")}
        onMouseLeave={(e) => (e.currentTarget.style.backgroundColor = "transparent")}
      >
        <Settings className="w-3.5 h-3.5 shrink-0" aria-hidden="true" />
        Settings
      </button>
      {onOpenShortcuts && (
        <button
          type="button"
          onClick={onOpenShortcuts}
          aria-label="Keyboard shortcuts"
          title="Keyboard shortcuts (?)"
          className="p-1.5 rounded-lg transition-colors cursor-pointer shrink-0"
          style={{ color: "var(--ink-secondary)" }}
          onMouseEnter={(e) => (e.currentTarget.style.backgroundColor = "var(--bg-hover)")}
          onMouseLeave={(e) => (e.currentTarget.style.backgroundColor = "transparent")}
        >
          <Keyboard className="w-3.5 h-3.5 shrink-0" aria-hidden="true" />
        </button>
      )}
    </div>
  );
}

export const Sidebar: React.FC<SidebarProps> = ({
  meetings,
  allTags,
  selectedTag,
  onSelectTag,
  folders = [],
  templates = [],
  selectedFolderId = null,
  onSelectFolder,
  onUpsertFolder,
  onDeleteFolder,
  onExportFolder,
  onTogglePin,
  onBulkMoveToFolder,
  onBulkAddTag,
  onBulkExportBundle,
  onRequestBulkDelete,
  upcomingEvents = [],
  onPrepCalendarEvent,
  activeMeetingId,
  recordingMeetingId,
  searchQuery,
  isOpen,
  onClose,
  onSearchChange,
  onSelectMeeting,
  onNewMeeting,
  onImportAudio,
  onRequestDeleteMeeting,
  onOpenModels,
  onOpenSettings,
  onOpenShortcuts,
  strictLocalOnly,
  overdueActionCount = 0,
  semanticEnabled = false,
  onSemanticToggle,
  workspaceMode = "meetings",
  onOpenActionItems,
  onOpenCommandPalette,
  isSemanticActive = false,
  semanticHits,
  onOpenCitation,
  importQueue = [],
  onCancelImport,
  onClearFinishedImports,
}) => {
  const [isSelecting, setIsSelecting] = useState(false);
  const [selectedIds, setSelectedIds] = useState<Set<string>>(() => new Set());

  const visibleMeetings = useMemo(
    () =>
      meetings.filter((m) => {
        if (selectedFolderId === "__unfiled__") {
          if (m.folderId) return false;
        } else if (selectedFolderId && m.folderId !== selectedFolderId) {
          return false;
        }
        if (selectedTag && !m.tags.includes(selectedTag)) {
          return false;
        }
        return true;
      }),
    [meetings, selectedFolderId, selectedTag]
  );

  if (!isOpen) return null;

  const groups = isSemanticActive ? [] : groupMeetings(visibleMeetings);
  const hasFilter = Boolean(searchQuery.trim() || selectedTag || selectedFolderId);
  const actionsActive = workspaceMode === "actions";
  const hasBulkActions = Boolean(
    onBulkMoveToFolder || onBulkAddTag || onBulkExportBundle || onRequestBulkDelete
  );
  const selectableIds = visibleMeetings
    .filter((m) => m.id !== recordingMeetingId)
    .map((m) => m.id);
  const activeSelectedIds = selectableIds.filter((id) => selectedIds.has(id));

  const toggleSelect = (id: string) => {
    setSelectedIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  const exitSelection = () => {
    setIsSelecting(false);
    setSelectedIds(new Set());
  };

  return (
    <aside
      className="w-[220px] lg:w-[236px] xl:w-[248px] 2xl:w-[268px] shrink-0 h-full flex flex-col border-r select-none max-md:fixed max-md:inset-y-0 max-md:left-0 max-md:z-40 max-md:shadow-2xl max-md:max-w-[85vw]"
      style={{
        backgroundColor: "var(--bg-sidebar)",
        borderColor: "var(--border-hairline)",
      }}
    >
      <SidebarHeader
        strictLocalOnly={strictLocalOnly}
        onImportAudio={onImportAudio}
        onNewMeeting={onNewMeeting}
        onClose={onClose}
      />
      <SidebarSearchAndTags
        searchQuery={searchQuery}
        allTags={allTags}
        selectedTag={selectedTag}
        onSearchChange={onSearchChange}
        onSelectTag={onSelectTag}
        semanticEnabled={semanticEnabled}
        onSemanticToggle={onSemanticToggle}
        onOpenCommandPalette={onOpenCommandPalette}
      />
      {onSelectFolder && (
        <SidebarFolders
          folders={folders}
          meetings={meetings}
          templates={templates}
          selectedFolderId={selectedFolderId}
          onSelectFolder={onSelectFolder}
          onUpsertFolder={onUpsertFolder}
          onDeleteFolder={onDeleteFolder}
          onExportFolder={onExportFolder}
        />
      )}
      {onOpenActionItems ? (
        <div className="px-2 pb-2">
          <button
            type="button"
            onClick={onOpenActionItems}
            className="w-full flex items-center justify-between gap-2 px-2.5 py-1.5 rounded-lg text-[13px] font-medium cursor-pointer transition-colors"
            style={{
              backgroundColor: actionsActive ? "var(--bg-active)" : "transparent",
              color: actionsActive ? "var(--accent)" : "var(--ink-primary)",
            }}
            onMouseEnter={(e) => {
              if (!actionsActive) e.currentTarget.style.backgroundColor = "var(--bg-hover)";
            }}
            onMouseLeave={(e) => {
              if (!actionsActive) e.currentTarget.style.backgroundColor = "transparent";
            }}
          >
            <span className="flex items-center gap-2 min-w-0">
              <ListChecks
                className="w-4 h-4 shrink-0"
                style={{ color: actionsActive ? "var(--accent)" : "var(--ink-secondary)" }}
              />
              <span className="truncate">Action Items</span>
            </span>
            {overdueActionCount > 0 && (
              <span
                className="font-mono-time text-[11px] px-1.5 py-0.5 rounded-full shrink-0"
                style={{
                  backgroundColor: "var(--recording)",
                  color: "#FFFFFF",
                }}
                title={`${overdueActionCount} overdue action items`}
              >
                {overdueActionCount}
              </span>
            )}
          </button>
        </div>
      ) : (
        overdueActionCount > 0 && (
          <div className="px-3.5 pb-1.5">
            <div
              className="flex items-center gap-1.5 text-[12px] font-medium"
              style={{ color: "var(--recording)" }}
              title="Open action items past their due date"
            >
              <ListChecks className="w-3.5 h-3.5 shrink-0" />
              {overdueActionCount} overdue{" "}
              {overdueActionCount === 1 ? "action item" : "action items"}
            </div>
          </div>
        )
      )}
      <SidebarImportQueue
        items={importQueue}
        onCancel={onCancelImport}
        onClearFinished={onClearFinishedImports}
      />
      <SidebarUpcomingEvents
        events={upcomingEvents}
        onPrepCalendarEvent={onPrepCalendarEvent}
      />
      {hasBulkActions && visibleMeetings.length > 0 && (
        <div className="px-3 pb-1 flex items-center justify-between gap-2">
          <span
            className="text-[11px] font-medium uppercase tracking-wider"
            style={{ color: "var(--ink-muted)" }}
          >
            Meetings
          </span>
          <button
            type="button"
            aria-pressed={isSelecting}
            onClick={() => {
              if (isSelecting) exitSelection();
              else setIsSelecting(true);
            }}
            className="inline-flex items-center gap-1 px-1.5 py-0.5 rounded text-[11px] cursor-pointer transition-colors"
            style={{
              backgroundColor: isSelecting ? "var(--bg-active)" : "transparent",
              color: isSelecting ? "var(--accent)" : "var(--ink-secondary)",
            }}
          >
            <CheckSquare className="w-3 h-3" aria-hidden="true" />
            {isSelecting ? "Done" : "Select"}
          </button>
        </div>
      )}
      {isSelecting && (
        <SidebarBulkBar
          selectedCount={activeSelectedIds.length}
          totalSelectableCount={selectableIds.length}
          folders={folders}
          onSelectAll={() => setSelectedIds(new Set(selectableIds))}
          onClearSelection={() => setSelectedIds(new Set())}
          onExitSelection={exitSelection}
          onMoveToFolder={async (folderId) => {
            if (!onBulkMoveToFolder || activeSelectedIds.length === 0) return;
            await onBulkMoveToFolder(activeSelectedIds, folderId);
            exitSelection();
          }}
          onAddTag={async (tag) => {
            if (!onBulkAddTag || activeSelectedIds.length === 0) return;
            await onBulkAddTag(activeSelectedIds, tag);
            exitSelection();
          }}
          onExportBundle={async (format) => {
            if (!onBulkExportBundle || activeSelectedIds.length === 0) return;
            await onBulkExportBundle(activeSelectedIds, format);
          }}
          onRequestDelete={() => {
            if (!onRequestBulkDelete || activeSelectedIds.length === 0) return;
            onRequestBulkDelete(activeSelectedIds);
            exitSelection();
          }}
        />
      )}
      <SidebarMeetingList
        groups={groups}
        flatMeetings={visibleMeetings}
        isSemanticActive={isSemanticActive}
        semanticHits={semanticHits}
        hasFilter={hasFilter}
        selectedTag={selectedTag}
        selectedFolderId={selectedFolderId}
        activeMeetingId={actionsActive ? null : activeMeetingId}
        recordingMeetingId={recordingMeetingId}
        isSelecting={isSelecting}
        selectedIds={selectedIds}
        onToggleSelect={toggleSelect}
        onTogglePin={onTogglePin}
        onSelectTag={onSelectTag}
        onSelectFolder={onSelectFolder}
        onSelectMeeting={onSelectMeeting}
        onRequestDeleteMeeting={onRequestDeleteMeeting}
        onOpenCitation={onOpenCitation}
      />
      <SidebarFooter
        onOpenModels={onOpenModels}
        onOpenSettings={onOpenSettings}
        onOpenShortcuts={onOpenShortcuts}
      />
    </aside>
  );
};
