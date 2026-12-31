import React, { useEffect, useRef, useState } from "react";
import {
  Bold,
  CheckSquare,
  Clock,
  Edit3,
  Eye,
  Heading2,
  Italic,
  Link2,
  List,
} from "lucide-react";
import {
  formatTimestampTag,
  handleSmartEnter,
  handleTabIndent,
  insertLink,
  insertTimestampAtSelection,
  toggleLinePrefix,
  wrapSelection,
  type EditorRange,
  type LinePrefixKind,
} from "../../lib/markdownEditor";
import { MarkdownWithTimestamps } from "../MarkdownWithTimestamps";

interface EditorialMarkdownEditorProps {
  value: string;
  onChange: (value: string) => void;
  placeholder?: string;
  ariaLabel: string;
  minRows?: number;
  monospace?: boolean;
  bordered?: boolean;
  textClassName?: string;
  currentTimestampSecs?: number | null;
  allowPreviewToggle?: boolean;
  onJumpToTimestamp?: (seconds: number) => void;
}

function ToolbarIconButton({
  label,
  title,
  onClick,
  children,
}: {
  label: string;
  title: string;
  onClick: () => void;
  children: React.ReactNode;
}) {
  return (
    <button
      type="button"
      aria-label={label}
      title={title}
      onMouseDown={(e) => e.preventDefault()}
      onClick={onClick}
      className="min-w-[26px] min-h-[26px] px-1.5 inline-flex items-center justify-center rounded-md cursor-pointer transition-colors hover:bg-[var(--bg-hover)]"
      style={{ color: "var(--ink-secondary)" }}
    >
      {children}
    </button>
  );
}

