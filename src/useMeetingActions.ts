import { useCallback } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import type {
  AppSettings,
  MeetingDetail,
  MeetingPatch,
  MeetingSummary,
  Speaker,
  ToastItem,
  TranscriptSegment,
} from "./types";
import { api, isTauriEnv } from "./lib";

function appendSpeakerToMeeting(
  prev: MeetingDetail | null,
  targetId: string,
  speaker: Speaker
): MeetingDetail | null {
  if (!prev || prev.id !== targetId) return prev;
  return { ...prev, speakers: [...prev.speakers, speaker] };
}

function replaceSegmentInMeeting(
  prev: MeetingDetail | null,
  targetId: string,
  updatedSeg: TranscriptSegment
): MeetingDetail | null {
  if (!prev || prev.id !== targetId) return prev;
  return {
    ...prev,
    segments: prev.segments.map((s) => (s.id === updatedSeg.id ? updatedSeg : s)),
  };
}

interface UseMeetingActionsParams {
  activeMeeting: MeetingDetail | null;
  activeMeetingIdRef: React.MutableRefObject<string | null>;
  settings: AppSettings | null;
  pendingDeleteMeeting: MeetingSummary | null;
  setPendingDeleteMeeting: React.Dispatch<React.SetStateAction<MeetingSummary | null>>;
  setActiveMeeting: React.Dispatch<React.SetStateAction<MeetingDetail | null>>;
  setPlaybackTimeMs: React.Dispatch<React.SetStateAction<number | null>>;
  setIsAudioPlaying: React.Dispatch<React.SetStateAction<boolean>>;
  setIsDrawerOpen: React.Dispatch<React.SetStateAction<boolean>>;
  setSettings: React.Dispatch<React.SetStateAction<AppSettings | null>>;
  setLiveNotesStatusText: React.Dispatch<React.SetStateAction<string | null>>;
  setLiveNotesErrorText: React.Dispatch<React.SetStateAction<string | null>>;
  refreshMeetings: () => Promise<MeetingSummary[]>;
  selectMeeting: (id: string) => Promise<void>;
  pushToast: (kind: ToastItem["kind"], message: string) => void;
}

