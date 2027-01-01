import { useEffect, useRef } from "react";
import type {
  AudioCaptureWarningPayload,
  AudioLevelPayload,
  AutoEnhanceStatusPayload,
  BookmarkAddedPayload,
  LiveNotesStatusPayload,
  LiveNotesUpdatedPayload,
  LiveSttStatusPayload,
  LlmStreamChunkPayload,
  MeetingDetail,
  MeetingDetectedPayload,
  MeetingSummary,
  MeetingSyncState,
  MeetingSyncUpdatedPayload,
  MeetingUpdatedPayload,
  ToastItem,
  TranscriptSegment,
  TranscriptionProgressPayload,
} from "./types";
import { api, listenEvent } from "./lib";
import type { StreamIdsRefValue } from "./useLlmActions";

export function appendLiveSegment(
  prev: MeetingDetail | null,
  seg: TranscriptSegment
): MeetingDetail | null {
  if (!prev || prev.id !== seg.meetingId) return prev;
  if (prev.segments.some((s) => s.id === seg.id)) return prev;
  const hasSpeaker = prev.speakers.some((s) => s.speakerKey === seg.speakerKey);
  const nextSpeakers = hasSpeaker
    ? prev.speakers
    : [
        ...prev.speakers,
        {
          id: `live-${seg.speakerKey}`,
          meetingId: prev.id,
          speakerKey: seg.speakerKey,
          displayName: seg.speakerKey === "you" ? "You" : "Remote",
          color: seg.speakerKey === "you" ? "#1F5E4B" : "#3B6E8C",
        },
      ];
  return { ...prev, speakers: nextSpeakers, segments: [...prev.segments, seg] };
}

function resolveLiveNotesLabel(p: LiveNotesStatusPayload): string | null {
  if (p.status === "updating") return "Updating notes...";
  if (p.status === "updated" && p.updatedAt) {
    const timeStr = new Date(p.updatedAt).toLocaleTimeString(undefined, {
      hour: "2-digit",
      minute: "2-digit",
    });
    return `Updated ${timeStr}`;
  }
  if (p.status === "paused") return p.message || "Paused (manual edits)";
  if (p.status === "error") return "Auto-notes error";
  return null;
}

function applyLiveSttStatus(
  p: LiveSttStatusPayload,
  activeId: string | null,
  setTranscriptionProgress: React.Dispatch<React.SetStateAction<string | null>>
) {
  if (p.meetingId !== activeId) return;
  if (p.status === "error" || p.status === "warning") setTranscriptionProgress(p.message);
  else if (p.status === "active") setTranscriptionProgress(null);
}

function applyLiveNotesStatus(
  p: LiveNotesStatusPayload,
  activeId: string | null,
  setLiveNotesStreamText: React.Dispatch<React.SetStateAction<string>>,
  setLiveNotesStatusText: React.Dispatch<React.SetStateAction<string | null>>,
  setLiveNotesErrorText: React.Dispatch<React.SetStateAction<string | null>>
) {
  if (p.meetingId !== activeId) return;
  if (p.status === "idle") {
    setLiveNotesStreamText("");
    setLiveNotesStatusText(null);
    setLiveNotesErrorText(null);
    return;
  }
  const label = resolveLiveNotesLabel(p);
  if (label === null) return;
  setLiveNotesStreamText("");
  setLiveNotesStatusText(label);
  setLiveNotesErrorText(
    p.status === "error" ? p.message || "Failed to update live notes" : null
  );
}

function applyLiveNotesUpdate(
  p: LiveNotesUpdatedPayload,
  activeId: string | null,
  setLiveNotesStreamText: React.Dispatch<React.SetStateAction<string>>,
  setActiveMeeting: React.Dispatch<React.SetStateAction<MeetingDetail | null>>,
  refreshMeetings: () => Promise<MeetingSummary[]>
) {
  if (p.meetingId === activeId) {
    setLiveNotesStreamText("");
    setActiveMeeting((prev) =>
      prev && prev.id === p.meetingId
        ? {
            ...prev,
            enhancedNotes: p.enhancedNotes,
            updatedAt: p.updatedAt,
            ...(p.title ? { title: p.title } : {}),
          }
        : prev
    );
  }
  if (p.title) {
    void refreshMeetings();
  }
}