export const EditorialMarkdownEditor: React.FC<EditorialMarkdownEditorProps> = ({
  value,
  onChange,
  placeholder,
  ariaLabel,
  minRows = 12,
  monospace = false,
  bordered = false,
  textClassName = "text-[15.5px] leading-[1.75]",
  currentTimestampSecs = null,
  allowPreviewToggle = false,
  onJumpToTimestamp,
}) => {
  const [previewMode, setPreviewMode] = useState(false);
  const textareaRef = useRef<HTMLTextAreaElement | null>(null);
  const toolbarRef = useRef<HTMLDivElement | null>(null);

  // Roving tabindex fallback only when native focusgroup is unavailable.
  useEffect(() => {
    const bar = toolbarRef.current;
    if (!bar || "focusGroup" in HTMLElement.prototype) return;

    const getItems = () =>
      Array.from(bar.querySelectorAll<HTMLButtonElement>("button:not([disabled])"));
    const items = getItems();
    items.forEach((btn, idx) => {
      btn.tabIndex = idx === 0 ? 0 : -1;
    });

    const onFocusIn = (e: FocusEvent) => {
      const target = e.target as HTMLButtonElement | null;
      const list = getItems();
      if (target && list.includes(target)) {
        list.forEach((btn) => {
          btn.tabIndex = btn === target ? 0 : -1;
        });
      }
    };

    const onKeyDown = (e: KeyboardEvent) => {
      const list = getItems();
      const idx = list.indexOf(document.activeElement as HTMLButtonElement);
      if (idx === -1) return;
      const rtl = getComputedStyle(bar).direction === "rtl";
      let nextIdx: number | null = null;
      if (e.key === "ArrowRight") nextIdx = (idx + (rtl ? -1 : 1) + list.length) % list.length;
      else if (e.key === "ArrowLeft") nextIdx = (idx + (rtl ? 1 : -1) + list.length) % list.length;
      else if (e.key === "Home") nextIdx = 0;
      else if (e.key === "End") nextIdx = list.length - 1;
      if (nextIdx !== null) {
        e.preventDefault();
        list[nextIdx]?.focus();
      }
    };

    bar.addEventListener("focusin", onFocusIn);
    bar.addEventListener("keydown", onKeyDown);
    return () => {
      bar.removeEventListener("focusin", onFocusIn);
      bar.removeEventListener("keydown", onKeyDown);
    };
  }, [previewMode]);

  const applyEdit = (transform: (val: string, start: number, end: number) => EditorRange | null) => {
    const el = textareaRef.current;
    if (!el) return;
    const start = el.selectionStart ?? value.length;
    const end = el.selectionEnd ?? value.length;
    const next = transform(value, start, end);
    if (!next) return;
    onChange(next.value);
    window.requestAnimationFrame(() => {
      const node = textareaRef.current;
      if (node) {
        node.focus();
        node.setSelectionRange(next.selectionStart, next.selectionEnd);
      }
    });
  };

  const applyBold = () =>
    applyEdit((v, s, e) => wrapSelection(v, s, e, "**", "**", "bold text"));
  const applyItalic = () =>
    applyEdit((v, s, e) => wrapSelection(v, s, e, "*", "*", "italic text"));
  const applyLink = () => applyEdit((v, s, e) => insertLink(v, s, e));
  const applyPrefix = (kind: LinePrefixKind) =>
    applyEdit((v, s, e) => toggleLinePrefix(v, s, e, kind));
  const applyTimestamp = () =>
    applyEdit((v, s, e) => insertTimestampAtSelection(v, s, e, currentTimestampSecs ?? 0));

  const handleKeyDown = (e: React.KeyboardEvent<HTMLTextAreaElement>) => {
    // IME composition safety: never intercept confirming keystrokes.
    if (e.nativeEvent.isComposing || e.keyCode === 229) return;

    const mod = e.metaKey || e.ctrlKey;
    const key = e.key.toLowerCase();

    if (mod && !e.shiftKey && !e.altKey && key === "b") {
      e.preventDefault();
      applyBold();
      return;
    }
    if (mod && !e.shiftKey && !e.altKey && key === "i") {
      e.preventDefault();
      applyItalic();
      return;
    }
    if (mod && e.shiftKey && !e.altKey && key === "k") {
      e.preventDefault();
      e.stopPropagation();
      applyTimestamp();
      return;
    }
    if (mod && e.shiftKey && !e.altKey && key === "l") {
      e.preventDefault();
      e.stopPropagation();
      applyLink();
      return;
    }
    if (mod && !e.shiftKey && !e.altKey && key === "k") {
      const el = textareaRef.current;
      if (el && el.selectionStart !== el.selectionEnd) {
        e.preventDefault();
        e.stopPropagation();
        applyLink();
      }
      return;
    }
    if (e.key === "Enter" && !mod && !e.shiftKey && !e.altKey) {
      const el = textareaRef.current;
      if (!el) return;
      const next = handleSmartEnter(value, el.selectionStart, el.selectionEnd);
      if (next) {
        e.preventDefault();
        onChange(next.value);
        window.requestAnimationFrame(() => {
          textareaRef.current?.setSelectionRange(next.selectionStart, next.selectionEnd);
        });
      }
      return;
    }
    if (e.key === "Tab" && !mod && !e.altKey) {
      const el = textareaRef.current;
      if (!el) return;
      const next = handleTabIndent(value, el.selectionStart, el.selectionEnd, e.shiftKey);
      if (next) {
        e.preventDefault();
        onChange(next.value);
        window.requestAnimationFrame(() => {
          textareaRef.current?.setSelectionRange(next.selectionStart, next.selectionEnd);
        });
      }
    }
  };

  const tsLabel = formatTimestampTag(currentTimestampSecs ?? 0);
  const showToolbar = !previewMode;
  const focusGroupAttr = { focusgroup: "toolbar wrap" } as Record<string, string>;

  return (
    <div className="space-y-2 min-w-0">
      <div className="flex flex-wrap items-center justify-between gap-2">
        {showToolbar ? (
          <div
            ref={toolbarRef}
            role="toolbar"
            aria-label="Markdown formatting"
            {...focusGroupAttr}
            className="inline-flex flex-wrap items-center gap-0.5 px-1.5 py-1 rounded-lg border"
            style={{
              backgroundColor: "var(--bg-sidebar)",
              borderColor: "var(--border-hairline)",
            }}
          >
            <div role="group" aria-label="Text style" className="inline-flex items-center gap-0.5">
              <ToolbarIconButton label="Bold" title="Bold (Ctrl/Cmd+B)" onClick={applyBold}>
                <Bold className="w-3.5 h-3.5" aria-hidden="true" />
              </ToolbarIconButton>
              <ToolbarIconButton label="Italic" title="Italic (Ctrl/Cmd+I)" onClick={applyItalic}>
                <Italic className="w-3.5 h-3.5" aria-hidden="true" />
              </ToolbarIconButton>
              <ToolbarIconButton
                label="Heading"
                title="Cycle heading (## / ###)"
                onClick={() => applyPrefix("heading")}
              >
                <Heading2 className="w-3.5 h-3.5" aria-hidden="true" />
              </ToolbarIconButton>
              <ToolbarIconButton
                label="Bullet list"
                title="Toggle bullet list"
                onClick={() => applyPrefix("bullet")}
              >
                <List className="w-3.5 h-3.5" aria-hidden="true" />
              </ToolbarIconButton>
              <ToolbarIconButton
                label="Checklist"
                title="Toggle checklist item"
                onClick={() => applyPrefix("checklist")}
              >
                <CheckSquare className="w-3.5 h-3.5" aria-hidden="true" />
              </ToolbarIconButton>
              <ToolbarIconButton
                label="Link"
                title="Insert link (Ctrl/Cmd+Shift+L or Ctrl/Cmd+K on selection)"
                onClick={applyLink}
              >
                <Link2 className="w-3.5 h-3.5" aria-hidden="true" />
              </ToolbarIconButton>
            </div>

            <span
              role="separator"
              aria-orientation="vertical"
              className="w-px h-4 mx-1 border-l"
              style={{ borderColor: "var(--border-strong)" }}
            />

            <div role="group" aria-label="Timestamp" className="inline-flex items-center">
              <button
                type="button"
                aria-label={`Insert timestamp ${tsLabel}`}
                title={`Insert timestamp ${tsLabel} (Ctrl/Cmd+Shift+K)`}
                onMouseDown={(e) => e.preventDefault()}
                onClick={applyTimestamp}
                className="font-mono-time min-h-[26px] inline-flex items-center gap-1 px-2 rounded-md text-[11.5px] cursor-pointer transition-colors hover:bg-[var(--bg-hover)]"
                style={{ color: "var(--accent)" }}
              >
                <Clock className="w-3 h-3" aria-hidden="true" />
                {tsLabel}
              </button>
            </div>
          </div>
        ) : (
          <span className="text-[12px]" style={{ color: "var(--ink-muted)" }}>
            Preview — click timestamps to seek
          </span>
        )}

        {allowPreviewToggle && (
          <button
            type="button"
            onClick={() => setPreviewMode((v) => !v)}
            aria-pressed={previewMode}
            className="inline-flex items-center gap-1.5 text-[12px] px-2.5 py-1 rounded-md border cursor-pointer transition-colors"
            style={{
              backgroundColor: previewMode ? "var(--bg-active)" : "transparent",
              borderColor: previewMode ? "var(--accent)" : "var(--border-hairline)",
              color: previewMode ? "var(--accent)" : "var(--ink-secondary)",
            }}
          >
            {previewMode ? (
              <>
                <Edit3 className="w-3.5 h-3.5" aria-hidden="true" />
                Edit
              </>
            ) : (
              <>
                <Eye className="w-3.5 h-3.5" aria-hidden="true" />
                Preview
              </>
            )}
          </button>
        )}
      </div>

      {previewMode ? (
        value.trim() ? (
          <MarkdownWithTimestamps
            content={value}
            onTimestampClick={onJumpToTimestamp}
            className="folio-markdown"
          />
        ) : (
          <p className="text-[14px] m-0 py-4" style={{ color: "var(--ink-muted)" }}>
            Nothing to preview yet. Switch back to Edit to start writing.
          </p>
        )
      ) : (
        <div
          className={`folio-editor-wrap ${bordered ? "rounded-xl border p-4" : ""}`}
          data-replicated-value={value}
          style={
            bordered
              ? {
                  backgroundColor: "var(--bg-surface)",
                  borderColor: "var(--border-hairline)",
                }
              : undefined
          }
        >
          <textarea
            ref={textareaRef}
            value={value}
            onChange={(e) => onChange(e.target.value)}
            onKeyDown={handleKeyDown}
            placeholder={placeholder}
            aria-label={ariaLabel}
            rows={minRows}
            className={`folio-editor-textarea bg-transparent border-none outline-none ${
              monospace ? "font-mono-time" : ""
            } ${textClassName}`}
            style={{ color: "var(--ink-primary)" }}
          />
        </div>
      )}
    </div>
  );
};
