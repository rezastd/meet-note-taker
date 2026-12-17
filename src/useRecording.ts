import { useCallback, useEffect, useRef, useState } from "react";
import type { MeetingDetail, MeetingSummary, ToastItem } from "./types";
import { api } from "./lib";

interface UseRecordingParams {
  activeMeeting: MeetingDetail | null;
  activeMeetingIdRef: React.MutableRefObject<string | null>;
  refreshMeetings: () => Promise<MeetingSummary[]>;
  setActiveMeeting: React.Dispatch<React.SetStateAction<MeetingDetail | null>>;
  setPlaybackTimeMs: React.Dispatch<React.SetStateAction<number | null>>;
  setIsAudioPlaying: React.Dispatch<React.SetStateAction<boolean>>;
  setIsDrawerOpen: React.Dispatch<React.SetStateAction<boolean>>;
  setTranscriptionProgress: React.Dispatch<React.SetStateAction<string | null>>;
  setLiveNotesStatusText: React.Dispatch<React.SetStateAction<string | null>>;
  setLiveNotesErrorText: React.Dispatch<React.SetStateAction<string | null>>;
  setLiveNotesStreamText: React.Dispatch<React.SetStateAction<string>>;
  pushToast: (kind: ToastItem["kind"], message: string) => void;
}

function getDraftMeetingId(
  reuseActiveIfDraft: boolean,
  activeMeeting: MeetingDetail | null
): string | undefined {
  if (!reuseActiveIfDraft || !activeMeeting) return undefined;
  if (activeMeeting.status !== "draft" || activeMeeting.audioPath) return undefined;
  return activeMeeting.id;
}

export function useRecording({
  activeMeeting,
  activeMeetingIdRef,
  refreshMeetings,
  setActiveMeeting,
  setPlaybackTimeMs,
  setIsAudioPlaying,
  setIsDrawerOpen,
  setTranscriptionProgress,
  setLiveNotesStatusText,
  setLiveNotesErrorText,
  setLiveNotesStreamText,
  pushToast,
}: UseRecordingParams) {
  const [isRecording, setIsRecording] = useState(false);
  const [isPaused, setIsPaused] = useState(false);
  const [recordingMeetingId, setRecordingMeetingId] = useState<string | null>(null);
  const [elapsedSecs, setElapsedSecs] = useState(0);
  const [micLevel, setMicLevel] = useState(0);
  const [systemLevel, setSystemLevel] = useState(0);
  const [detectedApp, setDetectedApp] = useState<string | null>(null);

  const isRecordingRef = useRef(false);
  useEffect(() => {
    isRecordingRef.current = isRecording;
  }, [isRecording]);

  const handleStartRecording = useCallback(
    async (reuseActiveIfDraft = false) => {
      setDetectedApp(null);
      try {
        const targetId = getDraftMeetingId(reuseActiveIfDraft, activeMeeting);
        const detail = await api.startRecording(targetId);
        setIsRecording(true);
        setIsPaused(false);
        setRecordingMeetingId(detail.id);
        setElapsedSecs(0);
        setPlaybackTimeMs(null);
        setIsAudioPlaying(false);
        setTranscriptionProgress(null);
        setLiveNotesStatusText(null);
        setLiveNotesErrorText(null);
        setLiveNotesStreamText("");
        setActiveMeeting(detail);
        setIsDrawerOpen(true);
        await refreshMeetings();
      } catch (e) {
        pushToast("error", String(e));
      }
    },
    [
      activeMeeting,
      refreshMeetings,
      setActiveMeeting,
      setPlaybackTimeMs,
      setIsAudioPlaying,
      setIsDrawerOpen,
      setTranscriptionProgress,
      setLiveNotesStatusText,
      setLiveNotesErrorText,
      setLiveNotesStreamText,
      pushToast,
    ]
  );

  const handleResumeMeeting = useCallback(async () => {
    if (!activeMeeting || isRecording || activeMeeting.status !== "ready") return;
    setDetectedApp(null);
    try {
      const detail = await api.startRecording(activeMeeting.id);
      setIsRecording(true);
      setIsPaused(false);
      setRecordingMeetingId(detail.id);
      setElapsedSecs(detail.durationSecs);
      setPlaybackTimeMs(null);
      setIsAudioPlaying(false);
      setTranscriptionProgress(null);
      setLiveNotesStatusText(null);
      setLiveNotesErrorText(null);
      setLiveNotesStreamText("");
      setActiveMeeting(detail);
      setIsDrawerOpen(true);
      await refreshMeetings();
    } catch (e) {
      pushToast("error", String(e));
    }
  }, [
    activeMeeting,
    isRecording,
    refreshMeetings,
    setActiveMeeting,
    setPlaybackTimeMs,
    setIsAudioPlaying,
    setIsDrawerOpen,
    setTranscriptionProgress,
    setLiveNotesStatusText,
    setLiveNotesErrorText,
    setLiveNotesStreamText,
    pushToast,
  ]);

  const handleStopRecording = useCallback(async () => {
    try {
      const detail = await api.stopRecording(true);
      setIsRecording(false);
      setIsPaused(false);
      setRecordingMeetingId(null);
      setMicLevel(0);
      setSystemLevel(0);
      setLiveNotesStatusText(null);
      setLiveNotesErrorText(null);
      setLiveNotesStreamText("");
      if (!activeMeetingIdRef.current || activeMeetingIdRef.current === detail.id) {
        setActiveMeeting(detail);
      }
      await refreshMeetings();
    } catch (e) {
      pushToast("error", String(e));
    }
  }, [
    activeMeetingIdRef,
    refreshMeetings,
    setActiveMeeting,
    setLiveNotesStatusText,
    setLiveNotesErrorText,
    setLiveNotesStreamText,
    pushToast,
  ]);

  const handlePauseRecording = useCallback(async () => {
    try {
      const status = await api.pauseRecording();
      setIsPaused(status.isPaused);
      setMicLevel(0);
      setSystemLevel(0);
    } catch (e) {
      pushToast("error", String(e));
    }
  }, [pushToast]);

  const handleResumeRecording = useCallback(async () => {
    try {
      const status = await api.resumeRecording();
      setIsPaused(status.isPaused);
    } catch (e) {
      pushToast("error", String(e));
    }
  }, [pushToast]);

  return {
    isRecording,
    setIsRecording,
    isPaused,
    setIsPaused,
    recordingMeetingId,
    setRecordingMeetingId,
    elapsedSecs,
    setElapsedSecs,
    micLevel,
    setMicLevel,
    systemLevel,
    setSystemLevel,
    detectedApp,
    setDetectedApp,
    isRecordingRef,
    handleStartRecording,
    handleResumeMeeting,
    handleStopRecording,
    handlePauseRecording,
    handleResumeRecording,
  };
}
