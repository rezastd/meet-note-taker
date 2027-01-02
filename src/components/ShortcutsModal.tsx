import React, { useEffect, useId, useRef } from "react";
import { Keyboard, Settings, X } from "lucide-react";
import type { AppSettings } from "../types";

interface ShortcutsModalProps {
  isOpen: boolean;
  settings?: AppSettings | null;
  onClose: () => void;
  onOpenHotkeySettings?: () => void;
}

interface ShortcutRow {
  label: string;
  keys: string[];
}

function isMacPlatform(): boolean {
  return (
    typeof navigator !== "undefined" &&
    /Mac|iPhone|iPad|iPod/i.test(navigator.platform || navigator.userAgent)
  );
}

function formatHotkeyLabel(value: string | undefined): string {
  const trimmed = value?.trim();
  return trimmed ? trimmed : "Not set";
}

function ShortcutSection({ title, rows }: { title: string; rows: ShortcutRow[] }) {
  return (
    <section className="space-y-1.5">
      <h2
        className="text-[11px] font-medium uppercase tracking-wider m-0"
        style={{ color: "var(--ink-muted)" }}
      >
        {title}
      </h2>
      <div
        className="rounded-xl border divide-y"
        style={{
          borderColor: "var(--border-hairline)",
          backgroundColor: "var(--bg-surface)",
        }}
      >
        {rows.map((row) => (
          <div
            key={row.label}
            className="flex items-center justify-between gap-3 px-3 py-2 text-[13px]"
            style={{ borderColor: "var(--border-hairline)" }}
          >
            <span style={{ color: "var(--ink-primary)" }}>{row.label}</span>
            <span className="flex items-center gap-1 shrink-0">
              {row.keys.map((key) => (
                <kbd
                  key={`${row.label}-${key}`}
                  className="font-mono-time text-[11px] px-1.5 py-0.5 rounded border whitespace-nowrap"
                  style={{
                    backgroundColor: "var(--bg-canvas)",
                    borderColor: "var(--border-hairline)",
                    color: "var(--ink-secondary)",
                  }}
                >
                  {key}
                </kbd>
              ))}
            </span>
          </div>
        ))}
      </div>
    </section>
  );
}