function applyTranscriptionProgress(
  p: TranscriptionProgressPayload,
  setTranscriptionProgress: React.Dispatch<React.SetStateAction<string | null>>,
  pushToast: (kind: ToastItem["kind"], message: string) => void
) {
  if (p.stage === "completed") {
    setTranscriptionProgress(null);
  } else if (p.stage === "error") {
    setTranscriptionProgress(null);
    pushToast("error", p.message);
  } else if (p.stage === "warning") {
    pushToast("info", p.message);
  } else {
    setTranscriptionProgress(p.message);
  }
}

function applyAutoEnhanceStatus(
  p: AutoEnhanceStatusPayload,
  activeStreamIdRef: React.MutableRefObject<StreamIdsRefValue>,
  setEnhanceStreamId: React.Dispatch<React.SetStateAction<string | null>>,
  setEnhancingMeetingId: React.Dispatch<React.SetStateAction<string | null>>,
  setEnhanceStreamText: React.Dispatch<React.SetStateAction<string>>,
  pushToast: (kind: ToastItem["kind"], message: string) => void
) {
  if (p.status === "started") {
    activeStreamIdRef.current.enhance = p.streamId;
    setEnhanceStreamId(p.streamId);
    setEnhancingMeetingId(p.meetingId);
    setEnhanceStreamText("");
    return;
  }
  if (activeStreamIdRef.current.enhance !== p.streamId) return;

  activeStreamIdRef.current.enhance = undefined;
  setEnhanceStreamId(null);
  setEnhancingMeetingId(null);
  setEnhanceStreamText("");
  if (p.status === "error" && p.message) {
    pushToast("info", `Auto-enhance skipped: ${p.message}`);
  } else if (p.status === "cancelled") {
    pushToast("info", "Auto-enhance stopped.");
  }
}

function applyLlmStreamChunk(
  chunk: LlmStreamChunkPayload,
  refs: {
    activeStreamIdRef: React.MutableRefObject<StreamIdsRefValue>;
    activeMeetingIdRef: React.MutableRefObject<string | null>;
    enhancingMeetingIdRef: React.MutableRefObject<string | null>;
    askingMeetingIdRef: React.MutableRefObject<string | null>;
  },
  setters: {
    setEnhanceStreamText: React.Dispatch<React.SetStateAction<string>>;
    setQaStreamingText: React.Dispatch<React.SetStateAction<string>>;
    setLibraryStreamingText: React.Dispatch<React.SetStateAction<string>>;
    setLiveNotesStreamText: React.Dispatch<React.SetStateAction<string>>;
  }
) {
  if (chunk.done) return;
  const activeId = refs.activeMeetingIdRef.current;

  if (chunk.streamId === refs.activeStreamIdRef.current.enhance) {
    const enhId = refs.enhancingMeetingIdRef.current;
    if (!enhId || enhId === activeId) {
      setters.setEnhanceStreamText((prev) => prev + chunk.delta);
    }
    return;
  }

  if (chunk.streamId === refs.activeStreamIdRef.current.qa) {
    const askId = refs.askingMeetingIdRef.current;
    if (!askId || askId === activeId) {
      setters.setQaStreamingText((prev) => prev + chunk.delta);
    }
    return;
  }

  if (chunk.streamId === refs.activeStreamIdRef.current.libqa) {
    setters.setLibraryStreamingText((prev) => prev + chunk.delta);
    return;
  }

  if (chunk.streamId.startsWith("live-notes-") && chunk.meetingId === activeId) {
    setters.setLiveNotesStreamText((prev) => prev + chunk.delta);
  }
}

