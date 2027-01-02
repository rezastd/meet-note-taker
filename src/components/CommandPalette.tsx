import React, { useEffect, useMemo, useRef, useState } from "react";
import {
  Bookmark,
  CalendarClock,
  Copy,
  Cpu,
  Download,
  FileAudio,
  FileCode,
  FileText,
  Folder as FolderIcon,
  Keyboard,
  ListChecks,
  Lock,
  Mic,
  Pause,
  PictureInPicture2,
  Pin,
  Play,
  Plus,
  Printer,
  Search,
  Settings,
  Sparkles,
  Square,
  Subtitles,
} from "lucide-react";
import type { CalendarEvent, Folder, MeetingSummary, TranscriptExportFormat } from "../types";

export interface CommandPaletteItem {
  id: string;
  group: string;
  label: string;
  hint?: string;
  keywords?: string;
  icon: React.ReactNode;
  run: () => void;
}

interface CommandPaletteProps {
  isOpen: boolean;
  onClose: () => void;
  meetings: MeetingSummary[];
  folders?: Folder[];
  upcomingEvents?: CalendarEvent[];
  hasActiveMeeting: boolean;
  hasActiveTranscript?: boolean;
  activeMeetingLocalOnly: boolean;
  activeMeetingPinned?: boolean;
  isRecording: boolean;
  isPaused: boolean;
  semanticSearchEnabled: boolean;
  onSelectMeeting: (id: string) => void;
  onSelectFolder?: (folderId: string | null) => void;
  onPrepCalendarEvent?: (eventId: string) => void;
  onOpenActionItems: () => void;
  onNewMeeting: () => void;
  onImportAudio: () => void;
  onStartRecording: () => void;
  onStopRecording: () => void;
  onTogglePause: () => void;
  onBookmarkMoment: () => void;
  onToggleCallPill?: () => void;
  onToggleSemanticSearch: () => void;
  onToggleDrawer: () => void;
  onEnhanceNotes: () => void;
  onTogglePin?: () => void;
  onCopyMarkdown: () => void;
  onExportMarkdown: () => void;
  onExportHtml?: () => void;
  onExportTranscript?: (format: TranscriptExportFormat) => void;
  onExportBundle?: (format: "markdown" | "html") => void;
  onPrintMeeting?: () => void;
  onToggleLocalOnly: () => void;
  onOpenSettings: () => void;
  onOpenModels: () => void;
  onOpenShortcuts?: () => void;
}

