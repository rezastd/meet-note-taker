import React from "react";
import { CheckCircle2, Info, X } from "lucide-react";
import type { ToastItem } from "../types";

const TOAST_STYLE_MAP: Record<ToastItem["kind"], { borderColor: string; textColor: string }> = {
  error: { borderColor: "var(--recording)", textColor: "var(--recording)" },
  success: { borderColor: "var(--accent)", textColor: "var(--accent)" },
  info: { borderColor: "var(--border-strong)", textColor: "var(--ink-primary)" },
};

function ToastIcon({ kind }: { kind: ToastItem["kind"] }) {
  if (kind === "success") {
    return (
      <CheckCircle2 className="w-4 h-4 mt-0.5 shrink-0" style={{ color: "var(--accent)" }} />
    );
  }
  if (kind === "info") {
    return (
      <Info className="w-4 h-4 mt-0.5 shrink-0" style={{ color: "var(--ink-secondary)" }} />
    );
  }
  return null;
}

export const ToastContainer: React.FC<{
  toasts: ToastItem[];
  onDismiss: (id: string) => void;
}> = ({ toasts, onDismiss }) => {
  if (toasts.length === 0) return null;

  return (
    <div className="fixed bottom-20 right-5 z-50 flex flex-col gap-2 max-w-[min(28rem,calc(100vw-2.5rem))]">
      {toasts.map((t) => {
        const colors = TOAST_STYLE_MAP[t.kind];
        return (
          <div
            key={t.id}
            className="px-4 py-3 rounded-xl border flex items-start gap-2.5 text-[13px]"
            style={{
              backgroundColor: "var(--bg-elevated)",
              borderColor: colors.borderColor,
              boxShadow: "var(--shadow-bar)",
            }}
          >
            <ToastIcon kind={t.kind} />
            <span className="flex-1" style={{ color: colors.textColor }}>
              {t.message}
            </span>
            <button
              type="button"
              onClick={() => onDismiss(t.id)}
              aria-label="Dismiss notification"
              className="p-0.5 cursor-pointer shrink-0"
              style={{ color: "var(--ink-muted)" }}
            >
              <X className="w-4 h-4" />
            </button>
          </div>
        );
      })}
    </div>
  );
};
