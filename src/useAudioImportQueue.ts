import { useCallback, useEffect, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { api, isTauriEnv, listenEvent } from "./lib";
import type {
  AudioImportProgressPayload,
  MeetingSummary,
  ToastItem,
  TranscriptionProgressPayload,
} from "./types";

export const SUPPORTED_IMPORT_EXTENSIONS = [
  "wav",
  "mp3",
  "m4a",
  "flac",
  "ogg",
  "opus",
  "mp4",
  "webm",
  "mkv",
] as const;

const SUPPORTED_EXT_SET = new Set<string>(SUPPORTED_IMPORT_EXTENSIONS);

export type AudioImportJobStatus =
  | "queued"
  | "decoding"
  | "transcribing"
  | "done"
  | "error"
  | "cancelled";

export interface AudioImportQueueItem {
  jobId: string;
  filePath: string;
  fileName: string;
  status: AudioImportJobStatus;
  percent: number;
  meetingId?: string;
  error?: string;
}

function extractFileName(filePath: string): string {
  const parts = filePath.split(/[\\/]/);
  return parts[parts.length - 1] || filePath;
}

function hasSupportedExtension(filePath: string): boolean {
  const name = extractFileName(filePath);
  const dot = name.lastIndexOf(".");
  if (dot <= 0 || dot === name.length - 1) return false;
  return SUPPORTED_EXT_SET.has(name.slice(dot + 1).toLowerCase());
}

function makeJobId(): string {
  if (typeof crypto !== "undefined" && typeof crypto.randomUUID === "function") {
    return crypto.randomUUID();
  }
  return `import-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
}

interface UseAudioImportQueueParams {
  refreshMeetings: () => Promise<MeetingSummary[]>;
  selectMeeting: (id: string) => Promise<void>;
  setIsDrawerOpen: React.Dispatch<React.SetStateAction<boolean>>;
  pushToast: (kind: ToastItem["kind"], message: string) => void;
}

export function useAudioImportQueue({
  refreshMeetings,
  selectMeeting,
  setIsDrawerOpen,
  pushToast,
}: UseAudioImportQueueParams) {
  const [queue, setQueue] = useState<AudioImportQueueItem[]>([]);
  const [isDragOver, setIsDragOver] = useState(false);

  const cancelledJobIdsRef = useRef<Set<string>>(new Set());
  const startingJobIdRef = useRef<string | null>(null);
  const openedFirstMeetingRef = useRef(false);
  const callbacksRef = useRef({
    refreshMeetings,
    selectMeeting,
    setIsDrawerOpen,
    pushToast,
  });

  useEffect(() => {
    callbacksRef.current = {
      refreshMeetings,
      selectMeeting,
      setIsDrawerOpen,
      pushToast,
    };
  }, [refreshMeetings, selectMeeting, setIsDrawerOpen, pushToast]);

  const enqueuePaths = useCallback((rawPaths: string[]) => {
    const valid: string[] = [];
    const rejected: string[] = [];
    for (const p of rawPaths) {
      if (!p.trim()) continue;
      if (hasSupportedExtension(p)) valid.push(p);
      else rejected.push(extractFileName(p));
    }

    if (rejected.length > 0) {
      const sample = rejected.slice(0, 2).join(", ");
      const suffix = rejected.length > 2 ? ` (+${rejected.length - 2} more)` : "";
      callbacksRef.current.pushToast(
        "error",
        `Unsupported file format: ${sample}${suffix}. Supported: ${SUPPORTED_IMPORT_EXTENSIONS.join(", ")}.`
      );
    }

    if (valid.length === 0) return;

    const additions: AudioImportQueueItem[] = valid.map((filePath) => ({
      jobId: makeJobId(),
      filePath,
      fileName: extractFileName(filePath),
      status: "queued",
      percent: 0,
    }));

    setQueue((prev) => [...prev, ...additions]);
    if (additions.length > 1) {
      callbacksRef.current.pushToast(
        "info",
        `Queued ${additions.length} files for sequential import.`
      );
    }
  }, []);

  const openImportDialog = useCallback(async () => {
    if (!isTauriEnv()) {
      callbacksRef.current.pushToast(
        "error",
        "Audio file import is available in the desktop app."
      );
      return;
    }
    try {
      const selected = await open({
        multiple: true,
        filters: [
          {
            name: "Audio & Video",
            extensions: [...SUPPORTED_IMPORT_EXTENSIONS],
          },
        ],
      });
      if (!selected) return;
      const paths = Array.isArray(selected) ? selected : [selected];
      enqueuePaths(paths);
    } catch (e) {
      callbacksRef.current.pushToast("error", String(e));
    }
  }, [enqueuePaths]);

  const cancelItem = useCallback((jobId: string) => {
    cancelledJobIdsRef.current.add(jobId);
    let wasDecoding = false;
    setQueue((prev) =>
      prev.flatMap((item) => {
        if (item.jobId !== jobId) return [item];
        if (item.status === "queued") return [];
        if (item.status === "decoding") {
          wasDecoding = true;
          return [{ ...item, status: "cancelled" as const }];
        }
        return [item];
      })
    );
    if (wasDecoding) {
      void api.cancelAudioImport(jobId).catch(() => {});
    }
  }, []);

  const clearFinished = useCallback(() => {
    setQueue((prev) =>
      prev.filter(
        (item) =>
          item.status === "queued" ||
          item.status === "decoding" ||
          item.status === "transcribing"
      )
    );
  }, []);

  // Listen to backend decode progress and transcription completion to advance queue safely.
  useEffect(() => {
    let cancelled = false;
    const unlisteners: Array<() => void> = [];
    const track = (p: Promise<() => void>) => {
      void p.then((u) => {
        if (cancelled) u();
        else unlisteners.push(u);
      });
    };

    track(
      listenEvent<AudioImportProgressPayload>("audio-import-progress", (p) => {
        if (cancelled) return;
        setQueue((prev) =>
          prev.map((item) => {
            if (item.jobId !== p.jobId) return item;
            if (p.stage === "decoding" && item.status === "decoding") {
              return { ...item, percent: Math.max(0, Math.min(100, p.percent)) };
            }
            return item;
          })
        );
      })
    );

    track(
      listenEvent<string>("transcription-complete", (meetingId) => {
        if (cancelled) return;
        setQueue((prev) =>
          prev.map((item) =>
            item.status === "transcribing" && item.meetingId === meetingId
              ? { ...item, status: "done", percent: 100 }
              : item
          )
        );
      })
    );

    track(
      listenEvent<TranscriptionProgressPayload>("transcription-progress", (p) => {
        if (cancelled || p.stage !== "error") return;
        setQueue((prev) =>
          prev.map((item) =>
            item.status === "transcribing" && item.meetingId === p.meetingId
              ? { ...item, status: "error", error: p.message }
              : item
          )
        );
      })
    );

    return () => {
      cancelled = true;
      unlisteners.forEach((u) => u());
    };
  }, []);

  // Tauri v2 native window drag-and-drop listener.
  useEffect(() => {
    if (!isTauriEnv()) return;
    let cancelled = false;
    let unlisten: (() => void) | null = null;

    void import("@tauri-apps/api/webview")
      .then(({ getCurrentWebview }) =>
        getCurrentWebview().onDragDropEvent((event) => {
          if (cancelled) return;
          const payload = event.payload;
          if (payload.type === "enter" || payload.type === "over") {
            setIsDragOver(true);
          } else if (payload.type === "leave") {
            setIsDragOver(false);
          } else if (payload.type === "drop") {
            setIsDragOver(false);
            enqueuePaths(payload.paths);
          }
        })
      )
      .then((fn) => {
        if (cancelled) fn();
        else unlisten = fn;
      })
      .catch(() => {
        // Non-fatal in preview or restricted webviews.
      });

    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [enqueuePaths]);

  // Sequential GPU-safe runner: at most one item decoding or transcribing at a time.
  useEffect(() => {
    const hasActive = queue.some(
      (item) => item.status === "decoding" || item.status === "transcribing"
    );
    const next = queue.find((item) => item.status === "queued");

    if (!hasActive && !next) {
      openedFirstMeetingRef.current = false;
      return;
    }
    if (hasActive || !next || startingJobIdRef.current === next.jobId) return;

    startingJobIdRef.current = next.jobId;
    const job = next;

    setQueue((prev) =>
      prev.map((item) =>
        item.jobId === job.jobId ? { ...item, status: "decoding", percent: 0 } : item
      )
    );

    void (async () => {
      try {
        const meeting = await api.importAudioFile(job.filePath, undefined, job.jobId);
        await callbacksRef.current.refreshMeetings();
        if (!openedFirstMeetingRef.current) {
          openedFirstMeetingRef.current = true;
          await callbacksRef.current.selectMeeting(meeting.id);
          callbacksRef.current.setIsDrawerOpen(true);
        }
        const nextStatus: AudioImportJobStatus =
          meeting.status === "transcribing" ? "transcribing" : "done";
        setQueue((prev) =>
          prev.map((item) =>
            item.jobId === job.jobId
              ? {
                  ...item,
                  status: nextStatus,
                  percent: 100,
                  meetingId: meeting.id,
                }
              : item
          )
        );
      } catch (err) {
        const wasCancelled = cancelledJobIdsRef.current.has(job.jobId);
        cancelledJobIdsRef.current.delete(job.jobId);
        const message = err instanceof Error ? err.message : String(err);
        setQueue((prev) =>
          prev.map((item) =>
            item.jobId === job.jobId
              ? {
                  ...item,
                  status: wasCancelled ? "cancelled" : "error",
                  error: wasCancelled ? undefined : message,
                }
              : item
          )
        );
        if (!wasCancelled) {
          callbacksRef.current.pushToast(
            "error",
            `Failed to import "${job.fileName}": ${message}`
          );
        }
      } finally {
        if (startingJobIdRef.current === job.jobId) {
          startingJobIdRef.current = null;
        }
      }
    })();
  }, [queue]);

  return {
    queue,
    isDragOver,
    openImportDialog,
    enqueuePaths,
    cancelItem,
    clearFinished,
  };
}
