import React, { useEffect, useId, useRef, useState } from "react";
import { ChevronDown, Download, FileCode, FileText, Printer, Subtitles } from "lucide-react";
import type { TranscriptExportFormat } from "../../types";

interface ExportMenuProps {
  onExportMarkdown: () => void;
  onExportHtml: () => void;
  onPrintMeeting: () => void;
  onExportTranscript?: (format: TranscriptExportFormat) => void;
  hasTranscript?: boolean;
}

export const ExportMenu: React.FC<ExportMenuProps> = ({
  onExportMarkdown,
  onExportHtml,
  onPrintMeeting,
  onExportTranscript,
  hasTranscript = true,
}) => {
  const [open, setOpen] = useState(false);
  const triggerRef = useRef<HTMLButtonElement | null>(null);
  const menuRef = useRef<HTMLDivElement | null>(null);
  const containerRef = useRef<HTMLDivElement | null>(null);
  const menuId = useId();
  const openedByKeyRef = useRef(false);

  useEffect(() => {
    if (!open) return;
    if (openedByKeyRef.current) {
      openedByKeyRef.current = false;
      const first = menuRef.current?.querySelector<HTMLButtonElement>("button:not(:disabled)");
      first?.focus();
    }

    const onPointerDown = (e: MouseEvent) => {
      if (containerRef.current && !containerRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        setOpen(false);
        triggerRef.current?.focus();
      }
    };

    document.addEventListener("mousedown", onPointerDown);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("mousedown", onPointerDown);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, [open]);

  const handleMenuKeyDown = (e: React.KeyboardEvent<HTMLDivElement>) => {
    const items = Array.from(
      menuRef.current?.querySelectorAll<HTMLButtonElement>("button:not(:disabled)") ?? []
    );
    if (items.length === 0) return;
    const current = items.indexOf(document.activeElement as HTMLButtonElement);
    if (e.key === "ArrowDown") {
      e.preventDefault();
      items[(current + 1) % items.length]?.focus();
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      items[(current - 1 + items.length) % items.length]?.focus();
    } else if (e.key === "Home") {
      e.preventDefault();
      items[0]?.focus();
    } else if (e.key === "End") {
      e.preventDefault();
      items[items.length - 1]?.focus();
    } else if (e.key === "Tab") {
      setOpen(false);
    }
  };

  const runAction = (fn: () => void) => {
    setOpen(false);
    fn();
  };

  return (
    <div ref={containerRef} className="relative shrink-0">
      <button
        ref={triggerRef}
        type="button"
        aria-label="Export options"
        title="Export Markdown, HTML, Subtitles, Transcript, or Print / Save as PDF"
        aria-haspopup="menu"
        aria-expanded={open}
        aria-controls={open ? menuId : undefined}
        onClick={() => setOpen((v) => !v)}
        onKeyDown={(e) => {
          if (e.key === "ArrowDown" || e.key === "Enter" || e.key === " ") {
            if (!open) {
              openedByKeyRef.current = true;
            }
          }
          if (e.key === "ArrowDown" && !open) {
            e.preventDefault();
            setOpen(true);
          }
        }}
        className="inline-flex items-center gap-0.5 p-1.5 rounded-lg border cursor-pointer shrink-0 transition-colors"
        style={{
          borderColor: open ? "var(--accent)" : "var(--border-hairline)",
          backgroundColor: open ? "var(--bg-surface)" : "transparent",
          color: "var(--ink-secondary)",
        }}
      >
        <Download className="w-4 h-4" aria-hidden="true" />
        <ChevronDown className="w-3 h-3" aria-hidden="true" />
      </button>

      {open && (
        <div
          id={menuId}
          ref={menuRef}
          role="menu"
          aria-label="Export options"
          onKeyDown={handleMenuKeyDown}
          className="absolute right-0 mt-2 w-60 rounded-xl border p-1.5 z-40 space-y-0.5"
          style={{
            backgroundColor: "var(--bg-elevated)",
            borderColor: "var(--border-strong)",
            boxShadow: "var(--shadow-modal)",
          }}
        >
          <button
            type="button"
            role="menuitem"
            onClick={() => runAction(onExportMarkdown)}
            className="w-full flex items-center gap-2.5 px-2.5 py-2 rounded-lg text-[13px] text-left cursor-pointer hover:bg-[var(--bg-hover)] focus:bg-[var(--bg-hover)] outline-none"
            style={{ color: "var(--ink-primary)" }}
          >
            <FileText className="w-4 h-4 shrink-0" style={{ color: "var(--ink-muted)" }} aria-hidden="true" />
            Export Markdown (.md)
          </button>
          <button
            type="button"
            role="menuitem"
            onClick={() => runAction(onExportHtml)}
            className="w-full flex items-center gap-2.5 px-2.5 py-2 rounded-lg text-[13px] text-left cursor-pointer hover:bg-[var(--bg-hover)] focus:bg-[var(--bg-hover)] outline-none"
            style={{ color: "var(--ink-primary)" }}
          >
            <FileCode className="w-4 h-4 shrink-0" style={{ color: "var(--accent)" }} aria-hidden="true" />
            Export Editorial HTML (.html)
          </button>
          {onExportTranscript && (
            <>
              <hr className="my-1 border-0 border-t" style={{ borderColor: "var(--border-hairline)" }} aria-hidden="true" />
              <button
                type="button"
                role="menuitem"
                disabled={!hasTranscript}
                onClick={() => runAction(() => onExportTranscript("srt"))}
                className="w-full flex items-center gap-2.5 px-2.5 py-2 rounded-lg text-[13px] text-left cursor-pointer hover:bg-[var(--bg-hover)] focus:bg-[var(--bg-hover)] outline-none disabled:opacity-40 disabled:cursor-not-allowed"
                style={{ color: "var(--ink-primary)" }}
              >
                <Subtitles className="w-4 h-4 shrink-0" style={{ color: "var(--ink-muted)" }} aria-hidden="true" />
                Export Subtitles (.srt)
              </button>
              <button
                type="button"
                role="menuitem"
                disabled={!hasTranscript}
                onClick={() => runAction(() => onExportTranscript("vtt"))}
                className="w-full flex items-center gap-2.5 px-2.5 py-2 rounded-lg text-[13px] text-left cursor-pointer hover:bg-[var(--bg-hover)] focus:bg-[var(--bg-hover)] outline-none disabled:opacity-40 disabled:cursor-not-allowed"
                style={{ color: "var(--ink-primary)" }}
              >
                <Subtitles className="w-4 h-4 shrink-0" style={{ color: "var(--ink-muted)" }} aria-hidden="true" />
                Export WebVTT (.vtt)
              </button>
              <button
                type="button"
                role="menuitem"
                disabled={!hasTranscript}
                onClick={() => runAction(() => onExportTranscript("txt"))}
                className="w-full flex items-center gap-2.5 px-2.5 py-2 rounded-lg text-[13px] text-left cursor-pointer hover:bg-[var(--bg-hover)] focus:bg-[var(--bg-hover)] outline-none disabled:opacity-40 disabled:cursor-not-allowed"
                style={{ color: "var(--ink-primary)" }}
              >
                <FileText className="w-4 h-4 shrink-0" style={{ color: "var(--ink-muted)" }} aria-hidden="true" />
                Export Transcript (.txt)
              </button>
            </>
          )}
          <hr className="my-1 border-0 border-t" style={{ borderColor: "var(--border-hairline)" }} aria-hidden="true" />
          <button
            type="button"
            role="menuitem"
            onClick={() => runAction(onPrintMeeting)}
            className="w-full flex items-center gap-2.5 px-2.5 py-2 rounded-lg text-[13px] text-left cursor-pointer hover:bg-[var(--bg-hover)] focus:bg-[var(--bg-hover)] outline-none"
            style={{ color: "var(--ink-primary)" }}
          >
            <Printer className="w-4 h-4 shrink-0" style={{ color: "var(--ink-muted)" }} aria-hidden="true" />
            Print / Save as PDF…
          </button>
        </div>
      )}
    </div>
  );
};
