import React, { useEffect, useState } from "react";
import { CalendarClock, FileAudio, Mic, PanelLeftOpen, Plus } from "lucide-react";
import type { CalendarEvent, MeetingBrief } from "../types";
import { api, attendeeDisplayName } from "../lib";

interface EmptyWorkspaceProps {
  isSidebarOpen: boolean;
  onOpenSidebar: () => void;
  onStartRecording: () => void;
  onImportAudio: () => void;
  onNewMeeting: () => void;
  onOpenMeeting?: (meetingId: string) => void;
  upcomingEvents?: CalendarEvent[];
  onPrepCalendarEvent?: (eventId: string) => Promise<void>;
}

function formatEventWhen(iso: string): string {
  return new Date(iso).toLocaleString([], {
    weekday: "short",
    hour: "numeric",
    minute: "2-digit",
  });
}

export const EmptyWorkspace: React.FC<EmptyWorkspaceProps> = ({
  isSidebarOpen,
  onOpenSidebar,
  onStartRecording,
  onImportAudio,
  onNewMeeting,
  onOpenMeeting,
  upcomingEvents,
  onPrepCalendarEvent,
}) => {
  const [fetchedUpcoming, setFetchedUpcoming] = useState<CalendarEvent[]>([]);
  const [selectedEventId, setSelectedEventId] = useState<string | null>(null);
  const [brief, setBrief] = useState<MeetingBrief | null>(null);
  const [briefLoading, setBriefLoading] = useState(false);

  useEffect(() => {
    if (upcomingEvents) return;
    let cancelled = false;
    api
      .listCalendarEvents()
      .then((events) => {
        if (!cancelled) setFetchedUpcoming(events.slice(0, 3));
      })
      .catch(() => {
        // Upcoming strip is best-effort.
      });
    return () => {
      cancelled = true;
    };
  }, [upcomingEvents]);

  const upcoming = upcomingEvents ? upcomingEvents.slice(0, 3) : fetchedUpcoming;

  const handleSelectEvent = async (event: CalendarEvent) => {
    if (selectedEventId === event.id) {
      setSelectedEventId(null);
      setBrief(null);
      return;
    }
    setSelectedEventId(event.id);
    setBrief(null);
    setBriefLoading(true);
    try {
      setBrief(await api.getMeetingBrief(event.id));
    } catch {
      setBrief(null);
    } finally {
      setBriefLoading(false);
    }
  };
  return (
    <main className="flex-1 min-w-0 overflow-y-auto relative flex items-center justify-center p-6 sm:p-8 pb-24">
      {!isSidebarOpen && (
        <button
          type="button"
          onClick={onOpenSidebar}
          title="Open sidebar"
          aria-label="Open sidebar"
          className="absolute top-3 left-4 p-1.5 rounded-lg border cursor-pointer"
          style={{
            borderColor: "var(--border-hairline)",
            color: "var(--ink-secondary)",
          }}
        >
          <PanelLeftOpen className="w-4 h-4" />
        </button>
      )}
      <div className="max-w-md text-center space-y-4">
        <h1 className="font-serif-display text-[32px] font-medium m-0">
          Quiet notes for every conversation.
        </h1>
        <p className="text-[14.5px] m-0" style={{ color: "var(--ink-secondary)" }}>
          Capture your microphone and system audio locally without bots, jot rough bullets
          while you listen, and synthesize structured notes with local or cloud AI.
        </p>
        <div className="pt-2 flex flex-wrap items-center justify-center gap-2.5">
          <button
            type="button"
            onClick={onStartRecording}
            className="inline-flex items-center gap-2 px-4 py-2 rounded-lg text-[13.5px] font-medium cursor-pointer"
            style={{
              backgroundColor: "var(--accent)",
              color: "var(--accent-ink)",
            }}
          >
            <Mic className="w-4 h-4" />
            Start recording
          </button>
          <button
            type="button"
            onClick={onImportAudio}
            className="inline-flex items-center gap-2 px-4 py-2 rounded-lg border text-[13.5px] cursor-pointer"
            style={{
              borderColor: "var(--border-strong)",
              backgroundColor: "var(--bg-surface)",
            }}
          >
            <FileAudio className="w-4 h-4" />
            Import audio
          </button>
          <button
            type="button"
            onClick={onNewMeeting}
            className="inline-flex items-center gap-2 px-4 py-2 rounded-lg border text-[13.5px] cursor-pointer"
            style={{
              borderColor: "var(--border-strong)",
              backgroundColor: "var(--bg-surface)",
            }}
          >
            <Plus className="w-4 h-4" />
            Blank note
          </button>
        </div>
        {upcoming.length > 0 && (
          <div className="pt-4 text-left space-y-2">
            <div
              className="flex items-center gap-1.5 text-[12px] font-medium uppercase tracking-wide"
              style={{ color: "var(--ink-muted)" }}
            >
              <CalendarClock className="w-3.5 h-3.5" />
              Upcoming
            </div>
            {upcoming.map((event) => (
              <div
                key={event.id}
                className="rounded-xl border overflow-hidden"
                style={{
                  borderColor: "var(--border-hairline)",
                  backgroundColor: "var(--bg-surface)",
                }}
              >
                <div className="flex items-center gap-2 pr-3">
                  <button
                    type="button"
                    onClick={() => void handleSelectEvent(event)}
                    className="flex-1 min-w-0 text-left px-3.5 py-2.5 cursor-pointer"
                    aria-expanded={selectedEventId === event.id}
                  >
                    <span className="block text-[13.5px] font-medium truncate">{event.title}</span>
                    <span className="block text-[12px] mt-0.5 truncate" style={{ color: "var(--ink-secondary)" }}>
                      {formatEventWhen(event.startAt)}
                      {event.attendees.length > 0
                        ? ` · ${event.attendees.map(attendeeDisplayName).join(", ")}`
                        : ""}
                    </span>
                  </button>
                  {onPrepCalendarEvent && (
                    <button
                      type="button"
                      onClick={() => void onPrepCalendarEvent(event.id)}
                      aria-label={`Prep note for ${event.title}`}
                      className="px-2.5 py-1 rounded-md border text-[12px] font-medium whitespace-nowrap shrink-0 cursor-pointer"
                      style={{
                        backgroundColor: "var(--bg-canvas)",
                        borderColor: "var(--border-strong)",
                        color: "var(--accent)",
                      }}
                    >
                      Prep note
                    </button>
                  )}
                </div>
                {selectedEventId === event.id && (
                  <div
                    className="px-3.5 py-2.5 border-t text-[12.5px]"
                    style={{ borderColor: "var(--border-hairline)" }}
                  >
                    {briefLoading ? (
                      <span style={{ color: "var(--ink-secondary)" }}>Looking for the last related meeting...</span>
                    ) : brief ? (
                      <div className="space-y-1.5">
                        <div style={{ color: "var(--ink-secondary)" }}>
                          Last time:{" "}
                          <span className="font-medium" style={{ color: "var(--ink-primary)" }}>
                            {brief.meeting.title}
                          </span>{" "}
                          ({new Date(brief.meeting.createdAt).toLocaleDateString()})
                        </div>
                        {brief.openActionItems.length > 0 ? (
                          <ul className="m-0 pl-4 space-y-0.5" style={{ color: "var(--ink-secondary)" }}>
                            {brief.openActionItems.slice(0, 5).map((item) => (
                              <li key={item.id}>
                                {item.ownerName ? `${item.ownerName}: ` : ""}
                                {item.title}
                                {item.dueDate ? ` (due ${item.dueDate})` : ""}
                              </li>
                            ))}
                          </ul>
                        ) : (
                          <div style={{ color: "var(--ink-muted)" }}>No open action items from last time.</div>
                        )}
                        {onOpenMeeting && (
                          <button
                            type="button"
                            onClick={() => onOpenMeeting(brief.meeting.id)}
                            className="px-2.5 py-1 rounded-md text-[12.5px] font-medium cursor-pointer"
                            style={{ backgroundColor: "var(--accent)", color: "var(--accent-ink)" }}
                          >
                            Open last meeting
                          </button>
                        )}
                      </div>
                    ) : (
                      <span style={{ color: "var(--ink-muted)" }}>
                        No earlier meeting with these attendees yet.
                      </span>
                    )}
                  </div>
                )}
              </div>
            ))}
          </div>
        )}
      </div>
    </main>
  );
};
