import React from "react";
import { Download, X } from "lucide-react";
import type { UseUpdaterReturn } from "../useUpdater";

interface UpdateBannerProps {
  updater: UseUpdaterReturn;
}

/**
 * Non-modal prompt for a pending update. The hook keeps this hidden while a
 * recording/transcription is in progress and after dismissal or skipping
 * that version.
 */
export const UpdateBanner: React.FC<UpdateBannerProps> = ({ updater }) => {
  const { pending, bannerVisible, phase, progressPct, installError } = updater;
  if (!pending || !bannerVisible) return null;

  const busy = phase === "downloading" || phase === "installing";
  const installLabel =
    phase === "downloading"
      ? progressPct !== null
        ? `Downloading ${progressPct}%`
        : "Downloading..."
      : phase === "installing"
        ? "Installing..."
        : "Install & restart";

  return (
    <div
      className="fixed top-4 right-4 z-40 max-w-[calc(100vw-2rem)] flex flex-wrap items-center gap-3 px-4 py-2.5 rounded-xl border"
      style={{
        backgroundColor: "var(--bg-elevated)",
        borderColor: "var(--border-strong)",
        boxShadow: "var(--shadow-bar)",
      }}
      role="status"
    >
      <Download className="w-4 h-4 shrink-0" style={{ color: "var(--accent)" }} />
      <div className="text-[13px] min-w-0">
        <span className="font-medium">Folio v{pending.version}</span>{" "}
        <span style={{ color: "var(--ink-secondary)" }}>
          is available (you have v{pending.currentVersion}).
        </span>
        {pending.notes && (
          <span className="block text-[12px] mt-0.5" style={{ color: "var(--ink-muted)" }}>
            {pending.notes}
          </span>
        )}
        {installError && (
          <span className="block text-[12px] mt-0.5" style={{ color: "var(--recording)" }}>
            Install failed: {installError}
          </span>
        )}
      </div>
      <button
        type="button"
        onClick={() => void updater.installNow()}
        disabled={busy}
        className="px-2.5 py-1 rounded-md text-[12.5px] font-medium whitespace-nowrap shrink-0 cursor-pointer disabled:opacity-60"
        style={{
          backgroundColor: "var(--accent)",
          color: "var(--accent-ink)",
        }}
      >
        {installLabel}
      </button>
      <button
        type="button"
        onClick={updater.dismiss}
        disabled={busy}
        className="px-2.5 py-1 rounded-md text-[12.5px] whitespace-nowrap shrink-0 cursor-pointer disabled:opacity-60"
        style={{ color: "var(--ink-secondary)" }}
      >
        Later
      </button>
      <button
        type="button"
        onClick={updater.skipVersion}
        disabled={busy}
        className="px-2.5 py-1 rounded-md text-[12.5px] whitespace-nowrap shrink-0 cursor-pointer disabled:opacity-60"
        style={{ color: "var(--ink-secondary)" }}
      >
        Skip this version
      </button>
      <button
        type="button"
        onClick={updater.dismiss}
        disabled={busy}
        aria-label="Dismiss"
        className="p-1 rounded-md cursor-pointer disabled:opacity-60"
        style={{ color: "var(--ink-muted)" }}
      >
        <X className="w-3.5 h-3.5" />
      </button>
    </div>
  );
};
