import React, { useEffect, useMemo, useState } from "react";
import { Loader2, Mail, Plus, RefreshCw, X } from "lucide-react";
import type { EmailDraft } from "../../types";
import { api, isPlausibleEmailAddress } from "../../lib";

interface EditableRecipient {
  key: string;
  name: string;
  email: string;
}

interface EmailComposeDialogProps {
  meetingId: string;
  onClose: () => void;
  onOpened?: () => void;
}

const MAILTO_WARNING_LENGTH = 2000;

function errorText(error: unknown): string {
  const text = error instanceof Error ? error.message : String(error);
  return text.replace(/^Error:\s*/, "");
}

export const EmailComposeDialog: React.FC<EmailComposeDialogProps> = ({
  meetingId,
  onClose,
  onOpened,
}) => {
  const [draft, setDraft] = useState<EmailDraft | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [recipients, setRecipients] = useState<EditableRecipient[]>([]);
  const [subject, setSubject] = useState("");
  const [body, setBody] = useState("");
  const [newEmail, setNewEmail] = useState("");
  const [notionUrl, setNotionUrl] = useState<string | null>(null);
  const [notionTargetId, setNotionTargetId] = useState<string | null>(null);
  const [syncingNotion, setSyncingNotion] = useState(false);
  const [syncError, setSyncError] = useState<string | null>(null);
  const [opening, setOpening] = useState(false);
  const [openError, setOpenError] = useState<string | null>(null);
  const [opened, setOpened] = useState(false);

  useEffect(() => {
    let cancelled = false;
    api
      .getEmailDraft(meetingId)
      .then((loaded) => {
        if (cancelled) return;
        setDraft(loaded);
        setRecipients(
          loaded.recipients.map((recipient, index) => ({
            key: `${index}`,
            name: recipient.name,
            email: recipient.email ?? "",
          }))
        );
        setSubject(loaded.subject);
        setBody(loaded.body);
        setNotionUrl(loaded.notionUrl);
        setNotionTargetId(loaded.notionTargetId);
      })
      .catch((error: unknown) => {
        if (!cancelled) setLoadError(errorText(error));
      });
    return () => {
      cancelled = true;
    };
  }, [meetingId]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [onClose]);

  const validEmails = useMemo(
    () =>
      recipients
        .map((r) => r.email.trim())
        .filter((email) => email.length > 0),
    [recipients]
  );
  const hasInvalidEmail = validEmails.some((email) => !isPlausibleEmailAddress(email));
  const mailtoLength = useMemo(() => {
    const encoded = `mailto:${validEmails.join(",")}?subject=${encodeURIComponent(
      subject
    )}&body=${encodeURIComponent(body)}`;
    return encoded.length;
  }, [validEmails, subject, body]);
  const showLengthWarning = mailtoLength > MAILTO_WARNING_LENGTH;

  const handleSyncNotion = async () => {
    if (!notionTargetId || syncingNotion) return;
    setSyncingNotion(true);
    setSyncError(null);
    try {
      const states = await api.syncMeetingNow(meetingId, notionTargetId);
      const synced = states.find(
        (s) => s.targetId === notionTargetId && s.remoteUrl
      );
      if (!synced?.remoteUrl) {
        setSyncError("Sync finished but no Notion link was returned yet.");
        return;
      }
      const url = synced.remoteUrl;
      setNotionUrl(url);
      setNotionTargetId(null);
      setBody((prev) =>
        prev.includes(url) ? prev : `${prev.trimEnd()}\n\nFull notes in Notion: ${url}`
      );
    } catch (error) {
      setSyncError(errorText(error));
    } finally {
      setSyncingNotion(false);
    }
  };

  const handleAddRecipient = () => {
    const email = newEmail.trim();
    if (!isPlausibleEmailAddress(email)) return;
    if (
      recipients.some(
        (r) => r.email.trim().toLowerCase() === email.toLowerCase()
      )
    ) {
      setNewEmail("");
      return;
    }
    setRecipients((prev) => [
      ...prev,
      { key: `added-${prev.length}-${email}`, name: "", email },
    ]);
    setNewEmail("");
  };

  const handleOpenInMailApp = async () => {
    if (opening || hasInvalidEmail) return;
    setOpening(true);
    setOpenError(null);
    try {
      await api.openMailDraft(validEmails, subject, body);
      setOpened(true);
      onOpened?.();
    } catch (error) {
      setOpenError(errorText(error));
    } finally {
      setOpening(false);
    }
  };

  const noticeStyle: React.CSSProperties = {
    backgroundColor: "var(--accent-subtle)",
    borderColor: "var(--border-hairline)",
    color: "var(--ink-primary)",
  };
  const inputStyle: React.CSSProperties = {
    backgroundColor: "var(--bg-surface)",
    borderColor: "var(--border-hairline)",
    color: "var(--ink-primary)",
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center p-4 bg-black/45 backdrop-blur-[2px]"
      onClick={onClose}
      role="dialog"
      aria-modal="true"
      aria-labelledby="email-compose-title"
    >
      <div
        className="w-full max-w-2xl max-h-[90vh] flex flex-col rounded-2xl border overflow-hidden"
        style={{
          backgroundColor: "var(--bg-canvas)",
          borderColor: "var(--border-hairline)",
          boxShadow: "var(--shadow-modal)",
        }}
        onClick={(e) => e.stopPropagation()}
      >
        <div
          className="px-5 py-4 border-b flex items-center justify-between gap-3 shrink-0"
          style={{ borderColor: "var(--border-hairline)" }}
        >
          <h2
            id="email-compose-title"
            className="font-serif-display text-[19px] font-medium m-0 truncate"
          >
            Email summary
          </h2>
          <button
            type="button"
            onClick={onClose}
            aria-label="Close dialog"
            className="p-1 rounded-lg cursor-pointer shrink-0"
            style={{ color: "var(--ink-secondary)" }}
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="px-5 py-4 overflow-y-auto">
          {opened ? (
            <div className="space-y-2">
              <p className="text-[14px] font-medium m-0" style={{ color: "var(--ink-primary)" }}>
                Draft opened in your mail app
              </p>
              <p className="text-[13.5px] leading-relaxed m-0" style={{ color: "var(--ink-secondary)" }}>
                Review and send it from there — Folio doesn’t send mail itself.
              </p>
            </div>
          ) : loadError ? (
            <p className="text-[13.5px] m-0" style={{ color: "var(--recording)" }} role="alert">
              {loadError}
            </p>
          ) : !draft ? (
            <p
              className="text-[13.5px] m-0 flex items-center gap-2"
              style={{ color: "var(--ink-secondary)" }}
            >
              <Loader2 className="w-4 h-4 animate-spin" aria-hidden="true" />
              Preparing the draft…
            </p>
          ) : (
            <div className="space-y-4">
              {draft.localOnly && (
                <div
                  role="note"
                  className="rounded-lg border px-3 py-2.5 text-[13px] leading-relaxed"
                  style={noticeStyle}
                >
                  This meeting is marked Local-Only. Emailing sends this summary
                  outside Folio to the recipients below.
                </div>
              )}

              <div>
                <p
                  className="text-[12px] font-medium mb-1.5"
                  style={{ color: "var(--ink-secondary)" }}
                >
                  To
                </p>
                <div className="space-y-1.5">
                  {recipients.map((recipient) => {
                    const email = recipient.email.trim();
                    const invalid = email.length > 0 && !isPlausibleEmailAddress(email);
                    return (
                      <div key={recipient.key}>
                        <div className="flex items-center gap-2">
                          <input
                            type="text"
                            value={recipient.name}
                            onChange={(e) =>
                              setRecipients((prev) =>
                                prev.map((r) =>
                                  r.key === recipient.key
                                    ? { ...r, name: e.target.value }
                                    : r
                                )
                              )
                            }
                            aria-label="Recipient name"
                            placeholder="Name (optional)"
                            className="w-[34%] px-2.5 py-1.5 rounded-lg border text-[13px] outline-none"
                            style={inputStyle}
                          />
                          <input
                            type="email"
                            value={recipient.email}
                            onChange={(e) =>
                              setRecipients((prev) =>
                                prev.map((r) =>
                                  r.key === recipient.key
                                    ? { ...r, email: e.target.value }
                                    : r
                                )
                              )
                            }
                            aria-label="Recipient email"
                            placeholder="Add email address"
                            className="flex-1 min-w-0 px-2.5 py-1.5 rounded-lg border text-[13px] outline-none"
                            style={{
                              ...inputStyle,
                              borderColor: invalid ? "var(--recording)" : "var(--border-hairline)",
                            }}
                          />
                          <button
                            type="button"
                            aria-label={`Remove recipient ${recipient.name || recipient.email || ""}`.trim()}
                            onClick={() =>
                              setRecipients((prev) =>
                                prev.filter((r) => r.key !== recipient.key)
                              )
                            }
                            className="p-1.5 rounded-lg cursor-pointer shrink-0"
                            style={{ color: "var(--ink-secondary)" }}
                          >
                            <X className="w-3.5 h-3.5" />
                          </button>
                        </div>
                        {email.length === 0 && (
                          <p className="text-[12px] mt-1 m-0" style={{ color: "var(--ink-secondary)" }}>
                            No email on file — add one or remove this person.
                          </p>
                        )}
                        {invalid && (
                          <p className="text-[12px] mt-1 m-0" style={{ color: "var(--recording)" }}>
                            Not a valid email address.
                          </p>
                        )}
                      </div>
                    );
                  })}
                </div>
                <div className="flex items-center gap-2 mt-2">
                  <input
                    type="email"
                    value={newEmail}
                    onChange={(e) => setNewEmail(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") {
                        e.preventDefault();
                        handleAddRecipient();
                      }
                    }}
                    aria-label="New recipient email"
                    placeholder="Add another email address"
                    className="flex-1 min-w-0 px-2.5 py-1.5 rounded-lg border text-[13px] outline-none"
                    style={inputStyle}
                  />
                  <button
                    type="button"
                    onClick={handleAddRecipient}
                    disabled={!isPlausibleEmailAddress(newEmail.trim())}
                    className="inline-flex items-center gap-1 px-2.5 py-1.5 rounded-lg border text-[13px] cursor-pointer disabled:opacity-40 disabled:cursor-not-allowed shrink-0"
                    style={{
                      backgroundColor: "var(--bg-surface)",
                      borderColor: "var(--border-hairline)",
                      color: "var(--ink-primary)",
                    }}
                  >
                    <Plus className="w-3.5 h-3.5" aria-hidden="true" />
                    Add
                  </button>
                </div>
              </div>

              <div>
                <label
                  htmlFor="email-compose-subject"
                  className="block text-[12px] font-medium mb-1.5"
                  style={{ color: "var(--ink-secondary)" }}
                >
                  Subject
                </label>
                <input
                  id="email-compose-subject"
                  type="text"
                  value={subject}
                  onChange={(e) => setSubject(e.target.value)}
                  className="w-full px-2.5 py-1.5 rounded-lg border text-[13px] outline-none"
                  style={inputStyle}
                />
              </div>

              <div>
                <label
                  htmlFor="email-compose-body"
                  className="block text-[12px] font-medium mb-1.5"
                  style={{ color: "var(--ink-secondary)" }}
                >
                  Body
                </label>
                <textarea
                  id="email-compose-body"
                  value={body}
                  onChange={(e) => setBody(e.target.value)}
                  rows={12}
                  className="w-full px-2.5 py-2 rounded-lg border text-[13px] leading-relaxed outline-none resize-y"
                  style={inputStyle}
                />
                {showLengthWarning && (
                  <p
                    className="text-[12px] mt-1.5 m-0"
                    style={{ color: "var(--recording)" }}
                    aria-live="polite"
                  >
                    Long draft: about {mailtoLength} characters as a mail link. Some
                    mail apps truncate long links — consider trimming the body
                    before opening it.
                  </p>
                )}
              </div>

              {notionTargetId && !notionUrl && (
                <div
                  role="note"
                  className="rounded-lg border px-3 py-2.5 text-[13px] leading-relaxed flex flex-wrap items-center gap-2 justify-between"
                  style={noticeStyle}
                >
                  <span>
                    Notion is configured for this meeting but the page hasn’t
                    synced yet, so the draft has no Notion link.
                  </span>
                  <button
                    type="button"
                    onClick={() => void handleSyncNotion()}
                    disabled={syncingNotion}
                    className="inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg border text-[12.5px] font-medium cursor-pointer disabled:opacity-50 shrink-0"
                    style={{
                      backgroundColor: "var(--bg-surface)",
                      borderColor: "var(--border-strong)",
                      color: "var(--ink-primary)",
                    }}
                  >
                    {syncingNotion ? (
                      <Loader2 className="w-3.5 h-3.5 animate-spin" aria-hidden="true" />
                    ) : (
                      <RefreshCw className="w-3.5 h-3.5" aria-hidden="true" />
                    )}
                    Sync to Notion now
                  </button>
                </div>
              )}
              {syncError && (
                <p className="text-[12.5px] m-0" style={{ color: "var(--recording)" }} role="alert">
                  {syncError}
                </p>
              )}
              {openError && (
                <p className="text-[12.5px] m-0" style={{ color: "var(--recording)" }} role="alert">
                  {openError}
                </p>
              )}
            </div>
          )}
        </div>

        <div
          className="px-5 py-3 border-t flex items-center justify-end gap-2 shrink-0"
          style={{
            backgroundColor: "var(--bg-sidebar)",
            borderColor: "var(--border-hairline)",
          }}
        >
          <button
            type="button"
            onClick={onClose}
            className="px-3.5 py-1.5 rounded-lg border text-[13px] cursor-pointer"
            style={{
              backgroundColor: "var(--bg-surface)",
              borderColor: "var(--border-strong)",
              color: "var(--ink-secondary)",
            }}
          >
            {opened ? "Done" : "Cancel"}
          </button>
          {!opened && (
            <button
              type="button"
              autoFocus
              onClick={() => void handleOpenInMailApp()}
              disabled={!draft || opening || hasInvalidEmail}
              className="inline-flex items-center gap-1.5 px-3.5 py-1.5 rounded-lg text-[13px] font-medium cursor-pointer disabled:opacity-50 disabled:cursor-not-allowed"
              style={{ backgroundColor: "var(--accent)", color: "var(--accent-ink)" }}
            >
              {opening ? (
                <Loader2 className="w-3.5 h-3.5 animate-spin" aria-hidden="true" />
              ) : (
                <Mail className="w-3.5 h-3.5" aria-hidden="true" />
              )}
              Open in mail app
            </button>
          )}
        </div>
      </div>
    </div>
  );
};