async function applyMeetingUpdated(
  p: MeetingUpdatedPayload,
  activeId: string | null,
  refreshMeetings: () => Promise<MeetingSummary[]>,
  setActiveMeeting: React.Dispatch<React.SetStateAction<MeetingDetail | null>>,
  pushToast: (kind: ToastItem["kind"], message: string) => void
) {
  await refreshMeetings();
  if (p.meetingId === activeId) {
    setActiveMeeting(await api.getMeeting(p.meetingId));
  }
  if (p.reason === "auto-title" && p.title) {
    pushToast("info", `Titled meeting "${p.title}"`);
  }
}

function handleTrayToggle(
  isRecording: boolean,
  start: (reuseActiveIfDraft?: boolean) => Promise<void>,
  stop: () => Promise<void>
) {
  if (isRecording) void stop();
  else void start(true);
}

interface UseTauriEventsParams {
  activeMeetingIdRef: React.MutableRefObject<string | null>;
  activeStreamIdRef: React.MutableRefObject<StreamIdsRefValue>;
  enhancingMeetingIdRef: React.MutableRefObject<string | null>;
  askingMeetingIdRef: React.MutableRefObject<string | null>;
  isRecordingRef: React.MutableRefObject<boolean>;
  setActiveMeeting: React.Dispatch<React.SetStateAction<MeetingDetail | null>>;
  setMicLevel: React.Dispatch<React.SetStateAction<number>>;
  setSystemLevel: React.Dispatch<React.SetStateAction<number>>;
  setElapsedSecs: React.Dispatch<React.SetStateAction<number>>;
  setIsPaused: React.Dispatch<React.SetStateAction<boolean>>;
  setTranscriptionProgress: React.Dispatch<React.SetStateAction<string | null>>;
  setLiveNotesStatusText: React.Dispatch<React.SetStateAction<string | null>>;
  setLiveNotesErrorText: React.Dispatch<React.SetStateAction<string | null>>;
  setLiveNotesStreamText: React.Dispatch<React.SetStateAction<string>>;
  setEnhanceStreamId: React.Dispatch<React.SetStateAction<string | null>>;
  setEnhancingMeetingId: React.Dispatch<React.SetStateAction<string | null>>;
  setEnhanceStreamText: React.Dispatch<React.SetStateAction<string>>;
  setQaStreamingText: React.Dispatch<React.SetStateAction<string>>;
  setLibraryStreamingText: React.Dispatch<React.SetStateAction<string>>;
  setDetectedApp: React.Dispatch<React.SetStateAction<string | null>>;
  setActiveSyncStates: React.Dispatch<React.SetStateAction<MeetingSyncState[]>>;
  refreshMeetings: () => Promise<MeetingSummary[]>;
  handleStartRecording: (reuseActiveIfDraft?: boolean) => Promise<void>;
  handleStopRecording: () => Promise<void>;
  onRecordingStopped?: () => void;
  onBookmarkAdded?: (payload: BookmarkAddedPayload) => void;
  pushToast: (kind: ToastItem["kind"], message: string) => void;
}

