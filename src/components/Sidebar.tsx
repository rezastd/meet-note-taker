import React from "react";
import {
  Cpu,
  FileAudio,
  ListChecks,
  Lock,
  PanelLeftClose,
  Plus,
  Search,
  Settings,
  Sparkles,
  Trash2,
} from "lucide-react";
import type { MeetingSummary } from "../types";

interface SidebarProps {
  meetings: MeetingSummary[];
  allTags: string[];
  selectedTag: string | null;
  onSelectTag: (tag: string | null) => void;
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
  strictLocalOnly: boolean;
  overdueActionCount?: number;
  semanticEnabled?: boolean;
  onSemanticToggle?: (enabled: boolean) => void;
}

function groupMeetings(items: MeetingSummary[]) {
  const now = new Date();
  const startOfToday = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
  const startOfYesterday = startOfToday - 86_400_000;

  const today: MeetingSummary[] = [];
  const yesterday: MeetingSummary[] = [];
  const earlier: MeetingSummary[] = [];

  for (const m of items) {
    const t = new Date(m.createdAt).getTime();
    if (t >= startOfToday) today.push(m);
    else if (t >= startOfYesterday) yesterday.push(m);
    else earlier.push(m);
  }

  return [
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
          title="Import audio or video file"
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
}: {
  searchQuery: string;
  allTags: string[];
  selectedTag: string | null;
  onSearchChange: (q: string) => void;
  onSelectTag: (tag: string | null) => void;
  semanticEnabled?: boolean;
  onSemanticToggle?: (enabled: boolean) => void;
}) {
  return (
    <div className="px-3 pb-3 space-y-2">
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
  onSelect,
  onRequestDelete,
}: {
  meeting: MeetingSummary;
  isActive: boolean;
  isLive: boolean;
  isEarlier: boolean;
  onSelect: (id: string) => void;
  onRequestDelete: (meeting: MeetingSummary) => void;
}) {
  return (
    <div
      onClick={() => onSelect(meeting.id)}
      role="button"
      tabIndex={0}
      onKeyDown={(e) => {
        if (e.key === "Enter" || e.key === " ") {
          e.preventDefault();
          onSelect(meeting.id);
        }
      }}
      className="group relative px-2.5 py-2 rounded-lg cursor-pointer transition-colors"
      style={{
        backgroundColor: isActive ? "var(--bg-active)" : "transparent",
      }}
      onMouseEnter={(e) => {
        if (!isActive) e.currentTarget.style.backgroundColor = "var(--bg-hover)";
      }}
      onMouseLeave={(e) => {
        if (!isActive) e.currentTarget.style.backgroundColor = "transparent";
      }}
    >
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-1.5 min-w-0">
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
            {formatShortTime(meeting.createdAt, isEarlier)}
          </span>
          {!isLive && (
            <button
              type="button"
              aria-label="Delete meeting"
              onClick={(e) => {
                e.stopPropagation();
                onRequestDelete(meeting);
              }}
              className="opacity-0 group-hover:opacity-100 p-0.5 rounded transition-opacity cursor-pointer"
              style={{ color: "var(--ink-muted)" }}
            >
              <Trash2 className="w-3.5 h-3.5" />
            </button>
          )}
        </div>
      </div>
      {meeting.preview && (
        <p className="text-[12px] truncate mt-0.5 m-0" style={{ color: "var(--ink-secondary)" }}>
          {meeting.preview}
        </p>
      )}
      <SidebarMeetingTags tags={meeting.tags} />
    </div>
  );
}

function SidebarMeetingList({
  groups,
  hasFilter,
  selectedTag,
  activeMeetingId,
  recordingMeetingId,
  onSelectTag,
  onSelectMeeting,
  onRequestDeleteMeeting,
}: {
  groups: { label: string; items: MeetingSummary[] }[];
  hasFilter: boolean;
  selectedTag: string | null;
  activeMeetingId: string | null;
  recordingMeetingId: string | null;
  onSelectTag: (tag: string | null) => void;
  onSelectMeeting: (id: string) => void;
  onRequestDeleteMeeting: (meeting: MeetingSummary) => void;
}) {
  if (groups.length === 0) {
    return (
      <div className="flex-1 overflow-y-auto px-2 space-y-4 pb-4">
        <div className="px-3 py-8 text-center text-[13px] space-y-2" style={{ color: "var(--ink-muted)" }}>
          <div>
            {hasFilter
              ? "No meetings match your search or tag filter."
              : "No meetings yet. Start recording or import a file."}
          </div>
          {selectedTag && (
            <button
              type="button"
              onClick={() => onSelectTag(null)}
              className="text-[12px] underline cursor-pointer"
              style={{ color: "var(--accent)" }}
            >
              Clear tag filter
            </button>
          )}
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
                isEarlier={group.label === "Earlier"}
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

function SidebarFooter({
  onOpenModels,
  onOpenSettings,
}: {
  onOpenModels: () => void;
  onOpenSettings: () => void;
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
        <Cpu className="w-3.5 h-3.5 shrink-0" />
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
        <Settings className="w-3.5 h-3.5 shrink-0" />
        Settings
      </button>
    </div>
  );
}

export const Sidebar: React.FC<SidebarProps> = ({
  meetings,
  allTags,
  selectedTag,
  onSelectTag,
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
  strictLocalOnly,
  overdueActionCount = 0,
  semanticEnabled = false,
  onSemanticToggle,
}) => {
  if (!isOpen) return null;

  const visibleMeetings = selectedTag
    ? meetings.filter((m) => m.tags.includes(selectedTag))
    : meetings;
  const groups = groupMeetings(visibleMeetings);
  const hasFilter = Boolean(searchQuery.trim() || selectedTag);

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
      />
      {overdueActionCount > 0 && (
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
      )}
      <SidebarMeetingList
        groups={groups}
        hasFilter={hasFilter}
        selectedTag={selectedTag}
        activeMeetingId={activeMeetingId}
        recordingMeetingId={recordingMeetingId}
        onSelectTag={onSelectTag}
        onSelectMeeting={onSelectMeeting}
        onRequestDeleteMeeting={onRequestDeleteMeeting}
      />
      <SidebarFooter onOpenModels={onOpenModels} onOpenSettings={onOpenSettings} />
    </aside>
  );
};
