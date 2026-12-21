import React, { useEffect, useState } from "react";
import { RefreshCw, X } from "lucide-react";
import type { AppSettings, CalendarEvent } from "../../types";
import { api } from "../../lib";
import { INPUT_STYLE } from "./constants";

interface CalendarTabProps {
  form: AppSettings;
  onPickCalendarFile?: () => Promise<string | null>;
  onCalendarChanged?: () => void | Promise<void>;
}

function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function formatWhen(iso: string): string {
  return new Date(iso).toLocaleString([], {
    weekday: "short",
    month: "short",
    day: "numeric",
    hour: "numeric",
    minute: "2-digit",
  });
}

/**
 * Calendar sources: one-off .ics file imports plus an optional secret
 * subscription URL (stored in the OS keychain, refreshed at startup and
 * every 6 hours). Lists upcoming events for the next 14 days.
 */
export const CalendarTab: React.FC<CalendarTabProps> = ({
  form,
  onPickCalendarFile,
  onCalendarChanged,
}) => {
  const [events, setEvents] = useState<CalendarEvent[]>([]);
  const [urlInput, setUrlInput] = useState("");
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [message, setMessage] = useState<string | null>(null);

  const loadEvents = async () => {
    try {
      setEvents(await api.listCalendarEvents());
    } catch (err) {
      setError(errorText(err));
    }
  };

  useEffect(() => {
    void loadEvents();
  }, []);

  const notifyChanged = async () => {
    await onCalendarChanged?.();
    await loadEvents();
  };

  const handleImportFile = async () => {
    if (!onPickCalendarFile) return;
    const picked = await onPickCalendarFile();
    if (!picked) return;
    setBusy("import");
    setError(null);
    setMessage(null);
    try {
      const count = await api.importCalendarFile(picked);
      setMessage(`Imported ${count} events.`);
      await notifyChanged();
    } catch (err) {
      setError(errorText(err));
    } finally {
      setBusy(null);
    }
  };

  const handleSaveUrl = async () => {
    setBusy("url");
    setError(null);
    setMessage(null);
    try {
      const stored = await api.setCalendarIcsUrl(urlInput.trim() ? urlInput.trim() : null);
      setMessage(stored ? "Subscription saved. Refreshing now..." : "Subscription removed.");
      setUrlInput("");
      await notifyChanged();
      if (stored) {
        const count = await api.refreshCalendarIcsUrl();
        setMessage(`Subscription saved. ${count} events imported.`);
        await loadEvents();
      }
    } catch (err) {
      setError(errorText(err));
    } finally {
      setBusy(null);
    }
  };

  const handleRefresh = async () => {
    setBusy("refresh");
    setError(null);
    setMessage(null);
    try {
      const count = await api.refreshCalendarIcsUrl();
      setMessage(`Refreshed: ${count} events imported.`);
      await loadEvents();
    } catch (err) {
      setError(errorText(err));
    } finally {
      setBusy(null);
    }
  };

  const handleDelete = async (event: CalendarEvent) => {
    setError(null);
    try {
      await api.deleteCalendarEvent(event.id);
      setEvents((current) => current.filter((e) => e.id !== event.id));
    } catch (err) {
      setError(errorText(err));
    }
  };

  return (
    <div className="space-y-4">
      <section className="space-y-2">
        <div className="text-[13px] font-medium">Import calendar file</div>
        <p className="text-[12.5px] m-0" style={{ color: "var(--ink-secondary)" }}>
          Import an .ics export from Google Calendar, Outlook, or Apple
          Calendar. Recording a meeting during an event auto-titles it and
          links the event for attendee speaker hints.
        </p>
        <button
          type="button"
          onClick={() => void handleImportFile()}
          disabled={busy !== null}
          className="px-3 py-1.5 rounded-lg text-[13px] font-medium cursor-pointer disabled:opacity-60"
          style={{ backgroundColor: "var(--accent)", color: "var(--accent-ink)" }}
        >
          {busy === "import" ? "Importing..." : "Import .ics file..."}
        </button>
      </section>

      <section className="space-y-2">
        <div className="text-[13px] font-medium">Subscription URL</div>
        <p className="text-[12.5px] m-0" style={{ color: "var(--ink-secondary)" }}>
          Secret iCal address (Google Calendar settings → “Secret address”).
          Stored in your OS keychain and refreshed at startup and every 6
          hours. Blocked while Strict Local-Only Mode is on.
        </p>
        <div className="flex gap-2">
          <input
            type="text"
            value={urlInput}
            placeholder={
              form.calendarHasIcsUrl
                ? "Subscription active — paste a new URL to replace"
                : "https://calendar.google.com/calendar/ical/.../basic.ics"
            }
            onChange={(e) => setUrlInput(e.target.value)}
            className="flex-1 min-w-0 px-3 py-2 rounded-lg border outline-none text-[13px]"
            style={INPUT_STYLE}
          />
          <button
            type="button"
            onClick={() => void handleSaveUrl()}
            disabled={busy !== null}
            className="px-3 py-2 rounded-lg border text-[13px] cursor-pointer shrink-0 disabled:opacity-60"
            style={{
              backgroundColor: "var(--bg-surface)",
              borderColor: "var(--border-hairline)",
              color: "var(--ink-primary)",
            }}
          >
            {busy === "url" ? "Saving..." : "Save"}
          </button>
          <button
            type="button"
            onClick={() => void handleRefresh()}
            disabled={busy !== null || !form.calendarHasIcsUrl}
            title="Refresh subscription now"
            aria-label="Refresh subscription now"
            className="p-2 rounded-lg border cursor-pointer shrink-0 disabled:opacity-50"
            style={{
              backgroundColor: "var(--bg-surface)",
              borderColor: "var(--border-hairline)",
              color: "var(--ink-secondary)",
            }}
          >
            <RefreshCw className="w-4 h-4" />
          </button>
        </div>
        {form.calendarHasIcsUrl && (
          <p className="text-[12px] m-0" style={{ color: "var(--ink-muted)" }}>
            A subscription URL is saved. Saving an empty URL removes it.
          </p>
        )}
      </section>

      {message && (
        <p className="text-[12.5px] m-0" style={{ color: "var(--accent)" }}>
          {message}
        </p>
      )}
      {error && (
        <p className="text-[12.5px] m-0" style={{ color: "var(--recording)" }}>
          {error}
        </p>
      )}

      <section className="space-y-2">
        <div className="text-[13px] font-medium">Upcoming (next 14 days)</div>
        {events.length === 0 ? (
          <p className="text-[12.5px] m-0" style={{ color: "var(--ink-secondary)" }}>
            No upcoming events. Import an .ics file or subscribe to a
            calendar URL above.
          </p>
        ) : (
          <ul className="space-y-2">
            {events.map((event) => (
              <li
                key={event.id}
                className="flex items-start gap-2 px-3 py-2 rounded-lg border"
                style={{
                  borderColor: "var(--border-hairline)",
                  backgroundColor: "var(--bg-surface)",
                }}
              >
                <div className="flex-1 min-w-0">
                  <div className="text-[13px] font-medium truncate">{event.title}</div>
                  <div className="text-[12px]" style={{ color: "var(--ink-secondary)" }}>
                    {formatWhen(event.startAt)} – {formatWhen(event.endAt)}
                    {event.location ? ` · ${event.location}` : ""}
                  </div>
                  {event.attendees.length > 0 && (
                    <div
                      className="text-[12px] truncate"
                      style={{ color: "var(--ink-muted)" }}
                    >
                      {event.attendees.join(", ")}
                    </div>
                  )}
                </div>
                <span
                  className="text-[10.5px] font-medium px-1.5 py-0.5 rounded-full shrink-0"
                  style={{ backgroundColor: "var(--bg-active)", color: "var(--ink-secondary)" }}
                >
                  {event.source === "ics_url" ? "Subscribed" : "File"}
                </span>
                <button
                  type="button"
                  onClick={() => void handleDelete(event)}
                  aria-label={`Remove ${event.title}`}
                  title="Remove event"
                  className="p-0.5 rounded cursor-pointer shrink-0"
                  style={{ color: "var(--ink-muted)" }}
                >
                  <X className="w-3.5 h-3.5" />
                </button>
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
};
