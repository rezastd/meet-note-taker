import { useCallback, useEffect, useRef, useState } from "react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { CheckCircle2, FileAudio, Info, Mic, PanelLeftOpen, Plus, X } from "lucide-react";
import { api, isTauriEnv, listenEvent } from "./lib/tauri";
import type {
  AppSettings,
  AudioCaptureWarningPayload,
  AudioLevelPayload,
  AutoEnhanceStatusPayload,
  LiveNotesStatusPayload,
  LiveNotesUpdatedPayload,
  LiveSttStatusPayload,
  LlmStreamChunkPayload,
  MeetingDetail,
  MeetingDetectedPayload,
  MeetingSummary,
  MeetingUpdatedPayload,
  Speaker,
  Template,
  TranscriptSegment,
  TranscriptionProgressPayload,
} from "./types";
import { Sidebar } from "./components/Sidebar";
import { MeetingWorkspace, type MeetingPatch } from "./components/MeetingWorkspace";
import { RightDrawer } from "./components/RightDrawer";
import { RecordingBar } from "./components/RecordingBar";
import { SettingsModal } from "./components/SettingsModal";
import { ModelManagerModal } from "./components/ModelManagerModal";
import { OnboardingWizard } from "./components/OnboardingWizard";
import { MeetingDetectedBanner } from "./components/MeetingDetectedBanner";
import { ConfirmDialog } from "./components/ConfirmDialog";

interface ToastItem {
  id: string;
  kind: "error" | "success" | "info";
  message: string;
}

