import { useCallback, useEffect, useRef, useState } from "react";
import {
  downloadInstallAndRelaunch,
  fetchUpdate,
  isSkippedVersion,
  shouldAutoCheckUpdates,
  type UpdateMetadata,
} from "./lib/updater";

export type UpdaterPhase = "idle" | "checking" | "downloading" | "installing" | "error";

export interface UseUpdaterOptions {
  strictLocalOnly: boolean;
  onboardingCompleted: boolean;
  /** True while recording or transcribing; installs are deferred until idle. */
  isBusy: boolean;
}

const SKIP_VERSION_STORAGE_KEY = "folio.updateSkipVersion";
const AUTO_CHECK_DELAY_MS = 15_000;

function readSkippedVersion(): string | null {
  try {
    return localStorage.getItem(SKIP_VERSION_STORAGE_KEY);
  } catch {
    return null;
  }
}

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/**
 * Owns the update lifecycle: one automatic check shortly after launch
 * (gated by onboarding + Strict Local-Only), manual checks on demand, and
 * download/install/relaunch. The banner is suppressed while a recording or
 * transcription is in progress so an install can never interrupt a meeting.
 */
export function useUpdater({ strictLocalOnly, onboardingCompleted, isBusy }: UseUpdaterOptions) {
  const [pending, setPending] = useState<UpdateMetadata | null>(null);
  const [phase, setPhase] = useState<UpdaterPhase>("idle");
  const [progressPct, setProgressPct] = useState<number | null>(null);
  const [checkError, setCheckError] = useState<string | null>(null);
  const [installError, setInstallError] = useState<string | null>(null);
  const [upToDate, setUpToDate] = useState(false);
  const [lastCheckedAt, setLastCheckedAt] = useState<Date | null>(null);
  const [dismissed, setDismissed] = useState(false);
  const checkedThisSessionRef = useRef(false);

  const runCheck = useCallback(
    async (manual: boolean) => {
      if (strictLocalOnly) return;
      setPhase("checking");
      setCheckError(null);
      if (manual) setUpToDate(false);
      try {
        const meta = await fetchUpdate();
        setLastCheckedAt(new Date());
        if (meta && !isSkippedVersion(meta.version, readSkippedVersion())) {
          setPending(meta);
          setDismissed(false);
          setUpToDate(false);
        } else {
          setPending(null);
          setUpToDate(true);
        }
      } catch (error) {
        // Automatic checks fail silently; manual checks surface the reason.
        if (manual) setCheckError(errorMessage(error));
      } finally {
        setPhase((current) => (current === "checking" ? "idle" : current));
      }
    },
    [strictLocalOnly],
  );

  useEffect(() => {
    if (
      !shouldAutoCheckUpdates({
        strictLocalOnly,
        onboardingCompleted,
        alreadyChecked: checkedThisSessionRef.current,
      })
    ) {
      return;
    }
    const timer = setTimeout(() => {
      checkedThisSessionRef.current = true;
      void runCheck(false);
    }, AUTO_CHECK_DELAY_MS);
    return () => clearTimeout(timer);
  }, [strictLocalOnly, onboardingCompleted, runCheck]);

  const checkNow = useCallback(() => runCheck(true), [runCheck]);

  const installNow = useCallback(async () => {
    if (!pending || isBusy) return;
    setInstallError(null);
    setPhase("downloading");
    setProgressPct(null);
    try {
      await downloadInstallAndRelaunch(
        pending,
        setProgressPct,
        () => setPhase("installing"),
      );
    } catch (error) {
      setPhase("error");
      setInstallError(errorMessage(error));
    }
  }, [pending, isBusy]);

  const dismiss = useCallback(() => setDismissed(true), []);

  const skipVersion = useCallback(() => {
    if (pending) {
      try {
        localStorage.setItem(SKIP_VERSION_STORAGE_KEY, pending.version);
      } catch {
        // Storage unavailable; skipping still dismisses for this session.
      }
    }
    setPending(null);
    setDismissed(true);
  }, [pending]);

  const bannerVisible =
    pending !== null && !dismissed && !isBusy && onboardingCompleted;

  return {
    pending,
    phase,
    progressPct,
    checkError,
    installError,
    upToDate,
    lastCheckedAt,
    bannerVisible,
    checkNow,
    installNow,
    dismiss,
    skipVersion,
  };
}

export type UseUpdaterReturn = ReturnType<typeof useUpdater>;