export function useMeetingActions({
  activeMeeting,
  activeMeetingIdRef,
  settings,
  pendingDeleteMeeting,
  setPendingDeleteMeeting,
  setActiveMeeting,
  setPlaybackTimeMs,
  setIsAudioPlaying,
  setIsDrawerOpen,
  setSettings,
  setLiveNotesStatusText,
  setLiveNotesErrorText,
  refreshMeetings,
  selectMeeting,
  pushToast,
}: UseMeetingActionsParams) {
  const handleNewMeeting = async (folderId?: string | null) => {
    try {
      const m = await api.createMeeting(
        folderId && folderId !== "__unfiled__" ? { folderId } : undefined
      );
      await refreshMeetings();
      setPlaybackTimeMs(null);
      setIsAudioPlaying(false);
      setActiveMeeting(m);
    } catch (e) {
      pushToast("error", String(e));
    }
  };

  const handleImportAudio = async () => {
    if (!isTauriEnv()) {
      pushToast("error", "Audio file import is available in the desktop app.");
      return;
    }
    try {
      const selected = await open({
        multiple: false,
        filters: [
          {
            name: "Audio & Video",
            extensions: ["wav", "mp3", "m4a", "flac", "ogg", "mp4", "webm"],
          },
        ],
      });
      if (typeof selected === "string") {
        const m = await api.importAudioFile(selected);
        await refreshMeetings();
        setPlaybackTimeMs(null);
        setIsAudioPlaying(false);
        setActiveMeeting(m);
        setIsDrawerOpen(true);
      }
    } catch (e) {
      pushToast("error", String(e));
    }
  };

  const handleConfirmDeleteMeeting = async () => {
    const target = pendingDeleteMeeting;
    if (!target) return;
    setPendingDeleteMeeting(null);
    try {
      await api.deleteMeeting(target.id);
      const list = await refreshMeetings();
      if (activeMeetingIdRef.current === target.id) {
        setPlaybackTimeMs(null);
        setIsAudioPlaying(false);
        if (list.length > 0) await selectMeeting(list[0].id);
        else setActiveMeeting(null);
      }
      pushToast("info", `Deleted "${target.title}".`);
    } catch (e) {
      pushToast("error", String(e));
    }
  };

  const handleUpdateMeeting = useCallback(
    async (meetingId: string, patch: MeetingPatch) => {
      try {
        const updated = await api.updateMeeting({ id: meetingId, ...patch });
        if (activeMeetingIdRef.current === meetingId) setActiveMeeting(updated);
        await refreshMeetings();
      } catch (e) {
        pushToast("error", String(e));
      }
    },
    [activeMeetingIdRef, refreshMeetings, setActiveMeeting, pushToast]
  );

  const handleRenameSpeaker = async (
    speakerKey: string,
    newName: string,
    rememberVoice?: boolean
  ) => {
    if (!activeMeeting) return;
    const targetId = activeMeeting.id;
    try {
      const speakers = await api.renameSpeaker(targetId, speakerKey, newName, rememberVoice);
      if (activeMeetingIdRef.current === targetId) {
        setActiveMeeting((prev) => (prev && prev.id === targetId ? { ...prev, speakers } : prev));
      }
    } catch (e) {
      pushToast("error", String(e));
    }
  };

  const handleDismissSpeakerSuggestion = async (speakerKey: string) => {
    if (!activeMeeting) return;
    const targetId = activeMeeting.id;
    try {
      const speakers = await api.dismissSpeakerSuggestion(targetId, speakerKey);
      if (activeMeetingIdRef.current === targetId) {
        setActiveMeeting((prev) => (prev && prev.id === targetId ? { ...prev, speakers } : prev));
      }
    } catch (e) {
      pushToast("error", String(e));
    }
  };

  const handleAddSpeaker = async (displayName: string): Promise<Speaker | null> => {
    if (!activeMeeting) return null;
    const targetId = activeMeeting.id;
    try {
      const created = await api.addSpeaker(targetId, displayName);
      if (activeMeetingIdRef.current === targetId) {
        setActiveMeeting((prev) => appendSpeakerToMeeting(prev, targetId, created));
      }
      return created;
    } catch (e) {
      pushToast("error", String(e));
      return null;
    }
  };

  const handleMergeSpeakers = async (fromSpeakerKey: string, intoSpeakerKey: string) => {
    if (!activeMeeting) return;
    const targetId = activeMeeting.id;
    try {
      const updated = await api.mergeSpeakers(targetId, fromSpeakerKey, intoSpeakerKey);
      if (activeMeetingIdRef.current === targetId) setActiveMeeting(updated);
      await refreshMeetings();
      pushToast("info", "Merged speaker segments.");
    } catch (e) {
      pushToast("error", String(e));
    }
  };

  const handleUpdateSegment = async (
    segmentId: string,
    patch: { text?: string; speakerKey?: string }
  ) => {
    if (!activeMeeting) return;
    const targetId = activeMeeting.id;
    try {
      const updatedSeg = await api.updateTranscriptSegment({
        meetingId: targetId,
        segmentId,
        ...patch,
      });
      if (activeMeetingIdRef.current === targetId) {
        setActiveMeeting((prev) => replaceSegmentInMeeting(prev, targetId, updatedSeg));
      }
      await refreshMeetings();
    } catch (e) {
      pushToast("error", String(e));
    }
  };

  const handleRetranscribe = async () => {
    if (!activeMeeting) return;
    const targetId = activeMeeting.id;
    try {
      setActiveMeeting((prev) =>
        prev && prev.id === targetId ? { ...prev, status: "transcribing" } : prev
      );
      await api.retranscribeMeeting(targetId);
    } catch (e) {
      pushToast("error", String(e));
      if (activeMeetingIdRef.current === targetId) {
        setActiveMeeting(await api.getMeeting(targetId));
      }
    }
  };

  const handleToggleLiveNotes = async () => {
    if (!settings) return;
    const next = !settings.liveNotesEnabled;
    const updated = await api.updateSettings({ live_notes_enabled: String(next) });
    setSettings(updated);
    if (!next) {
      setLiveNotesStatusText(null);
      setLiveNotesErrorText(null);
    }
  };

  const handleApplyGlossary = async () => {
    if (!activeMeeting) return;
    const targetId = activeMeeting.id;
    try {
      const res = await api.applyGlossaryToMeeting(targetId);
      if (activeMeetingIdRef.current === targetId) {
        setActiveMeeting(res.meeting);
      }
      await refreshMeetings();
      pushToast(
        "info",
        res.updatedCount === 0
          ? "No glossary replacements matched this transcript."
          : `Updated ${res.updatedCount} ${res.updatedCount === 1 ? "segment" : "segments"} using glossary.`
      );
    } catch (e) {
      pushToast("error", String(e));
    }
  };

  const handleAddPlaybackBookmark = useCallback(
    async (timestampMs: number) => {
      const targetId = activeMeetingIdRef.current;
      if (!targetId) return;
      try {
        const bm = await api.addMeetingBookmark({ meetingId: targetId, timestampMs });
        if (!isTauriEnv()) {
          if (activeMeetingIdRef.current === targetId) {
            setActiveMeeting((prev) => {
              if (!prev || prev.id !== targetId) return prev;
              if (prev.bookmarks.some((b) => b.id === bm.id)) return prev;
              return {
                ...prev,
                bookmarks: [...prev.bookmarks, bm].sort((a, b) => a.timestampMs - b.timestampMs),
              };
            });
          }
          const totalSecs = Math.max(0, Math.floor(bm.timestampMs / 1000));
          const mins = String(Math.floor(totalSecs / 60)).padStart(2, "0");
          const secs = String(totalSecs % 60).padStart(2, "0");
          pushToast("success", `Bookmarked moment at ${mins}:${secs}`);
        }
      } catch (e) {
        pushToast("error", String(e));
      }
    },
    [activeMeetingIdRef, setActiveMeeting, pushToast]
  );

  const handleUpdateBookmark = useCallback(
    async (id: string, label: string) => {
      const targetId = activeMeetingIdRef.current;
      if (!targetId) return;
      try {
        const updated = await api.updateMeetingBookmark(id, label);
        if (activeMeetingIdRef.current === targetId) {
          setActiveMeeting((prev) => {
            if (!prev || prev.id !== targetId) return prev;
            return {
              ...prev,
              bookmarks: prev.bookmarks.map((b) => (b.id === updated.id ? updated : b)),
            };
          });
        }
      } catch (e) {
        pushToast("error", String(e));
      }
    },
    [activeMeetingIdRef, setActiveMeeting, pushToast]
  );

  const handleDeleteBookmark = useCallback(
    async (id: string) => {
      const targetId = activeMeetingIdRef.current;
      if (!targetId) return;
      try {
        await api.deleteMeetingBookmark(id);
        if (activeMeetingIdRef.current === targetId) {
          setActiveMeeting((prev) => {
            if (!prev || prev.id !== targetId) return prev;
            return {
              ...prev,
              bookmarks: prev.bookmarks.filter((b) => b.id !== id),
            };
          });
        }
        pushToast("info", "Removed bookmark.");
      } catch (e) {
        pushToast("error", String(e));
      }
    },
    [activeMeetingIdRef, setActiveMeeting, pushToast]
  );

  const completeOnboarding = async () => {
    setSettings(await api.updateSettings({ onboarding_completed: "true" }));
  };

  const handleTogglePin = useCallback(
    async (meetingId: string, pinned: boolean) => {
      try {
        const updated = await api.setMeetingPinned(meetingId, pinned);
        if (activeMeetingIdRef.current === meetingId) {
          setActiveMeeting(updated);
        }
        await refreshMeetings();
        pushToast("info", pinned ? "Pinned meeting." : "Unpinned meeting.");
      } catch (e) {
        pushToast("error", String(e));
      }
    },
    [activeMeetingIdRef, refreshMeetings, setActiveMeeting, pushToast]
  );

  const handleBulkMoveToFolder = useCallback(
    async (ids: string[], folderId: string | null) => {
      try {
        const count = await api.bulkMoveMeetingsToFolder(ids, folderId);
        if (activeMeetingIdRef.current && ids.includes(activeMeetingIdRef.current)) {
          setActiveMeeting((prev) => (prev ? { ...prev, folderId } : prev));
        }
        await refreshMeetings();
        pushToast(
          "success",
          `Moved ${count} ${count === 1 ? "meeting" : "meetings"}.`
        );
      } catch (e) {
        pushToast("error", String(e));
      }
    },
    [activeMeetingIdRef, refreshMeetings, setActiveMeeting, pushToast]
  );

  const handleBulkAddTag = useCallback(
    async (ids: string[], tag: string) => {
      try {
        const count = await api.bulkAddTagToMeetings(ids, tag);
        if (activeMeetingIdRef.current && ids.includes(activeMeetingIdRef.current)) {
          const refreshed = await api.getMeeting(activeMeetingIdRef.current);
          if (activeMeetingIdRef.current === refreshed.id) {
            setActiveMeeting(refreshed);
          }
        }
        await refreshMeetings();
        pushToast(
          "success",
          count === 0
            ? "Selected meetings already have that tag."
            : `Tagged ${count} ${count === 1 ? "meeting" : "meetings"} with #${tag.trim().toLowerCase()}.`
        );
      } catch (e) {
        pushToast("error", String(e));
      }
    },
    [activeMeetingIdRef, refreshMeetings, setActiveMeeting, pushToast]
  );

  const handleBulkDeleteMeetings = useCallback(
    async (ids: string[]) => {
      try {
        const count = await api.bulkDeleteMeetings(ids);
        const list = await refreshMeetings();
        if (activeMeetingIdRef.current && ids.includes(activeMeetingIdRef.current)) {
          setPlaybackTimeMs(null);
          setIsAudioPlaying(false);
          if (list.length > 0) await selectMeeting(list[0].id);
          else setActiveMeeting(null);
        }
        pushToast(
          "info",
          `Deleted ${count} ${count === 1 ? "meeting" : "meetings"}.`
        );
      } catch (e) {
        pushToast("error", String(e));
      }
    },
    [activeMeetingIdRef, refreshMeetings, selectMeeting, setActiveMeeting, setIsAudioPlaying, setPlaybackTimeMs, pushToast]
  );

  const handlePrepCalendarEvent = useCallback(
    async (eventId: string, folderId?: string | null) => {
      try {
        const meeting = await api.createMeetingFromCalendarEvent(
          eventId,
          folderId && folderId !== "__unfiled__" ? folderId : null
        );
        await refreshMeetings();
        setPlaybackTimeMs(null);
        setIsAudioPlaying(false);
        setActiveMeeting(meeting);
        setIsDrawerOpen(true);
      } catch (e) {
        pushToast("error", String(e));
      }
    },
    [refreshMeetings, setActiveMeeting, setIsAudioPlaying, setIsDrawerOpen, setPlaybackTimeMs, pushToast]
  );

  return {
    handleNewMeeting,
    handleImportAudio,
    handleConfirmDeleteMeeting,
    handleUpdateMeeting,
    handleTogglePin,
    handleBulkMoveToFolder,
    handleBulkAddTag,
    handleBulkDeleteMeetings,
    handlePrepCalendarEvent,
    handleRenameSpeaker,
    handleDismissSpeakerSuggestion,
    handleAddSpeaker,
    handleMergeSpeakers,
    handleUpdateSegment,
    handleRetranscribe,
    handleApplyGlossary,
    handleToggleLiveNotes,
    handleAddPlaybackBookmark,
    handleUpdateBookmark,
    handleDeleteBookmark,
    completeOnboarding,
  };
}
