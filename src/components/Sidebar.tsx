import React from "react";
import {
  Cpu,
  FileAudio,
  Lock,
  PanelLeftClose,
  Plus,
  Search,
  Settings,
  Trash2,
} from "lucide-react";
import type { MeetingSummary } from "../types";

interface SidebarProps {
  meetings: MeetingSummary[];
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

export const Sidebar: React.FC<SidebarProps> = ({
  meetings,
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
}) => {
  if (!isOpen) return null;

  const groups = groupMeetings(meetings);

  return (
    <aside
      className="w-[220px] lg:w-[236px] xl:w-[248px] 2xl:w-[268px] shrink-0 h-full flex flex-col border-r select-none max-md:fixed max-md:inset-y-0 max-md:left-0 max-md:z-40 max-md:shadow-2xl max-md:max-w-[85vw]"
      style={{
        backgroundColor: "var(--bg-sidebar)",
        borderColor: "var(--border-hairline)",
      }}
    >
      {/* Top brand & actions */}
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

      {/* Instant FTS5 Search */}
      <div className="px-3 pb-3">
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
        </div>
      </div>

      {/* Meeting List */}
      <div className="flex-1 overflow-y-auto px-2 space-y-4 pb-4">
        {groups.length === 0 ? (
          <div className="px-3 py-8 text-center text-[13px]" style={{ color: "var(--ink-muted)" }}>
            {searchQuery.trim()
              ? "No meetings match your search."
              : "No meetings yet. Start recording or import a file."}
          </div>
        ) : (
          groups.map((group) => (
            <div key={group.label}>
              <div
                className="px-2.5 pb-1 text-[12px] font-medium"
                style={{ color: "var(--ink-muted)" }}
              >
                {group.label}
              </div>
              <div className="space-y-0.5">
                {group.items.map((m) => {
                  const isActive = m.id === activeMeetingId;
                  const isLive = m.id === recordingMeetingId;
                  return (
                    <div
                      key={m.id}
                      onClick={() => onSelectMeeting(m.id)}
                      role="button"
                      tabIndex={0}
                      onKeyDown={(e) => {
                        if (e.key === "Enter" || e.key === " ") {
                          e.preventDefault();
                          onSelectMeeting(m.id);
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
                            style={{
                              color: isActive ? "var(--ink-primary)" : "var(--ink-primary)",
                            }}
                          >
                            {m.title}
                          </span>
                        </div>
                        <div className="flex items-center gap-1 shrink-0">
                          {m.localOnly && (
                            <Lock
                              className="w-3 h-3"
                              style={{ color: "var(--ink-muted)" }}
                            />
                          )}
                          <span
                            className="text-[11.5px]"
                            style={{ color: "var(--ink-muted)" }}
                          >
                            {formatShortTime(m.createdAt, group.label === "Earlier")}
                          </span>
                          {!isLive && (
                            <button
                              type="button"
                              aria-label="Delete meeting"
                              onClick={(e) => {
                                e.stopPropagation();
                                onRequestDeleteMeeting(m);
                              }}
                              className="opacity-0 group-hover:opacity-100 p-0.5 rounded transition-opacity cursor-pointer"
                              style={{ color: "var(--ink-muted)" }}
                            >
                              <Trash2 className="w-3.5 h-3.5" />
                            </button>
                          )}
                        </div>
                      </div>
                      {m.preview && (
                        <p
                          className="text-[12px] truncate mt-0.5 m-0"
                          style={{ color: "var(--ink-secondary)" }}
                        >
                          {m.preview}
                        </p>
                      )}
                    </div>
                  );
                })}
              </div>
            </div>
          ))
        )}
      </div>

      {/* Bottom utilities */}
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
    </aside>
  );
};
