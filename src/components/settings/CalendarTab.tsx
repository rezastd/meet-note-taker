import React, { useEffect, useState } from "react";
import { RefreshCw, X } from "lucide-react";
import type { AppSettings, CalendarEvent } from "../../types";
import { api, attendeeDisplayName } from "../../lib";
import { INPUT_STYLE } from "./constants";

interface CalendarTabProps {
  form: AppSettings;
  onChangeForm?: React.Dispatch<React.SetStateAction<AppSettings>>;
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

function sourceBadgeLabel(source: string): string {
  switch (source) {
    case "google":
      return "Google";
    case "microsoft":
      return "Microsoft";
    case "ics_url":
      return "Subscribed";
    default:
      return "File";
  }
}

/**
 * Calendar sources: Google & Microsoft OAuth 2.0 PKCE sync, one-off .ics file
 * imports, and an optional secret subscription URL (stored in the OS keychain,
 * refreshed at startup and every 6 hours). Lists upcoming events for the next 14 days.
 */
export const CalendarTab: React.FC<CalendarTabProps> = ({
  form,
  onChangeForm,
  onPickCalendarFile,
  onCalendarChanged,
}) => {
  const [events, setEvents] = useState<CalendarEvent[]>([]);
  const [urlInput, setUrlInput] = useState("");
  const [googleClientId, setGoogleClientId] = useState(form.calendarGoogleClientId);
  const [googleClientSecret, setGoogleClientSecret] = useState("");
  const [msClientId, setMsClientId] = useState(form.calendarMsClientId);
  const [clearGoogleOnDisconnect, setClearGoogleOnDisconnect] = useState(false);
  const [clearMsOnDisconnect, setClearMsOnDisconnect] = useState(false);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [message, setMessage] = useState<string | null>(null);

  useEffect(() => {
    setGoogleClientId(form.calendarGoogleClientId);
    setMsClientId(form.calendarMsClientId);
  }, [form.calendarGoogleClientId, form.calendarMsClientId]);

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

  const handleOauthConnect = async (provider: "google" | "microsoft") => {
    setBusy(`connect-${provider}`);
    setError(null);
    setMessage(null);
    try {
      const result = await api.connectCalendarOauth(
        provider,
        provider === "google" ? googleClientId : msClientId,
        provider === "google" ? googleClientSecret : undefined
      );
      if (provider === "google") setGoogleClientSecret("");
      const label = provider === "google" ? "Google Calendar" : "Microsoft Calendar";
      setMessage(
        `${label} connected${result.account ? ` (${result.account})` : ""}. ${result.syncedEvents} events synced.`
      );
      await notifyChanged();
    } catch (err) {
      setError(errorText(err));
    } finally {
      setBusy(null);
    }
  };

  const handleOauthSync = async (provider: "google" | "microsoft") => {
    setBusy(`sync-${provider}`);
    setError(null);
    setMessage(null);
    try {
      const count = await api.syncCalendarOauth(provider);
      const label = provider === "google" ? "Google Calendar" : "Microsoft Calendar";
      setMessage(`${label} synced: ${count} events.`);
      await loadEvents();
    } catch (err) {
      setError(errorText(err));
    } finally {
      setBusy(null);
    }
  };

  const handleOauthDisconnect = async (provider: "google" | "microsoft") => {
    const clearEvents =
      provider === "google" ? clearGoogleOnDisconnect : clearMsOnDisconnect;
    setBusy(`disconnect-${provider}`);
    setError(null);
    setMessage(null);
    try {
      const removed = await api.disconnectCalendarOauth(provider, clearEvents);
      const label = provider === "google" ? "Google Calendar" : "Microsoft Calendar";
      setMessage(
        clearEvents
          ? `${label} disconnected (${removed} cached events removed).`
          : `${label} disconnected.`
      );
      await notifyChanged();
    } catch (err) {
      setError(errorText(err));
    } finally {
      setBusy(null);
    }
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
      <section className="space-y-3">
        <div className="text-[13px] font-medium">Direct Calendar Sync (OAuth 2.0 PKCE)</div>
        <p className="text-[12.5px] m-0" style={{ color: "var(--ink-secondary)" }}>
          Tokens live exclusively in your OS keychain and sync every 6 hours while Strict
          Local-Only Mode is off.
        </p>

        <div
          className="p-3.5 rounded-xl border space-y-2.5"
          style={{
            backgroundColor: "var(--bg-surface)",
            borderColor: "var(--border-hairline)",
          }}
        >
          <div className="flex items-center justify-between gap-2">
            <span className="text-[13px] font-medium">Google Calendar</span>
            {form.calendarGoogleConnected && (
              <span
                className="text-[11px] font-medium px-2 py-0.5 rounded-full"
                style={{ backgroundColor: "var(--accent-subtle)", color: "var(--accent)" }}
              >
                {form.calendarGoogleAccount || "Connected"}
              </span>
            )}
          </div>

          <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
            <div className="space-y-1 text-[12px]">
              <label htmlFor="google-client-id" style={{ color: "var(--ink-secondary)" }}>
                OAuth Client ID
              </label>
              <input
                id="google-client-id"
                type="text"
                value={googleClientId}
                onChange={(e) => {
                  const val = e.target.value;
                  setGoogleClientId(val);
                  onChangeForm?.((f) => ({ ...f, calendarGoogleClientId: val }));
                }}
                placeholder="123456.apps.googleusercontent.com"
                autoCorrect="off"
                autoCapitalize="none"
                spellCheck={false}
                className="w-full px-2.5 py-1.5 rounded-lg border outline-none text-[12.5px]"
                style={INPUT_STYLE}
              />
            </div>
            <div className="space-y-1 text-[12px]">
              <label htmlFor="google-client-secret" style={{ color: "var(--ink-secondary)" }}>
                Client Secret (optional{form.calendarGoogleHasSecret ? " — saved" : ""})
              </label>
              <input
                id="google-client-secret"
                type="password"
                value={googleClientSecret}
                onChange={(e) => setGoogleClientSecret(e.target.value)}
                placeholder={form.calendarGoogleHasSecret ? "••••••••" : "OS keychain only"}
                className="w-full px-2.5 py-1.5 rounded-lg border outline-none text-[12.5px]"
                style={INPUT_STYLE}
              />
            </div>
          </div>

          <details className="text-[12px]" style={{ color: "var(--ink-secondary)" }}>
            <summary className="cursor-pointer select-none font-medium">
              Google Cloud setup steps
            </summary>
            <ol className="m-0 mt-1.5 pl-4 space-y-1">
              <li>Enable the Google Calendar API in Google Cloud Console.</li>
              <li>
                Create an OAuth 2.0 Client ID of type <strong>Desktop app</strong> (supports
                loopback redirects on <code>http://127.0.0.1</code>).
              </li>
              <li>
                Paste the Client ID (and optional Client Secret for confidential Desktop clients)
                above.
              </li>
            </ol>
          </details>

          <div className="flex flex-wrap items-center gap-2 pt-0.5">
            {form.calendarGoogleConnected ? (
              <>
                <button
                  type="button"
                  onClick={() => void handleOauthSync("google")}
                  disabled={busy !== null}
                  className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg border text-[12.5px] cursor-pointer disabled:opacity-60"
                  style={{
                    backgroundColor: "var(--bg-canvas)",
                    borderColor: "var(--border-hairline)",
                    color: "var(--ink-primary)",
                  }}
                >
                  <RefreshCw className={`w-3.5 h-3.5 ${busy === "sync-google" ? "animate-spin" : ""}`} />
                  {busy === "sync-google" ? "Syncing..." : "Sync Google now"}
                </button>
                <button
                  type="button"
                  onClick={() => void handleOauthDisconnect("google")}
                  disabled={busy !== null}
                  className="px-3 py-1.5 rounded-lg border text-[12.5px] cursor-pointer disabled:opacity-60"
                  style={{
                    backgroundColor: "var(--bg-canvas)",
                    borderColor: "var(--border-hairline)",
                    color: "var(--recording)",
                  }}
                >
                  Disconnect Google
                </button>
                <label className="flex items-center gap-1.5 text-[11.5px] cursor-pointer">
                  <input
                    type="checkbox"
                    checked={clearGoogleOnDisconnect}
                    onChange={(e) => setClearGoogleOnDisconnect(e.target.checked)}
                  />
                  Remove cached Google events
                </label>
              </>
            ) : (
              <button
                type="button"
                onClick={() => void handleOauthConnect("google")}
                disabled={busy !== null}
                className="px-3 py-1.5 rounded-lg text-[12.5px] font-medium cursor-pointer disabled:opacity-60"
                style={{ backgroundColor: "var(--accent)", color: "var(--accent-ink)" }}
              >
                {busy === "connect-google" ? "Waiting for browser..." : "Connect Google Calendar"}
              </button>
            )}
          </div>
        </div>

        <div
          className="p-3.5 rounded-xl border space-y-2.5"
          style={{
            backgroundColor: "var(--bg-surface)",
            borderColor: "var(--border-hairline)",
          }}
        >
          <div className="flex items-center justify-between gap-2">
            <span className="text-[13px] font-medium">Microsoft Calendar (Outlook / 365)</span>
            {form.calendarMsConnected && (
              <span
                className="text-[11px] font-medium px-2 py-0.5 rounded-full"
                style={{ backgroundColor: "var(--accent-subtle)", color: "var(--accent)" }}
              >
                {form.calendarMsAccount || "Connected"}
              </span>
            )}
          </div>

          <div className="space-y-1 text-[12px]">
            <label htmlFor="ms-client-id" style={{ color: "var(--ink-secondary)" }}>
              Application (Client) ID
            </label>
            <input
              id="ms-client-id"
              type="text"
              value={msClientId}
              onChange={(e) => {
                const val = e.target.value;
                setMsClientId(val);
                onChangeForm?.((f) => ({ ...f, calendarMsClientId: val }));
              }}
              placeholder="00000000-0000-0000-0000-000000000000"
              autoCorrect="off"
              autoCapitalize="none"
              spellCheck={false}
              className="w-full px-2.5 py-1.5 rounded-lg border outline-none text-[12.5px]"
              style={INPUT_STYLE}
            />
          </div>

          <details className="text-[12px]" style={{ color: "var(--ink-secondary)" }}>
            <summary className="cursor-pointer select-none font-medium">
              Microsoft Entra setup steps
            </summary>
            <ol className="m-0 mt-1.5 pl-4 space-y-1">
              <li>Register a public client app in Microsoft Entra ID.</li>
              <li>
                Add a <strong>Mobile and desktop applications</strong> redirect URI:{" "}
                <code>http://127.0.0.1</code>.
              </li>
              <li>
                Grant delegated permissions: <code>Calendars.Read</code>, <code>User.Read</code>,
                and <code>offline_access</code>.
              </li>
            </ol>
          </details>

          <div className="flex flex-wrap items-center gap-2 pt-0.5">
            {form.calendarMsConnected ? (
              <>
                <button
                  type="button"
                  onClick={() => void handleOauthSync("microsoft")}
                  disabled={busy !== null}
                  className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg border text-[12.5px] cursor-pointer disabled:opacity-60"
                  style={{
                    backgroundColor: "var(--bg-canvas)",
                    borderColor: "var(--border-hairline)",
                    color: "var(--ink-primary)",
                  }}
                >
                  <RefreshCw className={`w-3.5 h-3.5 ${busy === "sync-microsoft" ? "animate-spin" : ""}`} />
                  {busy === "sync-microsoft" ? "Syncing..." : "Sync Microsoft now"}
                </button>
                <button
                  type="button"
                  onClick={() => void handleOauthDisconnect("microsoft")}
                  disabled={busy !== null}
                  className="px-3 py-1.5 rounded-lg border text-[12.5px] cursor-pointer disabled:opacity-60"
                  style={{
                    backgroundColor: "var(--bg-canvas)",
                    borderColor: "var(--border-hairline)",
                    color: "var(--recording)",
                  }}
                >
                  Disconnect Microsoft
                </button>
                <label className="flex items-center gap-1.5 text-[11.5px] cursor-pointer">
                  <input
                    type="checkbox"
                    checked={clearMsOnDisconnect}
                    onChange={(e) => setClearMsOnDisconnect(e.target.checked)}
                  />
                  Remove cached Microsoft events
                </label>
              </>
            ) : (
              <button
                type="button"
                onClick={() => void handleOauthConnect("microsoft")}
                disabled={busy !== null}
                className="px-3 py-1.5 rounded-lg text-[12.5px] font-medium cursor-pointer disabled:opacity-60"
                style={{ backgroundColor: "var(--accent)", color: "var(--accent-ink)" }}
              >
                {busy === "connect-microsoft"
                  ? "Waiting for browser..."
                  : "Connect Microsoft Calendar"}
              </button>
            )}
          </div>
        </div>
      </section>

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
            No upcoming events. Connect Google or Microsoft Calendar, import an .ics file,
            or subscribe to a calendar URL above.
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
                      {event.attendees.map(attendeeDisplayName).join(", ")}
                    </div>
                  )}
                </div>
                <span
                  className="text-[10.5px] font-medium px-1.5 py-0.5 rounded-full shrink-0"
                  style={{ backgroundColor: "var(--bg-active)", color: "var(--ink-secondary)" }}
                >
                  {sourceBadgeLabel(event.source)}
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