export const CommandPalette: React.FC<CommandPaletteProps> = ({
  isOpen,
  onClose,
  meetings,
  folders = [],
  upcomingEvents = [],
  hasActiveMeeting,
  hasActiveTranscript = false,
  activeMeetingLocalOnly,
  activeMeetingPinned = false,
  isRecording,
  isPaused,
  semanticSearchEnabled,
  onSelectMeeting,
  onSelectFolder,
  onPrepCalendarEvent,
  onOpenActionItems,
  onNewMeeting,
  onImportAudio,
  onStartRecording,
  onStopRecording,
  onTogglePause,
  onBookmarkMoment,
  onToggleCallPill,
  onToggleSemanticSearch,
  onToggleDrawer,
  onEnhanceNotes,
  onTogglePin,
  onCopyMarkdown,
  onExportMarkdown,
  onExportHtml,
  onExportTranscript,
  onExportBundle,
  onPrintMeeting,
  onToggleLocalOnly,
  onOpenSettings,
  onOpenModels,
  onOpenShortcuts,
}) => {
  const [query, setQuery] = useState("");
  const [selectedIndex, setSelectedIndex] = useState(0);
  const inputRef = useRef<HTMLInputElement | null>(null);

  useEffect(() => {
    if (!isOpen) return;
    setQuery("");
    setSelectedIndex(0);
    const frame = window.requestAnimationFrame(() => inputRef.current?.focus());
    return () => window.cancelAnimationFrame(frame);
  }, [isOpen]);

  const items = useMemo<CommandPaletteItem[]>(() => {
    const list: CommandPaletteItem[] = [];

    if (isRecording) {
      list.push({
        id: "rec-stop",
        group: "Recording",
        label: "Stop recording",
        hint: "End call & transcribe",
        icon: <Square className="w-4 h-4" style={{ color: "var(--recording)" }} />,
        run: onStopRecording,
      });
      list.push({
        id: "rec-pause",
        group: "Recording",
        label: isPaused ? "Resume recording" : "Pause recording",
        icon: isPaused ? <Play className="w-4 h-4" /> : <Pause className="w-4 h-4" />,
        run: onTogglePause,
      });
      list.push({
        id: "rec-bookmark",
        group: "Recording",
        label: "Bookmark key moment",
        hint: "Adds ★ timestamp to notes",
        icon: <Bookmark className="w-4 h-4" style={{ color: "var(--accent)" }} />,
        run: onBookmarkMoment,
      });
      if (onToggleCallPill) {
        list.push({
          id: "rec-pill",
          group: "Recording",
          label: "Toggle Mini Call Pill",
          hint: "Floating call controls",
          icon: <PictureInPicture2 className="w-4 h-4" />,
          run: onToggleCallPill,
        });
      }
    } else {
      list.push({
        id: "rec-start",
        group: "Recording",
        label: "Start recording",
        hint: "Mic + system audio",
        icon: <Mic className="w-4 h-4" style={{ color: "var(--accent)" }} />,
        run: onStartRecording,
      });
    }

    list.push(
      {
        id: "nav-actions",
        group: "Navigation",
        label: "Open Action Items Inbox",
        hint: "Cross-meeting tasks",
        keywords: "tasks todos due overdue",
        icon: <ListChecks className="w-4 h-4" />,
        run: onOpenActionItems,
      },
      {
        id: "nav-new",
        group: "Navigation",
        label: "New meeting note",
        icon: <Plus className="w-4 h-4" />,
        run: onNewMeeting,
      },
      {
        id: "nav-import",
        group: "Navigation",
        label: "Import audio or video files...",
        keywords: "wav mp3 m4a opus webm",
        icon: <FileAudio className="w-4 h-4" />,
        run: onImportAudio,
      },
      {
        id: "nav-semantic",
        group: "Navigation",
        label: semanticSearchEnabled ? "Disable semantic search" : "Enable semantic search",
        hint: "Rank across all meetings",
        icon: <Sparkles className="w-4 h-4" />,
        run: onToggleSemanticSearch,
      },
      {
        id: "nav-drawer",
        group: "Navigation",
        label: "Toggle Transcript & Ask AI drawer",
        icon: <Search className="w-4 h-4" />,
        run: onToggleDrawer,
      }
    );

    if (hasActiveMeeting) {
      list.push(
        {
          id: "mtg-enhance",
          group: "Current Meeting",
          label: "Enhance notes with AI",
          icon: <Sparkles className="w-4 h-4" style={{ color: "var(--accent)" }} />,
          run: onEnhanceNotes,
        },
        {
          id: "mtg-copy",
          group: "Current Meeting",
          label: "Copy Markdown",
          icon: <Copy className="w-4 h-4" />,
          run: onCopyMarkdown,
        },
        {
          id: "mtg-export",
          group: "Current Meeting",
          label: "Export Markdown...",
          icon: <Download className="w-4 h-4" />,
          run: onExportMarkdown,
        }
      );
      if (onExportHtml) {
        list.push({
          id: "mtg-export-html",
          group: "Current Meeting",
          label: "Export Editorial HTML...",
          keywords: "webpage share document offline",
          icon: <FileCode className="w-4 h-4" />,
          run: onExportHtml,
        });
      }
      if (hasActiveTranscript && onExportTranscript) {
        list.push(
          {
            id: "mtg-export-srt",
            group: "Current Meeting",
            label: "Export Subtitles (.srt)...",
            keywords: "subtitles captions srt transcript",
            icon: <Subtitles className="w-4 h-4" />,
            run: () => onExportTranscript("srt"),
          },
          {
            id: "mtg-export-vtt",
            group: "Current Meeting",
            label: "Export WebVTT (.vtt)...",
            keywords: "subtitles captions vtt webvtt transcript",
            icon: <Subtitles className="w-4 h-4" />,
            run: () => onExportTranscript("vtt"),
          },
          {
            id: "mtg-export-txt",
            group: "Current Meeting",
            label: "Export Transcript (.txt)...",
            keywords: "plain text txt transcript",
            icon: <FileText className="w-4 h-4" />,
            run: () => onExportTranscript("txt"),
          }
        );
      }
      if (onPrintMeeting) {
        list.push({
          id: "mtg-print",
          group: "Current Meeting",
          label: "Print / Save as PDF...",
          keywords: "pdf print sheet",
          icon: <Printer className="w-4 h-4" />,
          run: onPrintMeeting,
        });
      }
      if (onTogglePin) {
        list.push({
          id: "mtg-pin",
          group: "Current Meeting",
          label: activeMeetingPinned ? "Unpin meeting" : "Pin meeting",
          keywords: "pin favorite star top",
          icon: <Pin className="w-4 h-4" />,
          run: onTogglePin,
        });
      }
      list.push({
        id: "mtg-local",
        group: "Current Meeting",
        label: activeMeetingLocalOnly
          ? "Unlock meeting Local-only mode"
          : "Lock meeting to Local-only",
        icon: <Lock className="w-4 h-4" />,
        run: onToggleLocalOnly,
      });
    }

    if (onExportBundle && meetings.length > 0) {
      list.push(
        {
          id: "batch-export-md",
          group: "Library Export",
          label: "Export visible meetings as Markdown (.zip)",
          keywords: "bundle archive batch zip markdown",
          icon: <Download className="w-4 h-4" />,
          run: () => onExportBundle("markdown"),
        },
        {
          id: "batch-export-html",
          group: "Library Export",
          label: "Export visible meetings as HTML (.zip)",
          keywords: "bundle archive batch zip html",
          icon: <FileCode className="w-4 h-4" />,
          run: () => onExportBundle("html"),
        }
      );
    }

    if (onPrepCalendarEvent && upcomingEvents.length > 0) {
      for (const event of upcomingEvents.slice(0, 5)) {
        list.push({
          id: `prep-${event.id}`,
          group: "Upcoming Calendar",
          label: `Prep: ${event.title}`,
          keywords: `calendar upcoming prep note ${event.attendees.join(" ")}`,
          icon: <CalendarClock className="w-4 h-4" />,
          run: () => onPrepCalendarEvent(event.id),
        });
      }
    }

    if (onSelectFolder && folders.length > 0) {
      list.push({
        id: "folder-all",
        group: "Folders",
        label: "Show all folders",
        keywords: "folder filter reset all",
        icon: <FolderIcon className="w-4 h-4" />,
        run: () => onSelectFolder(null),
      });
      for (const folder of folders) {
        list.push({
          id: `folder-${folder.id}`,
          group: "Folders",
          label: `Filter folder: ${folder.name}`,
          keywords: `folder series ${folder.name}`,
          icon: (
            <span
              className="w-2.5 h-2.5 rounded-full inline-block"
              style={{ backgroundColor: folder.color }}
              aria-hidden="true"
            />
          ),
          run: () => onSelectFolder(folder.id),
        });
      }
    }

    list.push(
      {
        id: "sys-settings",
        group: "System",
        label: "Open Settings",
        icon: <Settings className="w-4 h-4" />,
        run: onOpenSettings,
      },
      {
        id: "sys-models",
        group: "System",
        label: "Open AI Models Manager",
        icon: <Cpu className="w-4 h-4" />,
        run: onOpenModels,
      }
    );
    if (onOpenShortcuts) {
      list.push({
        id: "sys-shortcuts",
        group: "System",
        label: "Keyboard shortcuts (?)",
        keywords: "hotkeys help keys cheatsheet",
        icon: <Keyboard className="w-4 h-4" />,
        run: onOpenShortcuts,
      });
    }

    const q = query.trim().toLowerCase();
    const filteredActions = q
      ? list.filter((item) =>
          `${item.label} ${item.group} ${item.hint ?? ""} ${item.keywords ?? ""}`
            .toLowerCase()
            .includes(q)
        )
      : list;

    const matchingMeetings = (q
      ? meetings.filter((m) => `${m.title} ${m.preview} ${m.tags.join(" ")}`.toLowerCase().includes(q))
      : meetings
    ).slice(0, 8);

    const meetingItems: CommandPaletteItem[] = matchingMeetings.map((m) => ({
      id: `meeting-${m.id}`,
      group: "Meetings",
      label: m.title,
      hint: new Date(m.createdAt).toLocaleDateString(undefined, {
        month: "short",
        day: "numeric",
      }),
      icon: m.localOnly ? <Lock className="w-3.5 h-3.5" /> : <Search className="w-3.5 h-3.5" />,
      run: () => onSelectMeeting(m.id),
    }));

    return [...filteredActions, ...meetingItems];
  }, [
    isRecording,
    isPaused,
    hasActiveMeeting,
    hasActiveTranscript,
    activeMeetingLocalOnly,
    activeMeetingPinned,
    semanticSearchEnabled,
    meetings,
    folders,
    upcomingEvents,
    query,
    onStopRecording,
    onTogglePause,
    onBookmarkMoment,
    onToggleCallPill,
    onStartRecording,
    onOpenActionItems,
    onNewMeeting,
    onImportAudio,
    onToggleSemanticSearch,
    onToggleDrawer,
    onEnhanceNotes,
    onTogglePin,
    onCopyMarkdown,
    onExportMarkdown,
    onExportHtml,
    onExportTranscript,
    onExportBundle,
    onPrintMeeting,
    onToggleLocalOnly,
    onOpenSettings,
    onOpenModels,
    onOpenShortcuts,
    onPrepCalendarEvent,
    onSelectMeeting,
    onSelectFolder,
  ]);

  useEffect(() => {
    setSelectedIndex((idx) => (items.length === 0 ? 0 : Math.min(idx, items.length - 1)));
  }, [items.length]);

  if (!isOpen) return null;

  const grouped: Array<{ group: string; entries: Array<{ item: CommandPaletteItem; index: number }> }> = [];
  items.forEach((item, index) => {
    const existing = grouped.find((g) => g.group === item.group);
    if (existing) existing.entries.push({ item, index });
    else grouped.push({ group: item.group, entries: [{ item, index }] });
  });

  const execute = (item: CommandPaletteItem | undefined) => {
    if (!item) return;
    onClose();
    item.run();
  };

  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === "Escape") {
      e.preventDefault();
      onClose();
    } else if (e.key === "ArrowDown") {
      e.preventDefault();
      if (items.length > 0) setSelectedIndex((idx) => (idx + 1) % items.length);
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      if (items.length > 0) setSelectedIndex((idx) => (idx - 1 + items.length) % items.length);
    } else if (e.key === "Enter") {
      e.preventDefault();
      execute(items[selectedIndex]);
    }
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-start justify-center pt-[12vh] px-4 bg-black/40 backdrop-blur-[2px]"
      role="dialog"
      aria-modal="true"
      aria-label="Command palette"
      onClick={onClose}
    >
      <div
        className="w-full max-w-[560px] rounded-2xl border overflow-hidden"
        style={{
          backgroundColor: "var(--bg-elevated)",
          borderColor: "var(--border-hairline)",
          boxShadow: "var(--shadow-modal)",
        }}
        onClick={(e) => e.stopPropagation()}
        onKeyDown={handleKeyDown}
      >
        <div
          className="flex items-center gap-2.5 px-4 py-3 border-b"
          style={{ borderColor: "var(--border-hairline)" }}
        >
          <Search className="w-4 h-4 shrink-0" style={{ color: "var(--ink-muted)" }} />
          <input
            ref={inputRef}
            type="text"
            value={query}
            onChange={(e) => {
              setQuery(e.target.value);
              setSelectedIndex(0);
            }}
            placeholder="Type a command or jump to a meeting..."
            aria-label="Command palette search"
            className="flex-1 bg-transparent border-none outline-none text-[14px]"
            style={{ color: "var(--ink-primary)" }}
          />
          <kbd
            className="text-[11px] px-1.5 py-0.5 rounded border font-mono-time"
            style={{
              backgroundColor: "var(--bg-sidebar)",
              borderColor: "var(--border-hairline)",
              color: "var(--ink-muted)",
            }}
          >
            Esc
          </kbd>
        </div>

        <div className="max-h-[380px] overflow-y-auto p-2 space-y-2">
          {items.length === 0 ? (
            <div className="py-8 text-center text-[13px]" style={{ color: "var(--ink-muted)" }}>
              No matching commands or meetings.
            </div>
          ) : (
            grouped.map((section) => (
              <div key={section.group}>
                <div
                  className="px-2.5 pb-1 pt-1 text-[11px] font-medium uppercase tracking-wider"
                  style={{ color: "var(--ink-muted)" }}
                >
                  {section.group}
                </div>
                <div className="space-y-0.5">
                  {section.entries.map(({ item, index }) => {
                    const active = index === selectedIndex;
                    return (
                      <button
                        key={item.id}
                        type="button"
                        onMouseEnter={() => setSelectedIndex(index)}
                        onClick={() => execute(item)}
                        className="w-full flex items-center justify-between gap-3 px-2.5 py-2 rounded-lg text-left text-[13.5px] cursor-pointer transition-colors"
                        style={{
                          backgroundColor: active ? "var(--bg-active)" : "transparent",
                          color: active ? "var(--ink-primary)" : "var(--ink-secondary)",
                        }}
                      >
                        <span className="flex items-center gap-2.5 min-w-0">
                          <span className="shrink-0" style={{ color: active ? "var(--accent)" : "var(--ink-muted)" }}>
                            {item.icon}
                          </span>
                          <span className="truncate font-medium">{item.label}</span>
                        </span>
                        {item.hint && (
                          <span
                            className="text-[11.5px] shrink-0"
                            style={{ color: "var(--ink-muted)" }}
                          >
                            {item.hint}
                          </span>
                        )}
                      </button>
                    );
                  })}
                </div>
              </div>
            ))
          )}
        </div>
      </div>
    </div>
  );
};
