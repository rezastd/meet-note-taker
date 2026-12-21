import type { Update } from "@tauri-apps/plugin-updater";
import { isTauriEnv } from "./tauri";

export interface UpdateMetadata {
  /** Version announced by the update server, e.g. "0.2.0". */
  version: string;
  /** Version of the running app. */
  currentVersion: string;
  /** Trimmed release notes, or null when the release has no body. */
  notes: string | null;
  /** Live plugin handle used to download/install. */
  update: Update;
}

export interface AutoCheckGates {
  strictLocalOnly: boolean;
  onboardingCompleted: boolean;
  alreadyChecked: boolean;
}

/**
 * Automatic update checks only run once per session, after onboarding, and
 * never under Strict Local-Only Mode (the check itself is an outbound
 * request to the release server).
 */
export function shouldAutoCheckUpdates(gates: AutoCheckGates): boolean {
  return !gates.strictLocalOnly && gates.onboardingCompleted && !gates.alreadyChecked;
}

/** True when the user previously chose "Skip this version" for `version`. */
export function isSkippedVersion(version: string, skippedVersion: string | null): boolean {
  return skippedVersion !== null && skippedVersion === version;
}

/** Collapses release-body whitespace into a single-line banner excerpt. */
export function trimNotes(body: string | undefined | null, maxLength = 140): string | null {
  if (!body) return null;
  const collapsed = body.replace(/\s+/g, " ").trim();
  if (!collapsed) return null;
  if (collapsed.length <= maxLength) return collapsed;
  return `${collapsed.slice(0, maxLength - 1).trimEnd()}\u2026`;
}

/**
 * Checks the configured update endpoint. Returns null outside the Tauri
 * runtime (browser dev/preview) and when no newer version is available.
 */
export async function fetchUpdate(): Promise<UpdateMetadata | null> {
  if (!isTauriEnv()) return null;
  const { check } = await import("@tauri-apps/plugin-updater");
  const update = await check();
  if (!update) return null;
  return {
    version: update.version,
    currentVersion: update.currentVersion,
    notes: trimNotes(update.body),
    update,
  };
}

/**
 * Downloads and installs the update, reporting progress, then relaunches
 * into the new version. On Windows the passive installer exits the app
 * itself; the relaunch call is harmless if the process is already gone.
 */
export async function downloadInstallAndRelaunch(
  meta: UpdateMetadata,
  onProgress: (percent: number | null) => void,
  onInstalling: () => void,
): Promise<void> {
  let totalBytes = 0;
  let downloadedBytes = 0;
  await meta.update.downloadAndInstall((event) => {
    if (event.event === "Started") {
      totalBytes = event.data.contentLength ?? 0;
      onProgress(totalBytes > 0 ? 0 : null);
    } else if (event.event === "Progress") {
      downloadedBytes += event.data.chunkLength;
      onProgress(totalBytes > 0 ? Math.round((downloadedBytes / totalBytes) * 100) : null);
    } else if (event.event === "Finished") {
      onProgress(100);
      onInstalling();
    }
  });
  const { relaunch } = await import("@tauri-apps/plugin-process");
  await relaunch();
}
