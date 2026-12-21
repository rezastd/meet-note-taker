import React, { useEffect, useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { isTauriEnv } from "../../lib";
import type { UseUpdaterReturn } from "../../useUpdater";

interface AboutTabProps {
  updater?: UseUpdaterReturn;
  strictLocalOnly: boolean;
}

/**
 * App version, manual update check, and pending-update actions. Automatic
 * checks are owned by `useUpdater` in App; this tab only drives manual
 * checks and reflects their outcome.
 */
export const AboutTab: React.FC<AboutTabProps> = ({ updater, strictLocalOnly }) => {
  const [appVersion, setAppVersion] = useState<string | null>(null);

  useEffect(() => {
    if (!isTauriEnv()) return;
    getVersion()
      .then(setAppVersion)
      .catch(() => {});
  }, []);

  const checking = updater?.phase === "checking";
  const busy =
    updater?.phase === "downloading" || updater?.phase === "installing";

  return (
    <div className="space-y-4">
      <div>
        <div className="text-[14px] font-medium">Folio by Za-Labs</div>
        <div className="text-[12.5px] mt-0.5" style={{ color: "var(--ink-secondary)" }}>
          Local-first meeting notes{appVersion ? ` — version ${appVersion}` : ""}
        </div>
      </div>

      <div>
        <div className="text-[13px] font-medium mb-1.5">Updates</div>
        {strictLocalOnly ? (
          <p className="text-[12.5px]" style={{ color: "var(--ink-secondary)" }}>
            Update checks are disabled while Strict Local-Only Mode is on. Turn
            it off to check for updates.
          </p>
        ) : (
          <>
            <button
              type="button"
              onClick={() => updater?.checkNow()}
              disabled={!updater || checking || busy}
              className="px-3 py-1.5 rounded-lg text-[13px] font-medium cursor-pointer disabled:opacity-60"
              style={{
                backgroundColor: "var(--bg-surface)",
                border: "1px solid var(--border-strong)",
                color: "var(--ink-primary)",
              }}
            >
              {checking ? "Checking..." : "Check for updates"}
            </button>
            {updater?.pending && (
              <button
                type="button"
                onClick={() => void updater.installNow()}
                disabled={busy}
                className="ml-2 px-3 py-1.5 rounded-lg text-[13px] font-medium cursor-pointer disabled:opacity-60"
                style={{
                  backgroundColor: "var(--accent)",
                  color: "var(--accent-ink)",
                }}
              >
                {updater.phase === "downloading"
                  ? `Downloading${updater.progressPct !== null ? ` ${updater.progressPct}%` : "..."}`
                  : updater.phase === "installing"
                    ? "Installing..."
                    : `Install v${updater.pending.version} & restart`}
              </button>
            )}
            <p className="text-[12.5px] mt-2" style={{ color: "var(--ink-secondary)" }}>
              {updater?.checkError
                ? `Check failed: ${updater.checkError}`
                : updater?.installError
                  ? `Install failed: ${updater.installError}`
                  : updater?.pending
                    ? `Version ${updater.pending.version} is available.`
                    : updater?.upToDate
                      ? "You're up to date."
                      : "Folio checks for updates automatically after launch."}
              {updater?.lastCheckedAt && !updater.checkError && (
                <span style={{ color: "var(--ink-muted)" }}>
                  {" "}
                  Last checked {updater.lastCheckedAt.toLocaleTimeString([], {
                    hour: "2-digit",
                    minute: "2-digit",
                  })}
                  .
                </span>
              )}
            </p>
          </>
        )}
      </div>
    </div>
  );
};
