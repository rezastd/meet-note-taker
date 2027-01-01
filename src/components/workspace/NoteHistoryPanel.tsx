import React, { useEffect, useState } from "react";
import { History, RotateCcw, X } from "lucide-react";
import type { NoteRevision, Template } from "../../types";
import { MarkdownWithTimestamps } from "../MarkdownWithTimestamps";

interface NoteHistoryPanelProps {
  revisions: NoteRevision[];
  templates: Template[];
  isRestoring?: boolean;
  onRestore: (revisionId: string) => Promise<void>;
  onJumpToTimestamp: (seconds: number) => void;
}

function formatRevisionTime(iso: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso;
  return date.toLocaleString(undefined, {
    month: "short",
    day: "numeric",
    hour: "numeric",
    minute: "2-digit",
  });
}

function sourceLabel(source: string): string {
  if (source === "before_restore") return "Before restore";
  return "Before enhance";
}

export const NoteHistoryPanel: React.FC<NoteHistoryPanelProps> = ({
  revisions,
  templates,
  isRestoring = false,
  onRestore,
  onJumpToTimestamp,
}) => {
  const [open, setOpen] = useState(false);
  const [previewId, setPreviewId] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    if (previewId && !revisions.some((r) => r.id === previewId)) {
      setPreviewId(revisions[0]?.id ?? null);
    } else if (!previewId && revisions.length > 0) {
      setPreviewId(revisions[0].id);
    }
  }, [open, previewId, revisions]);

  useEffect(() => {
    if (!open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOpen(false);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [open]);

  if (revisions.length === 0) return null;

  const templateNames = new Map(templates.map((t) => [t.id, t.name]));
  const selected = revisions.find((r) => r.id === previewId) ?? revisions[0];

  return (
    <div className={open ? "w-full" : "relative"}>
      <div className={open ? "flex justify-end" : ""}>
        <button
          type="button"
          aria-expanded={open}
          onClick={() => setOpen((v) => !v)}
          className="inline-flex items-center gap-1.5 text-[12.5px] px-2.5 py-1 rounded-md border cursor-pointer focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-[var(--accent)]"
          style={{
            borderColor: open ? "var(--accent)" : "var(--border-hairline)",
            backgroundColor: open ? "var(--accent-subtle)" : "transparent",
            color: open ? "var(--accent)" : "var(--ink-secondary)",
          }}
        >
          <History className="w-3.5 h-3.5" aria-hidden="true" />
          History
          <span
            className="font-mono-time text-[11px] px-1 rounded-full"
            style={{
              backgroundColor: "var(--bg-active)",
              color: "var(--ink-primary)",
            }}
          >
            {revisions.length}
          </span>
        </button>
      </div>

      {open && (
        <div
          className="mt-2 mb-4 rounded-xl border overflow-hidden"
          style={{
            backgroundColor: "var(--bg-sidebar)",
            borderColor: "var(--border-hairline)",
          }}
        >
          <div
            className="px-3.5 py-2 border-b flex items-center justify-between gap-2"
            style={{ borderColor: "var(--border-hairline)" }}
          >
            <span className="text-[12.5px] font-medium" style={{ color: "var(--ink-primary)" }}>
              Enhanced note snapshots
            </span>
            <button
              type="button"
              onClick={() => setOpen(false)}
              aria-label="Close note history"
              className="p-1 rounded-md cursor-pointer focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-[var(--accent)]"
              style={{ color: "var(--ink-muted)" }}
            >
              <X className="w-3.5 h-3.5" aria-hidden="true" />
            </button>
          </div>

          <div className="grid grid-cols-1 @[640px]/workspace:grid-cols-[240px_1fr]">
            <ul
              className="m-0 p-2 list-none space-y-1 max-h-64 overflow-y-auto border-b @[640px]/workspace:border-b-0 @[640px]/workspace:border-r"
              style={{ borderColor: "var(--border-hairline)" }}
            >
              {revisions.map((rev) => {
                const isSelected = selected?.id === rev.id;
                const timeLabel = formatRevisionTime(rev.createdAt);
                const tplName = templateNames.get(rev.templateId) ?? rev.templateId;
                return (
                  <li
                    key={rev.id}
                    className="rounded-lg border p-2 space-y-1.5"
                    style={{
                      backgroundColor: isSelected ? "var(--bg-surface)" : "transparent",
                      borderColor: isSelected ? "var(--accent)" : "var(--border-hairline)",
                    }}
                  >
                    <div className="flex items-center justify-between gap-1 text-[11.5px]">
                      <span className="font-mono-time" style={{ color: "var(--ink-primary)" }}>
                        {timeLabel}
                      </span>
                      <span
                        className="text-[10.5px] px-1.5 py-0.5 rounded-full"
                        style={{
                          backgroundColor: "var(--bg-active)",
                          color: "var(--ink-secondary)",
                        }}
                      >
                        {sourceLabel(rev.source)}
                      </span>
                    </div>
                    <div className="text-[11px] truncate" style={{ color: "var(--ink-muted)" }}>
                      {tplName}
                    </div>
                    <div className="flex items-center gap-1.5 pt-0.5">
                      <button
                        type="button"
                        aria-label={`Preview snapshot from ${timeLabel}`}
                        aria-pressed={isSelected}
                        onClick={() => setPreviewId(rev.id)}
                        className="text-[11.5px] px-2 py-0.5 rounded-md border cursor-pointer focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-[var(--accent)]"
                        style={{
                          backgroundColor: isSelected ? "var(--accent-subtle)" : "var(--bg-canvas)",
                          borderColor: isSelected ? "var(--accent)" : "var(--border-hairline)",
                          color: isSelected ? "var(--accent)" : "var(--ink-primary)",
                        }}
                      >
                        Preview
                      </button>
                      <button
                        type="button"
                        disabled={isRestoring}
                        aria-label={`Restore snapshot from ${timeLabel}`}
                        onClick={() => {
                          void onRestore(rev.id).then(() => setOpen(false));
                        }}
                        className="inline-flex items-center gap-1 text-[11.5px] px-2 py-0.5 rounded-md cursor-pointer disabled:opacity-50 focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-[var(--accent)]"
                        style={{
                          backgroundColor: "var(--accent)",
                          color: "var(--accent-ink)",
                        }}
                      >
                        <RotateCcw className="w-3 h-3" aria-hidden="true" />
                        Restore
                      </button>
                    </div>
                  </li>
                );
              })}
            </ul>

            {selected && (
              <div
                className="p-3.5 max-h-64 overflow-y-auto"
                style={{ backgroundColor: "var(--bg-canvas)" }}
              >
                <MarkdownWithTimestamps
                  content={selected.content}
                  onTimestampClick={onJumpToTimestamp}
                  className="folio-markdown text-[13.5px]"
                />
              </div>
            )}
          </div>
        </div>
      )}
    </div>
  );
};
