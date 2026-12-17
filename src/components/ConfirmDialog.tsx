import React, { useEffect } from "react";
import { AlertTriangle, X } from "lucide-react";

interface ConfirmDialogProps {
  isOpen: boolean;
  title: string;
  description: string;
  confirmLabel?: string;
  cancelLabel?: string;
  destructive?: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}

export const ConfirmDialog: React.FC<ConfirmDialogProps> = ({
  isOpen,
  title,
  description,
  confirmLabel = "Confirm",
  cancelLabel = "Cancel",
  destructive = false,
  onConfirm,
  onCancel,
}) => {
  useEffect(() => {
    if (!isOpen) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") onCancel();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [isOpen, onCancel]);

  if (!isOpen) return null;

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center p-4 bg-black/45 backdrop-blur-[2px]"
      onClick={onCancel}
      role="dialog"
      aria-modal="true"
      aria-labelledby="confirm-dialog-title"
    >
      <div
        className="w-full max-w-md rounded-2xl border overflow-hidden"
        style={{
          backgroundColor: "var(--bg-canvas)",
          borderColor: "var(--border-hairline)",
          boxShadow: "var(--shadow-modal)",
        }}
        onClick={(e) => e.stopPropagation()}
      >
        <div
          className="px-5 py-4 border-b flex items-center justify-between gap-3"
          style={{ borderColor: "var(--border-hairline)" }}
        >
          <div className="flex items-center gap-2.5 min-w-0">
            {destructive && (
              <span
                className="p-1.5 rounded-lg shrink-0"
                style={{
                  backgroundColor: "var(--recording-subtle)",
                  color: "var(--recording)",
                }}
              >
                <AlertTriangle className="w-4 h-4" />
              </span>
            )}
            <h2
              id="confirm-dialog-title"
              className="font-serif-display text-[19px] font-medium m-0 truncate"
            >
              {title}
            </h2>
          </div>
          <button
            type="button"
            onClick={onCancel}
            aria-label="Close dialog"
            className="p-1 rounded-lg cursor-pointer"
            style={{ color: "var(--ink-secondary)" }}
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="px-5 py-4 text-[13.5px] leading-relaxed" style={{ color: "var(--ink-secondary)" }}>
          {description}
        </div>

        <div
          className="px-5 py-3 border-t flex items-center justify-end gap-2"
          style={{
            backgroundColor: "var(--bg-sidebar)",
            borderColor: "var(--border-hairline)",
          }}
        >
          <button
            type="button"
            onClick={onCancel}
            className="px-3.5 py-1.5 rounded-lg border text-[13px] cursor-pointer"
            style={{
              backgroundColor: "var(--bg-surface)",
              borderColor: "var(--border-strong)",
              color: "var(--ink-secondary)",
            }}
          >
            {cancelLabel}
          </button>
          <button
            type="button"
            autoFocus
            onClick={onConfirm}
            className="px-3.5 py-1.5 rounded-lg text-[13px] font-medium cursor-pointer"
            style={{
              backgroundColor: destructive ? "var(--recording)" : "var(--accent)",
              color: destructive ? "#FFFFFF" : "var(--accent-ink)",
            }}
          >
            {confirmLabel}
          </button>
        </div>
      </div>
    </div>
  );
};
