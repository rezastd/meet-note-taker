import React, { useId, useState } from "react";
import { Check, Edit2, Star, Trash2, X } from "lucide-react";
import type { MeetingBookmark } from "../../types";
import { formatMs } from "./transcriptUtils";

interface KeyMomentsSectionProps {
  bookmarks: MeetingBookmark[];
  onSeekAudio: (seconds: number) => void;
  onUpdateBookmark?: (id: string, label: string) => Promise<void>;
  onDeleteBookmark?: (id: string) => Promise<void>;
}

export const KeyMomentsSection: React.FC<KeyMomentsSectionProps> = ({
  bookmarks,
  onSeekAudio,
  onUpdateBookmark,
  onDeleteBookmark,
}) => {
  const [editingId, setEditingId] = useState<string | null>(null);
  const [labelDraft, setLabelDraft] = useState("");
  const [busy, setBusy] = useState(false);
  const editInputId = useId();

  if (bookmarks.length === 0) return null;

  const startEdit = (bm: MeetingBookmark) => {
    setEditingId(bm.id);
    setLabelDraft(bm.label);
  };

  const commitEdit = async (e: React.FormEvent, id: string) => {
    e.preventDefault();
    if (!onUpdateBookmark || busy) return;
    setBusy(true);
    try {
      await onUpdateBookmark(id, labelDraft.trim());
      setEditingId(null);
    } finally {
      setBusy(false);
    }
  };

  return (
    <details
      className="px-3.5 py-2 border-b text-[12px]"
      style={{
        borderColor: "var(--border-hairline)",
        backgroundColor: "var(--bg-sidebar)",
      }}
    >
      <summary
        className="cursor-pointer select-none font-medium py-0.5 flex items-center gap-1.5 list-none focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-[var(--accent)] rounded"
        style={{ color: "var(--ink-secondary)" }}
      >
        <Star className="w-3.5 h-3.5 shrink-0" style={{ color: "var(--warning)" }} aria-hidden="true" />
        <span>Key moments ({bookmarks.length})</span>
      </summary>

      <ul className="m-0 pt-2 pb-1 list-none space-y-1.5">
        {bookmarks.map((bm) => {
          const tsLabel = formatMs(bm.timestampMs);
          if (editingId === bm.id && onUpdateBookmark) {
            return (
              <li key={bm.id}>
                <form
                  onSubmit={(e) => void commitEdit(e, bm.id)}
                  className="flex items-center gap-1"
                >
                  <label htmlFor={editInputId} className="sr-only">
                    Bookmark label
                  </label>
                  <input
                    id={editInputId}
                    type="text"
                    autoFocus
                    maxLength={160}
                    value={labelDraft}
                    onChange={(e) => setLabelDraft(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter" && (e.nativeEvent.isComposing || e.keyCode === 229)) {
                        e.preventDefault();
                      } else if (e.key === "Escape") {
                        setEditingId(null);
                      }
                    }}
                    placeholder="Add label..."
                    aria-label="Bookmark label"
                    className="flex-1 min-w-0 px-2 py-0.5 rounded border text-[12px] outline-none focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-[var(--accent)]"
                    style={{
                      backgroundColor: "var(--bg-canvas)",
                      borderColor: "var(--accent)",
                      color: "var(--ink-primary)",
                    }}
                  />
                  <button
                    type="submit"
                    disabled={busy}
                    aria-label={`Save bookmark ${tsLabel}`}
                    className="p-1 rounded cursor-pointer disabled:opacity-50"
                    style={{
                      backgroundColor: "var(--accent)",
                      color: "var(--accent-ink)",
                    }}
                  >
                    <Check className="w-3 h-3" aria-hidden="true" />
                  </button>
                  <button
                    type="button"
                    onClick={() => setEditingId(null)}
                    aria-label={`Cancel editing bookmark ${tsLabel}`}
                    className="p-1 rounded cursor-pointer"
                    style={{ color: "var(--ink-muted)" }}
                  >
                    <X className="w-3 h-3" aria-hidden="true" />
                  </button>
                </form>
              </li>
            );
          }

          return (
            <li
              key={bm.id}
              className="flex items-center justify-between gap-2 px-2 py-1 rounded-md border"
              style={{
                backgroundColor: "var(--bg-canvas)",
                borderColor: "var(--border-hairline)",
              }}
            >
              <div className="flex items-center gap-1.5 min-w-0">
                <button
                  type="button"
                  onClick={() => onSeekAudio(Math.max(0, bm.timestampMs / 1000))}
                  aria-label={`Jump to bookmark ${tsLabel}`}
                  className="font-mono-time text-[11px] px-1.5 py-0.5 rounded cursor-pointer shrink-0 focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-[var(--accent)]"
                  style={{
                    backgroundColor: "var(--warning-subtle)",
                    color: "var(--warning)",
                  }}
                >
                  [{tsLabel}]
                </button>
                <span
                  className="truncate text-[12px]"
                  style={{ color: bm.label ? "var(--ink-primary)" : "var(--ink-muted)" }}
                >
                  {bm.label || "Untitled moment"}
                </span>
              </div>
              <div className="flex items-center gap-0.5 shrink-0">
                {onUpdateBookmark && (
                  <button
                    type="button"
                    aria-label={`Edit bookmark ${tsLabel}`}
                    title={`Edit bookmark ${tsLabel}`}
                    onClick={() => startEdit(bm)}
                    className="p-1 rounded cursor-pointer opacity-75 hover:opacity-100 focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-[var(--accent)]"
                    style={{ color: "var(--ink-muted)" }}
                  >
                    <Edit2 className="w-3 h-3" aria-hidden="true" />
                  </button>
                )}
                {onDeleteBookmark && (
                  <button
                    type="button"
                    aria-label={`Delete bookmark ${tsLabel}`}
                    title={`Delete bookmark ${tsLabel}`}
                    onClick={() => void onDeleteBookmark(bm.id)}
                    className="p-1 rounded cursor-pointer opacity-75 hover:opacity-100 focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-[var(--accent)]"
                    style={{ color: "var(--ink-muted)" }}
                  >
                    <Trash2 className="w-3 h-3" aria-hidden="true" />
                  </button>
                )}
              </div>
            </li>
          );
        })}
      </ul>
    </details>
  );
};