export function useTauriEvents(params: UseTauriEventsParams) {
  const {
    activeMeetingIdRef,
    activeStreamIdRef,
    enhancingMeetingIdRef,
    askingMeetingIdRef,
    isRecordingRef,
    setActiveMeeting,
    setMicLevel,
    setSystemLevel,
    setElapsedSecs,
    setIsPaused,
    setTranscriptionProgress,
    setLiveNotesStatusText,
    setLiveNotesErrorText,
    setLiveNotesStreamText,
    setEnhanceStreamId,
    setEnhancingMeetingId,
    setEnhanceStreamText,
    setQaStreamingText,
    setLibraryStreamingText,
    setDetectedApp,
    setActiveSyncStates,
    refreshMeetings,
    handleStartRecording,
    handleStopRecording,
    onRecordingStopped,
    onBookmarkAdded,
    pushToast,
  } = params;

  const callbacksRef = useRef({
    refreshMeetings,
    handleStartRecording,
    handleStopRecording,
    onRecordingStopped,
    onBookmarkAdded,
    pushToast,
  });

  useEffect(() => {
    callbacksRef.current = {
      refreshMeetings,
      handleStartRecording,
      handleStopRecording,
      onRecordingStopped,
      onBookmarkAdded,
      pushToast,
    };
  }, [
    refreshMeetings,
    handleStartRecording,
    handleStopRecording,
    onRecordingStopped,
    onBookmarkAdded,
    pushToast,
  ]);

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
      listenEvent<AudioLevelPayload>("audio-level", (p) => {
        if (cancelled) return;
        setMicLevel(p.micLevel);
        setSystemLevel(p.systemLevel);
        setElapsedSecs(p.elapsedSecs);
        setIsPaused(p.isPaused);
      })
    );

    track(
      listenEvent<AudioCaptureWarningPayload>("audio-capture-warning", (p) => {
        if (cancelled) return;
        callbacksRef.current.pushToast("error", p.message);
      })
    );

    track(
      listenEvent<TranscriptSegment>("transcript-segment", (seg) => {
        if (cancelled) return;
        if (seg.meetingId === activeMeetingIdRef.current) {
          setActiveMeeting((prev) => appendLiveSegment(prev, seg));
        }
      })
    );

    track(
      listenEvent<LiveSttStatusPayload>("live-stt-status", (p) => {
        if (cancelled) return;
        applyLiveSttStatus(p, activeMeetingIdRef.current, setTranscriptionProgress);
      })
    );

    track(
      listenEvent<LiveNotesStatusPayload>("live-notes-status", (p) => {
        if (cancelled) return;
        applyLiveNotesStatus(
          p,
          activeMeetingIdRef.current,
          setLiveNotesStreamText,
          setLiveNotesStatusText,
          setLiveNotesErrorText
        );
      })
    );

    track(
      listenEvent<LiveNotesUpdatedPayload>("live-notes-updated", (p) => {
        if (cancelled) return;
        applyLiveNotesUpdate(
          p,
          activeMeetingIdRef.current,
          setLiveNotesStreamText,
          setActiveMeeting,
          callbacksRef.current.refreshMeetings
        );
      })
    );

    track(
      listenEvent<TranscriptionProgressPayload>("transcription-progress", (p) => {
        if (cancelled) return;
        applyTranscriptionProgress(p, setTranscriptionProgress, callbacksRef.current.pushToast);
      })
    );

    track(
      listenEvent<string>("transcription-complete", async (meetingId) => {
        if (cancelled) return;
        setTranscriptionProgress(null);
        await callbacksRef.current.refreshMeetings();
        if (cancelled) return;
        if (meetingId === activeMeetingIdRef.current) {
          const fresh = await api.getMeeting(meetingId);
          if (!cancelled) setActiveMeeting(fresh);
        }
      })
    );

    track(
      listenEvent<AutoEnhanceStatusPayload>("auto-enhance-status", (p) => {
        if (cancelled) return;
        applyAutoEnhanceStatus(
          p,
          activeStreamIdRef,
          setEnhanceStreamId,
          setEnhancingMeetingId,
          setEnhanceStreamText,
          callbacksRef.current.pushToast
        );
      })
    );

    track(
      listenEvent<MeetingUpdatedPayload>("meeting-updated", (p) => {
        if (cancelled) return;
        void applyMeetingUpdated(
          p,
          activeMeetingIdRef.current,
          callbacksRef.current.refreshMeetings,
          setActiveMeeting,
          callbacksRef.current.pushToast
        );
      })
    );

    track(
      listenEvent<MeetingSyncUpdatedPayload>("meeting-sync-updated", (p) => {
        if (p.meetingId !== activeMeetingIdRef.current || !p.state) return;
        const nextState = p.state;
        setActiveSyncStates((prev) => {
          const idx = prev.findIndex((s) => s.targetId === nextState.targetId);
          if (idx >= 0) {
            const copy = [...prev];
            copy[idx] = nextState;
            return copy;
          }
          return [...prev, nextState];
        });
      })
    );

    track(
      listenEvent<LlmStreamChunkPayload>("llm-stream-chunk", (chunk) => {
        if (cancelled) return;
        applyLlmStreamChunk(
          chunk,
          { activeStreamIdRef, activeMeetingIdRef, enhancingMeetingIdRef, askingMeetingIdRef },
          { setEnhanceStreamText, setQaStreamingText, setLibraryStreamingText, setLiveNotesStreamText }
        );
      })
    );

    track(
      listenEvent<MeetingDetectedPayload>("meeting-detected", (p) => {
        if (cancelled) return;
        if (!isRecordingRef.current) setDetectedApp(p.appName);
      })
    );

    track(
      listenEvent<string>("tray-toggle-recording", () => {
        if (cancelled) return;
        handleTrayToggle(
          isRecordingRef.current,
          callbacksRef.current.handleStartRecording,
          callbacksRef.current.handleStopRecording
        );
      })
    );

    track(
      listenEvent<boolean>("recording-state-changed", (recording) => {
        if (cancelled) return;
        if (!recording && isRecordingRef.current) {
          callbacksRef.current.onRecordingStopped?.();
          void callbacksRef.current.refreshMeetings();
          const aid = activeMeetingIdRef.current;
          if (aid) {
            void api
              .getMeeting(aid)
              .then((fresh) => {
                if (!cancelled && activeMeetingIdRef.current === aid) {
                  setActiveMeeting(fresh);
                }
              })
              .catch(() => {});
          }
        }
      })
    );

    track(
      listenEvent<boolean>("recording-paused-changed", (paused) => {
        if (cancelled) return;
        setIsPaused(paused);
      })
    );

    track(
      listenEvent<{ meetingId: string; formattedLine: string }>(
        "meeting-quick-note-added",
        (p) => {
          if (cancelled) return;
          if (p.meetingId === activeMeetingIdRef.current) {
            setActiveMeeting((prev) => {
              if (!prev || prev.id !== p.meetingId) return prev;
              const nextManual = prev.manualNotes.trim()
                ? `${prev.manualNotes.trimEnd()}\n${p.formattedLine}`
                : p.formattedLine;
              return { ...prev, manualNotes: nextManual };
            });
          }
          if (typeof window !== "undefined") {
            window.dispatchEvent(new CustomEvent("folio:bookmark-added", { detail: p }));
          }
        }
      )
    );

    track(
      listenEvent<BookmarkAddedPayload>("meeting-bookmark-added", (p) => {
        if (cancelled) return;
        if (p.meetingId === activeMeetingIdRef.current) {
          setActiveMeeting((prev) => {
            if (!prev || prev.id !== p.meetingId) return prev;
            const hasBookmark = prev.bookmarks.some((b) => b.id === p.bookmark.id);
            if (hasBookmark) return prev;
            const nextManual = prev.manualNotes.trim()
              ? `${prev.manualNotes.trimEnd()}\n${p.formattedLine}`
              : p.formattedLine;
            return {
              ...prev,
              bookmarks: [...prev.bookmarks, p.bookmark].sort(
                (a, b) => a.timestampMs - b.timestampMs
              ),
              manualNotes: nextManual,
            };
          });
        }
        if (typeof window !== "undefined") {
          window.dispatchEvent(new CustomEvent("folio:bookmark-added", { detail: p }));
        }
        callbacksRef.current.onBookmarkAdded?.(p);
      })
    );

    return () => {
      cancelled = true;
      unlisteners.forEach((fn) => fn());
    };
  }, []);
}