export const ShortcutsModal: React.FC<ShortcutsModalProps> = ({
  isOpen,
  settings,
  onClose,
  onOpenHotkeySettings,
}) => {
  const dialogRef = useRef<HTMLDialogElement | null>(null);
  const pointerDownOutsideRef = useRef(false);
  const titleId = useId();
  const mod = isMacPlatform() ? "⌘" : "Ctrl";

  useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog) return;

    const hasShowModal = typeof dialog.showModal === "function";
    if (isOpen) {
      if (hasShowModal) {
        if (!dialog.open) dialog.showModal();
      } else {
        dialog.setAttribute("open", "");
      }
    } else if (dialog.open || dialog.hasAttribute("open")) {
      if (hasShowModal) dialog.close();
      else dialog.removeAttribute("open");
    }
  }, [isOpen]);

  useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog) return;

    const supportsClosedBy =
      typeof HTMLDialogElement !== "undefined" && "closedBy" in HTMLDialogElement.prototype;
    if (supportsClosedBy) return;

    const isOutside = (e: PointerEvent) => {
      const rect = dialog.getBoundingClientRect();
      return (
        e.clientX < rect.left ||
        e.clientX > rect.right ||
        e.clientY < rect.top ||
        e.clientY > rect.bottom
      );
    };

    const onPointerDown = (e: PointerEvent) => {
      pointerDownOutsideRef.current = isOutside(e);
    };

    const onPointerUp = (e: PointerEvent) => {
      if (pointerDownOutsideRef.current && isOutside(e) && dialog.hasAttribute("open")) {
        if (typeof dialog.close === "function") dialog.close();
        else {
          dialog.removeAttribute("open");
          onClose();
        }
      }
      pointerDownOutsideRef.current = false;
    };

    dialog.addEventListener("pointerdown", onPointerDown);
    dialog.addEventListener("pointerup", onPointerUp);
    return () => {
      dialog.removeEventListener("pointerdown", onPointerDown);
      dialog.removeEventListener("pointerup", onPointerUp);
    };
  }, [onClose]);

  const handleRequestClose = () => {
    const dialog = dialogRef.current;
    if (dialog && typeof dialog.close === "function" && dialog.open) {
      dialog.close();
    } else {
      if (dialog) dialog.removeAttribute("open");
      onClose();
    }
  };

  const navigationRows: ShortcutRow[] = [
    { label: "Open Command Palette", keys: [`${mod}+K`] },
    { label: "Open Keyboard Shortcuts", keys: ["?"] },
    { label: "Close dialogs or inline forms", keys: ["Esc"] },
  ];

  const editorRows: ShortcutRow[] = [
    { label: "Bold / italic selection", keys: [`${mod}+B`, `${mod}+I`] },
    { label: "Insert current timestamp", keys: [`${mod}+Shift+K`] },
    { label: "Insert link (or wrap selection)", keys: [`${mod}+Shift+L`] },
    { label: "Continue list or checklist item", keys: ["Enter"] },
    { label: "Indent / outdent list item", keys: ["Tab", "Shift+Tab"] },
  ];

  const audioRows: ShortcutRow[] = [
    { label: "Play / pause recording audio", keys: ["Space"] },
    { label: "Seek backward / forward 5s", keys: ["←", "→"] },
    { label: "Decrease / increase playback speed", keys: ["[", "]"] },
  ];

  const globalHotkeyRows: ShortcutRow[] = [
    {
      label: "Start / stop recording globally",
      keys: [formatHotkeyLabel(settings?.globalShortcutRecord)],
    },
    {
      label: "Bookmark key moment globally",
      keys: [formatHotkeyLabel(settings?.globalShortcutBookmark)],
    },
    {
      label: "Pause / resume recording globally",
      keys: [formatHotkeyLabel(settings?.globalShortcutPause)],
    },
  ];

  return (
    <dialog
      ref={dialogRef}
      aria-labelledby={titleId}
      className="folio-native-dialog"
      onClose={onClose}
      {...({ closedby: "any" } as Record<string, string>)}
    >
      <div
        className="flex items-center justify-between gap-3 px-5 py-4 border-b shrink-0"
        style={{ borderColor: "var(--border-hairline)" }}
      >
        <div className="flex items-center gap-2.5 min-w-0">
          <Keyboard className="w-4 h-4 shrink-0" style={{ color: "var(--accent)" }} aria-hidden="true" />
          <h1
            id={titleId}
            className="font-serif-display text-[20px] font-medium m-0 truncate"
            style={{ color: "var(--ink-primary)" }}
          >
            Keyboard shortcuts
          </h1>
        </div>
        <button
          type="button"
          autoFocus
          onClick={handleRequestClose}
          aria-label="Close keyboard shortcuts"
          className="p-1.5 rounded-lg cursor-pointer transition-colors"
          style={{ color: "var(--ink-secondary)" }}
        >
          <X className="w-4 h-4" aria-hidden="true" />
        </button>
      </div>

      <div className="flex-1 overflow-y-auto px-5 py-4 space-y-4">
        <ShortcutSection title="Navigation & Workspace" rows={navigationRows} />
        <ShortcutSection title="Notes Editor" rows={editorRows} />
        <ShortcutSection title="Audio Player (when focused)" rows={audioRows} />
        <ShortcutSection title="Global OS Hotkeys" rows={globalHotkeyRows} />
      </div>

      <div
        className="px-5 py-3 border-t flex items-center justify-between gap-3 shrink-0"
        style={{
          borderColor: "var(--border-hairline)",
          backgroundColor: "var(--bg-sidebar)",
        }}
      >
        <span className="text-[12px]" style={{ color: "var(--ink-muted)" }}>
          Global hotkeys work even when Folio is in the background.
        </span>
        {onOpenHotkeySettings && (
          <button
            type="button"
            onClick={() => {
              handleRequestClose();
              onOpenHotkeySettings();
            }}
            className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg border text-[12.5px] font-medium cursor-pointer shrink-0"
            style={{
              backgroundColor: "var(--bg-surface)",
              borderColor: "var(--border-strong)",
              color: "var(--ink-primary)",
            }}
          >
            <Settings className="w-3.5 h-3.5" aria-hidden="true" />
            Customize hotkeys
          </button>
        )}
      </div>
    </dialog>
  );
};