export function App() {
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [templates, setTemplates] = useState<Template[]>([]);
  const [meetings, setMeetings] = useState<MeetingSummary[]>([]);
  const [allTags, setAllTags] = useState<string[]>([]);
  const [selectedTag, setSelectedTag] = useState<string | null>(null);
  const [activeMeeting, setActiveMeeting] = useState<MeetingDetail | null>(null);
  const [searchQuery, setSearchQuery] = useState("");
  const [isSidebarOpen, setIsSidebarOpen] = useState(true);
  const [isDrawerOpen, setIsDrawerOpen] = useState(true);
  const [jumpRequest, setJumpRequest] = useState<{ ms: number; seq: number } | null>(null);

  const [isRecording, setIsRecording] = useState(false);
  const [isPaused, setIsPaused] = useState(false);
  const [recordingMeetingId, setRecordingMeetingId] = useState<string | null>(null);
  const [elapsedSecs, setElapsedSecs] = useState(0);
  const [micLevel, setMicLevel] = useState(0);
  const [systemLevel, setSystemLevel] = useState(0);

  const [transcriptionProgress, setTranscriptionProgress] = useState<string | null>(null);
  const [liveNotesStatusText, setLiveNotesStatusText] = useState<string | null>(null);
  const [liveNotesStreamText, setLiveNotesStreamText] = useState("");

  const [enhancingMeetingId, setEnhancingMeetingId] = useState<string | null>(null);
  const [enhanceStreamId, setEnhanceStreamId] = useState<string | null>(null);
  const [enhanceStreamText, setEnhanceStreamText] = useState("");

  const [askingMeetingId, setAskingMeetingId] = useState<string | null>(null);
  const [qaStreamId, setQaStreamId] = useState<string | null>(null);
  const [qaStreamingText, setQaStreamingText] = useState("");
  const [qaError, setQaError] = useState<{
    meetingId: string;
    question: string;
    message: string;
  } | null>(null);

  const [playbackTimeMs, setPlaybackTimeMs] = useState<number | null>(null);
  const [isAudioPlaying, setIsAudioPlaying] = useState(false);

  const [showSettings, setShowSettings] = useState(false);
  const [showModels, setShowModels] = useState(false);
  const [detectedApp, setDetectedApp] = useState<string | null>(null);
  const [pendingDeleteMeeting, setPendingDeleteMeeting] = useState<MeetingSummary | null>(null);
  const [toasts, setToasts] = useState<ToastItem[]>([]);

  const audioRef = useRef<HTMLAudioElement | null>(null);
  const activeStreamIdRef = useRef<{ enhance?: string; qa?: string }>({});
  const activeMeetingIdRef = useRef<string | null>(null);
  const enhancingMeetingIdRef = useRef<string | null>(null);
  const askingMeetingIdRef = useRef<string | null>(null);
  const isRecordingRef = useRef(false);

  useEffect(() => {
    activeMeetingIdRef.current = activeMeeting?.id ?? null;
  }, [activeMeeting?.id]);

  useEffect(() => {
    enhancingMeetingIdRef.current = enhancingMeetingId;
  }, [enhancingMeetingId]);

  useEffect(() => {
    askingMeetingIdRef.current = askingMeetingId;
  }, [askingMeetingId]);

  useEffect(() => {
    isRecordingRef.current = isRecording;
  }, [isRecording]);

  const dismissToast = useCallback((id: string) => {
    setToasts((prev) => prev.filter((t) => t.id !== id));
  }, []);

  const pushToast = useCallback((kind: ToastItem["kind"], message: string) => {
    const id = `toast-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`;
    setToasts((prev) => [...prev.slice(-3), { id, kind, message }]);
    if (kind !== "error") {
      setTimeout(() => {
        setToasts((prev) => prev.filter((t) => t.id !== id));
      }, 4200);
    }
  }, []);

  // Apply theme attribute
  useEffect(() => {
    const theme = settings?.theme || "system";
    if (theme === "light" || theme === "dark") {
      document.documentElement.setAttribute("data-theme", theme);
    } else {
      document.documentElement.removeAttribute("data-theme");
    }
  }, [settings?.theme]);

  const refreshMeetings = useCallback(
    async (q = searchQuery) => {
      const [list, tags] = await Promise.all([api.listMeetings(q), api.listAllTags()]);
      setMeetings(list);
      setAllTags(tags);
      setSelectedTag((cur) => (cur && !tags.includes(cur) ? null : cur));
      return list;
    },
    [searchQuery]
  );

  const selectMeeting = useCallback(async (id: string) => {
    setPlaybackTimeMs(null);
    setIsAudioPlaying(false);
    const detail = await api.getMeeting(id);
    setActiveMeeting(detail);
  }, []);

  // Initial load + crash recovery banner
  useEffect(() => {
    (async () => {
      try {
        const [s, tpls, list, tags, recStatus, recovered] = await Promise.all([
          api.getSettings(),
          api.listTemplates(),
          api.listMeetings(),
          api.listAllTags(),
          api.getRecordingStatus(),
          api.takeRecoveredMeetings(),
        ]);
        setSettings(s);
        setTemplates(tpls);
        setMeetings(list);
        setAllTags(tags);
        setIsRecording(recStatus.isRecording);
        setIsPaused(recStatus.isPaused);
        setRecordingMeetingId(recStatus.meetingId);
        if (recStatus.meetingId) {
          const detail = await api.getMeeting(recStatus.meetingId);
          setActiveMeeting(detail);
        } else if (list.length > 0) {
          const detail = await api.getMeeting(list[0].id);
          setActiveMeeting(detail);
        }
        if (recovered.length > 0) {
          const summary =
            recovered.length === 1
              ? `Recovered interrupted meeting "${recovered[0]}".`
              : `Recovered ${recovered.length} interrupted meetings after previous shutdown.`;
          pushToast("info", summary);
        }
      } catch (e) {
        pushToast("error", String(e));
      }
    })();
  }, [pushToast]);

  // Search debounce
  useEffect(() => {
    const t = setTimeout(() => {
      api.listMeetings(searchQuery).then(setMeetings).catch(() => {});
    }, 140);
    return () => clearTimeout(t);
  }, [searchQuery]);

  const handleStartRecording = useCallback(
    async (reuseActiveIfDraft = false) => {
      setDetectedApp(null);
      try {
        const targetId =
          reuseActiveIfDraft &&
          activeMeeting &&
          activeMeeting.status === "draft" &&
          !activeMeeting.audioPath
            ? activeMeeting.id
            : undefined;
        const detail = await api.startRecording(targetId);
        setIsRecording(true);
        setIsPaused(false);
        setRecordingMeetingId(detail.id);
        setElapsedSecs(0);
        setPlaybackTimeMs(null);
        setIsAudioPlaying(false);
        setActiveMeeting(detail);
        setIsDrawerOpen(true);
        await refreshMeetings();
      } catch (e) {
        pushToast("error", String(e));
      }
    },
    [activeMeeting, refreshMeetings, pushToast]
  );

  const handleStopRecording = useCallback(async () => {
    try {
      const detail = await api.stopRecording(true);
      setIsRecording(false);
      setIsPaused(false);
      setRecordingMeetingId(null);
      setMicLevel(0);
      setSystemLevel(0);
      setLiveNotesStatusText(null);
      setLiveNotesStreamText("");
      if (!activeMeetingIdRef.current || activeMeetingIdRef.current === detail.id) {
        setActiveMeeting(detail);
      }
      await refreshMeetings();
    } catch (e) {
      pushToast("error", String(e));
    }
  }, [refreshMeetings, pushToast]);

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

  // Subscribe to Tauri backend events
  useEffect(() => {
    const unlisteners: Array<() => void> = [];

    listenEvent<AudioLevelPayload>("audio-level", (p) => {
      setMicLevel(p.micLevel);
      setSystemLevel(p.systemLevel);
      setElapsedSecs(p.elapsedSecs);
      setIsPaused(p.isPaused);
    }).then((u) => unlisteners.push(u));

    listenEvent<AudioCaptureWarningPayload>("audio-capture-warning", (p) => {
      pushToast("error", p.message);
    }).then((u) => unlisteners.push(u));

    listenEvent<TranscriptSegment>("transcript-segment", (seg) => {
      if (seg.meetingId === activeMeetingIdRef.current) {
        setActiveMeeting((prev) => {
          if (!prev || prev.id !== seg.meetingId) return prev;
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
          return {
            ...prev,
            speakers: nextSpeakers,
            segments: [...prev.segments, seg],
          };
        });
      }
    }).then((u) => unlisteners.push(u));

    listenEvent<LiveSttStatusPayload>("live-stt-status", (p) => {
      if (p.meetingId === activeMeetingIdRef.current) {
        if (p.status === "error" || p.status === "warning") {
          setTranscriptionProgress(p.message);
        } else if (p.status === "active") {
          setTranscriptionProgress(null);
        }
      }
    }).then((u) => unlisteners.push(u));

    listenEvent<LiveNotesStatusPayload>("live-notes-status", (p) => {
      if (p.meetingId !== activeMeetingIdRef.current) return;
      if (p.status === "updating") {
        setLiveNotesStreamText("");
        setLiveNotesStatusText("Updating notes...");
      } else if (p.status === "updated" && p.updatedAt) {
        setLiveNotesStreamText("");
        const timeStr = new Date(p.updatedAt).toLocaleTimeString(undefined, {
          hour: "2-digit",
          minute: "2-digit",
        });
        setLiveNotesStatusText(`Updated ${timeStr}`);
      } else if (p.status === "paused") {
        setLiveNotesStreamText("");
        setLiveNotesStatusText(p.message || "Paused (manual edits)");
      } else if (p.status === "error") {
        setLiveNotesStreamText("");
        setLiveNotesStatusText("Auto-notes paused");
      }
    }).then((u) => unlisteners.push(u));

    listenEvent<LiveNotesUpdatedPayload>("live-notes-updated", (p) => {
      if (p.meetingId === activeMeetingIdRef.current) {
        setLiveNotesStreamText("");
        setActiveMeeting((prev) =>
          prev && prev.id === p.meetingId
            ? { ...prev, enhancedNotes: p.enhancedNotes }
            : prev
        );
      }
    }).then((u) => unlisteners.push(u));

    listenEvent<TranscriptionProgressPayload>("transcription-progress", (p) => {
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
    }).then((u) => unlisteners.push(u));

    listenEvent<string>("transcription-complete", async (meetingId) => {
      setTranscriptionProgress(null);
      await refreshMeetings();
      if (meetingId === activeMeetingIdRef.current) {
        const updated = await api.getMeeting(meetingId);
        setActiveMeeting(updated);
      }
    }).then((u) => unlisteners.push(u));

    listenEvent<AutoEnhanceStatusPayload>("auto-enhance-status", (p) => {
      if (p.status === "started") {
        activeStreamIdRef.current.enhance = p.streamId;
        setEnhanceStreamId(p.streamId);
        setEnhancingMeetingId(p.meetingId);
        setEnhanceStreamText("");
      } else if (activeStreamIdRef.current.enhance === p.streamId) {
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
    }).then((u) => unlisteners.push(u));

    listenEvent<MeetingUpdatedPayload>("meeting-updated", async (p) => {
      await refreshMeetings();
      if (p.meetingId === activeMeetingIdRef.current) {
        const updated = await api.getMeeting(p.meetingId);
        setActiveMeeting(updated);
      }
      if (p.reason === "auto-title" && p.title) {
        pushToast("info", `Titled meeting "${p.title}"`);
      }
    }).then((u) => unlisteners.push(u));

    listenEvent<LlmStreamChunkPayload>("llm-stream-chunk", (chunk) => {
      if (chunk.streamId === activeStreamIdRef.current.enhance) {
        if (
          !chunk.done &&
          (!enhancingMeetingIdRef.current ||
            enhancingMeetingIdRef.current === activeMeetingIdRef.current)
        ) {
          setEnhanceStreamText((prev) => prev + chunk.delta);
        }
      } else if (chunk.streamId === activeStreamIdRef.current.qa) {
        if (
          !chunk.done &&
          (!askingMeetingIdRef.current ||
            askingMeetingIdRef.current === activeMeetingIdRef.current)
        ) {
          setQaStreamingText((prev) => prev + chunk.delta);
        }
      } else if (
        chunk.streamId.startsWith("live-notes-") &&
        chunk.meetingId === activeMeetingIdRef.current
      ) {
        if (!chunk.done) {
          setLiveNotesStreamText((prev) => prev + chunk.delta);
        }
      }
    }).then((u) => unlisteners.push(u));

    listenEvent<MeetingDetectedPayload>("meeting-detected", (p) => {
      if (!isRecordingRef.current) {
        setDetectedApp(p.appName);
      }
    }).then((u) => unlisteners.push(u));

    listenEvent<string>("tray-toggle-recording", () => {
      if (isRecordingRef.current) {
        handleStopRecording();
      } else {
        handleStartRecording(true);
      }
    }).then((u) => unlisteners.push(u));

    return () => {
      unlisteners.forEach((fn) => fn());
    };
  }, [refreshMeetings, handleStartRecording, handleStopRecording, pushToast]);

  const handleNewMeeting = async () => {
    try {
      const m = await api.createMeeting();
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
        if (list.length > 0) {
          await selectMeeting(list[0].id);
        } else {
          setActiveMeeting(null);
        }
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
        if (activeMeetingIdRef.current === meetingId) {
          setActiveMeeting(updated);
        }
        await refreshMeetings();
      } catch (e) {
        pushToast("error", String(e));
      }
    },
    [refreshMeetings, pushToast]
  );

  const handleRenameSpeaker = async (speakerKey: string, newName: string) => {
    if (!activeMeeting) return;
    const targetId = activeMeeting.id;
    try {
      const speakers = await api.renameSpeaker(targetId, speakerKey, newName);
      if (activeMeetingIdRef.current === targetId) {
        setActiveMeeting((prev) => (prev && prev.id === targetId ? { ...prev, speakers } : prev));
      }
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
        const fresh = await api.getMeeting(targetId);
        setActiveMeeting(fresh);
      }
    }
  };

  const handleEnhanceNotes = async (templateId: string) => {
    if (!activeMeeting) return;
    const targetId = activeMeeting.id;
    const streamId = `enh-${Date.now()}`;
    activeStreamIdRef.current.enhance = streamId;
    setEnhanceStreamId(streamId);
    setEnhancingMeetingId(targetId);
    setEnhanceStreamText("");
    try {
      const updated = await api.enhanceMeetingNotes(targetId, templateId, streamId);
      if (activeMeetingIdRef.current === targetId) {
        setActiveMeeting(updated);
      }
      await refreshMeetings();
    } catch (e) {
      const msg = String(e);
      if (msg.toLowerCase().includes("cancelled")) {
        pushToast("info", "Note generation stopped.");
      } else {
        pushToast("error", msg);
      }
    } finally {
      if (activeStreamIdRef.current.enhance === streamId) {
        activeStreamIdRef.current.enhance = undefined;
      }
      setEnhanceStreamId((cur) => (cur === streamId ? null : cur));
      setEnhancingMeetingId((cur) => (cur === targetId ? null : cur));
      setEnhanceStreamText("");
    }
  };

  const handleCancelEnhance = () => {
    const sid = enhanceStreamId || activeStreamIdRef.current.enhance;
    if (!sid) return;
    api.cancelLlmStream(sid).catch(() => {});
  };

  const handleAskAi = async (question: string) => {
    if (!activeMeeting) return;
    const targetId = activeMeeting.id;
    const streamId = `qa-${Date.now()}`;
    const tempUserId = `tmp-${Date.now()}`;
    activeStreamIdRef.current.qa = streamId;
    setQaStreamId(streamId);
    setAskingMeetingId(targetId);
    setQaStreamingText("");
    setQaError((prev) => (prev?.meetingId === targetId ? null : prev));

    setActiveMeeting((prev) =>
      prev && prev.id === targetId
        ? {
            ...prev,
            qaMessages: [
              ...prev.qaMessages,
              {
                id: tempUserId,
                meetingId: prev.id,
                role: "user",
                content: question,
                createdAt: new Date().toISOString(),
              },
            ],
          }
        : prev
    );

    try {
      await api.askMeetingAi(targetId, question, streamId);
      const fresh = await api.getMeeting(targetId);
      if (activeMeetingIdRef.current === targetId) {
        setActiveMeeting(fresh);
      }
    } catch (e) {
      const msg = String(e);
      setActiveMeeting((prev) =>
        prev && prev.id === targetId
          ? {
              ...prev,
              qaMessages: prev.qaMessages.filter((m) => m.id !== tempUserId),
            }
          : prev
      );
      if (msg.toLowerCase().includes("cancelled")) {
        pushToast("info", "Ask AI response stopped.");
      } else {
        setQaError({ meetingId: targetId, question, message: msg });
      }
    } finally {
      if (activeStreamIdRef.current.qa === streamId) {
        activeStreamIdRef.current.qa = undefined;
      }
      setQaStreamId((cur) => (cur === streamId ? null : cur));
      setAskingMeetingId((cur) => (cur === targetId ? null : cur));
      setQaStreamingText("");
    }
  };

  const handleCancelAskAi = () => {
    const sid = qaStreamId || activeStreamIdRef.current.qa;
    if (!sid) return;
    api.cancelLlmStream(sid).catch(() => {});
  };

  const handleClearQa = async () => {
    if (!activeMeeting) return;
    const targetId = activeMeeting.id;
    await api.clearMeetingQa(targetId);
    setQaError((prev) => (prev?.meetingId === targetId ? null : prev));
    if (activeMeetingIdRef.current === targetId) {
      setActiveMeeting((prev) => (prev && prev.id === targetId ? { ...prev, qaMessages: [] } : prev));
    }
  };

  const handleCopyMarkdown = async () => {
    if (!activeMeeting) return;
    const md = await api.exportMeetingMarkdown(activeMeeting.id);
    await navigator.clipboard.writeText(md);
    pushToast("success", "Copied Markdown to clipboard.");
  };

  const handleExportMarkdown = async () => {
    if (!activeMeeting) return;
    if (!isTauriEnv()) {
      await handleCopyMarkdown();
      return;
    }
    const target = await save({
      defaultPath: `${activeMeeting.title}.md`,
      filters: [{ name: "Markdown", extensions: ["md"] }],
    });
    if (target) {
      await api.exportMeetingMarkdown(activeMeeting.id, target);
      pushToast("success", "Exported meeting Markdown.");
    }
  };

  const handleExportAudio = async () => {
    if (!activeMeeting) return;
    if (!isTauriEnv()) {
      pushToast("error", "Audio export is available in the desktop app.");
      return;
    }
    if (!activeMeeting.audioPath || activeMeeting.status === "recording") {
      pushToast("error", "No finished audio recording is available for this meeting.");
      return;
    }
    const safeTitle =
      activeMeeting.title.replace(/[<>:"/\\|?*]/g, "-").trim() || "meeting-recording";
    try {
      const target = await save({
        defaultPath: `${safeTitle}.wav`,
        filters: [{ name: "WAV Audio", extensions: ["wav"] }],
      });
      if (target) {
        await api.exportMeetingAudio(activeMeeting.id, target);
        pushToast("success", "Saved recording audio.");
      }
    } catch (e) {
      pushToast("error", String(e));
    }
  };

  const handleSeekAudio = (seconds: number) => {
    if (audioRef.current) {
      const target = Math.max(0, seconds);
      audioRef.current.currentTime = target;
      setPlaybackTimeMs(target * 1000);
      audioRef.current.play().catch(() => {});
    }
  };

  const handleJumpToTimestamp = (seconds: number) => {
    const targetSecs = Math.max(0, seconds);
    handleSeekAudio(targetSecs);
    setPlaybackTimeMs(targetSecs * 1000);
    setIsDrawerOpen(true);
    setJumpRequest((prev) => ({
      ms: targetSecs * 1000,
      seq: (prev?.seq ?? 0) + 1,
    }));
  };

  const handleAddSpeaker = async (displayName: string): Promise<Speaker | null> => {
    if (!activeMeeting) return null;
    const targetId = activeMeeting.id;
    try {
      const created = await api.addSpeaker(targetId, displayName);
      if (activeMeetingIdRef.current === targetId) {
        setActiveMeeting((prev) =>
          prev && prev.id === targetId
            ? { ...prev, speakers: [...prev.speakers, created] }
            : prev
        );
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
      if (activeMeetingIdRef.current === targetId) {
        setActiveMeeting(updated);
      }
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
        setActiveMeeting((prev) =>
          prev && prev.id === targetId
            ? {
                ...prev,
                segments: prev.segments.map((s) =>
                  s.id === updatedSeg.id ? updatedSeg : s
                ),
              }
            : prev
        );
      }
      await refreshMeetings();
    } catch (e) {
      pushToast("error", String(e));
    }
  };

  const handlePlaybackUpdate = useCallback((currentTimeMs: number, playing: boolean) => {
    setPlaybackTimeMs(currentTimeMs);
    setIsAudioPlaying(playing);
  }, []);

  const handleToggleLiveNotes = async () => {
    if (!settings) return;
    const next = !settings.liveNotesEnabled;
    const updated = await api.updateSettings({ live_notes_enabled: String(next) });
    setSettings(updated);
    if (!next) setLiveNotesStatusText(null);
  };

  const completeOnboarding = async () => {
    const updated = await api.updateSettings({ onboarding_completed: "true" });
    setSettings(updated);
  };

  const isEnhancingActive =
    enhancingMeetingId !== null && enhancingMeetingId === activeMeeting?.id;
  const isAskingActive =
    askingMeetingId !== null && askingMeetingId === activeMeeting?.id;
  const activeQaError =
    qaError && qaError.meetingId === activeMeeting?.id ? qaError : null;

  return (
    <div className="h-dvh w-full flex overflow-hidden relative">
      <Sidebar
        meetings={meetings}
        allTags={allTags}
        selectedTag={selectedTag}
        onSelectTag={setSelectedTag}
        activeMeetingId={activeMeeting?.id ?? null}
        recordingMeetingId={recordingMeetingId}
        searchQuery={searchQuery}
        isOpen={isSidebarOpen}
        onClose={() => setIsSidebarOpen(false)}
        onSearchChange={setSearchQuery}
        onSelectMeeting={selectMeeting}
        onNewMeeting={handleNewMeeting}
        onImportAudio={handleImportAudio}
        onRequestDeleteMeeting={setPendingDeleteMeeting}
        onOpenModels={() => setShowModels(true)}
        onOpenSettings={() => setShowSettings(true)}
        strictLocalOnly={settings?.strictLocalOnly ?? false}
      />

      {activeMeeting ? (
        <>
          <MeetingWorkspace
            meeting={activeMeeting}
            templates={templates}
            allTags={allTags}
            isSidebarOpen={isSidebarOpen}
            onOpenSidebar={() => setIsSidebarOpen(true)}
            isDrawerOpen={isDrawerOpen}
            onOpenDrawer={() => setIsDrawerOpen(true)}
            onUpdateMeeting={handleUpdateMeeting}
            onEnhanceNotes={handleEnhanceNotes}
            onCancelEnhance={handleCancelEnhance}
            isEnhancing={isEnhancingActive}
            enhanceStreamText={isEnhancingActive ? enhanceStreamText : ""}
            liveNotesEnabled={settings?.liveNotesEnabled ?? true}
            liveNotesIntervalSecs={settings?.liveNotesIntervalSecs ?? 60}
            liveNotesStatusText={liveNotesStatusText}
            liveNotesStreamText={liveNotesStreamText}
            onToggleLiveNotes={handleToggleLiveNotes}
            onCopyMarkdown={handleCopyMarkdown}
            onExportMarkdown={handleExportMarkdown}
            onExportAudio={handleExportAudio}
            onJumpToTimestamp={handleJumpToTimestamp}
            audioRef={audioRef}
            onPlaybackUpdate={handlePlaybackUpdate}
          />
          <RightDrawer
            meeting={activeMeeting}
            isOpen={isDrawerOpen}
            onClose={() => setIsDrawerOpen(false)}
            onRenameSpeaker={handleRenameSpeaker}
            onAddSpeaker={handleAddSpeaker}
            onMergeSpeakers={handleMergeSpeakers}
            onUpdateSegment={handleUpdateSegment}
            onRetranscribe={handleRetranscribe}
            onSeekAudio={handleSeekAudio}
            onJumpToTimestamp={handleJumpToTimestamp}
            jumpRequest={jumpRequest}
            onAskAi={handleAskAi}
            onCancelAskAi={handleCancelAskAi}
            onClearQa={handleClearQa}
            qaStreamingText={isAskingActive ? qaStreamingText : ""}
            isAskingAi={isAskingActive}
            qaError={activeQaError}
            onRetryAskAi={() => {
              if (activeQaError) {
                void handleAskAi(activeQaError.question);
              }
            }}
            onDismissQaError={() => setQaError(null)}
            transcriptionProgress={transcriptionProgress}
            playbackTimeMs={playbackTimeMs}
            isAudioPlaying={isAudioPlaying}
          />
        </>
      ) : (
        <main className="flex-1 min-w-0 overflow-y-auto relative flex items-center justify-center p-6 sm:p-8 pb-24">
          {!isSidebarOpen && (
            <button
              type="button"
              onClick={() => setIsSidebarOpen(true)}
              title="Open sidebar"
              aria-label="Open sidebar"
              className="absolute top-3 left-4 p-1.5 rounded-lg border cursor-pointer"
              style={{
                borderColor: "var(--border-hairline)",
                color: "var(--ink-secondary)",
              }}
            >
              <PanelLeftOpen className="w-4 h-4" />
            </button>
          )}
          <div className="max-w-md text-center space-y-4">
            <h1 className="font-serif-display text-[32px] font-medium m-0">
              Quiet notes for every conversation.
            </h1>
            <p className="text-[14.5px] m-0" style={{ color: "var(--ink-secondary)" }}>
              Capture your microphone and system audio locally without bots, jot rough bullets
              while you listen, and synthesize structured notes with local or cloud AI.
            </p>
            <div className="pt-2 flex flex-wrap items-center justify-center gap-2.5">
              <button
                type="button"
                onClick={() => handleStartRecording(false)}
                className="inline-flex items-center gap-2 px-4 py-2 rounded-lg text-[13.5px] font-medium cursor-pointer"
                style={{
                  backgroundColor: "var(--accent)",
                  color: "var(--accent-ink)",
                }}
              >
                <Mic className="w-4 h-4" />
                Start recording
              </button>
              <button
                type="button"
                onClick={handleImportAudio}
                className="inline-flex items-center gap-2 px-4 py-2 rounded-lg border text-[13.5px] cursor-pointer"
                style={{
                  borderColor: "var(--border-strong)",
                  backgroundColor: "var(--bg-surface)",
                }}
              >
                <FileAudio className="w-4 h-4" />
                Import audio
              </button>
              <button
                type="button"
                onClick={handleNewMeeting}
                className="inline-flex items-center gap-2 px-4 py-2 rounded-lg border text-[13.5px] cursor-pointer"
                style={{
                  borderColor: "var(--border-strong)",
                  backgroundColor: "var(--bg-surface)",
                }}
              >
                <Plus className="w-4 h-4" />
                Blank note
              </button>
            </div>
          </div>
        </main>
      )}

      <RecordingBar
        isRecording={isRecording}
        isPaused={isPaused}
        elapsedSecs={elapsedSecs}
        micLevel={micLevel}
        systemLevel={systemLevel}
        transcriptionMessage={transcriptionProgress}
        liveNotesBadge={liveNotesStatusText}
        onStartRecording={() => handleStartRecording(true)}
        onStopRecording={handleStopRecording}
        onPauseRecording={handlePauseRecording}
        onResumeRecording={handleResumeRecording}
      />

      {detectedApp && (
        <MeetingDetectedBanner
          appName={detectedApp}
          onStartRecording={() => handleStartRecording(true)}
          onDismiss={() => setDetectedApp(null)}
        />
      )}

      {toasts.length > 0 && (
        <div className="fixed bottom-20 right-5 z-50 flex flex-col gap-2 max-w-[min(28rem,calc(100vw-2.5rem))]">
          {toasts.map((t) => {
            const borderColor =
              t.kind === "error"
                ? "var(--recording)"
                : t.kind === "success"
                ? "var(--accent)"
                : "var(--border-strong)";
            const textColor =
              t.kind === "error"
                ? "var(--recording)"
                : t.kind === "success"
                ? "var(--accent)"
                : "var(--ink-primary)";
            return (
              <div
                key={t.id}
                className="px-4 py-3 rounded-xl border flex items-start gap-2.5 text-[13px]"
                style={{
                  backgroundColor: "var(--bg-elevated)",
                  borderColor,
                  boxShadow: "var(--shadow-bar)",
                }}
              >
                {t.kind === "success" && (
                  <CheckCircle2 className="w-4 h-4 mt-0.5 shrink-0" style={{ color: "var(--accent)" }} />
                )}
                {t.kind === "info" && (
                  <Info className="w-4 h-4 mt-0.5 shrink-0" style={{ color: "var(--ink-secondary)" }} />
                )}
                <span className="flex-1" style={{ color: textColor }}>
                  {t.message}
                </span>
                <button
                  type="button"
                  onClick={() => dismissToast(t.id)}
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
      )}

      <ConfirmDialog
        isOpen={pendingDeleteMeeting !== null}
        title="Delete meeting?"
        description={
          pendingDeleteMeeting
            ? `Permanently delete "${pendingDeleteMeeting.title}", including its notes, transcript, and saved audio recording? This cannot be undone.`
            : ""
        }
        confirmLabel="Delete meeting"
        destructive={true}
        onConfirm={handleConfirmDeleteMeeting}
        onCancel={() => setPendingDeleteMeeting(null)}
      />

      {settings && (
        <>
          <SettingsModal
            isOpen={showSettings}
            onClose={() => setShowSettings(false)}
            settings={settings}
            templates={templates}
            onSettingsUpdated={setSettings}
            onTemplatesUpdated={setTemplates}
          />
          <OnboardingWizard
            isOpen={!settings.onboardingCompleted}
            onComplete={completeOnboarding}
            onOpenSettings={() => setShowSettings(true)}
          />
        </>
      )}

      <ModelManagerModal isOpen={showModels} onClose={() => setShowModels(false)} />
    </div>
  );
}

export default App;
