import { useCallback, useEffect, useRef, useState } from "react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { FileAudio, Mic, Plus, X } from "lucide-react";
import { api, isTauriEnv, listenEvent } from "./lib/tauri";
import type {
  AppSettings,
  AudioCaptureWarningPayload,
  AudioLevelPayload,
  LiveNotesStatusPayload,
  LiveNotesUpdatedPayload,
  LiveSttStatusPayload,
  LlmStreamChunkPayload,
  MeetingDetail,
  MeetingDetectedPayload,
  MeetingSummary,
  Template,
  TranscriptSegment,
  TranscriptionProgressPayload,
} from "./types";
import { Sidebar } from "./components/Sidebar";
import { MeetingWorkspace } from "./components/MeetingWorkspace";
import { RightDrawer } from "./components/RightDrawer";
import { RecordingBar } from "./components/RecordingBar";
import { SettingsModal } from "./components/SettingsModal";
import { ModelManagerModal } from "./components/ModelManagerModal";
import { OnboardingWizard } from "./components/OnboardingWizard";
import { MeetingDetectedBanner } from "./components/MeetingDetectedBanner";

export function App() {
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [templates, setTemplates] = useState<Template[]>([]);
  const [meetings, setMeetings] = useState<MeetingSummary[]>([]);
  const [activeMeeting, setActiveMeeting] = useState<MeetingDetail | null>(null);
  const [searchQuery, setSearchQuery] = useState("");
  const [isDrawerOpen, setIsDrawerOpen] = useState(true);

  const [isRecording, setIsRecording] = useState(false);
  const [recordingMeetingId, setRecordingMeetingId] = useState<string | null>(null);
  const [elapsedSecs, setElapsedSecs] = useState(0);
  const [micLevel, setMicLevel] = useState(0);
  const [systemLevel, setSystemLevel] = useState(0);

  const [transcriptionProgress, setTranscriptionProgress] = useState<string | null>(null);
  const [liveNotesStatusText, setLiveNotesStatusText] = useState<string | null>(null);
  const [liveNotesStreamText, setLiveNotesStreamText] = useState("");
  const [isEnhancing, setIsEnhancing] = useState(false);
  const [enhanceStreamText, setEnhanceStreamText] = useState("");
  const [isAskingAi, setIsAskingAi] = useState(false);
  const [qaStreamingText, setQaStreamingText] = useState("");

  const [showSettings, setShowSettings] = useState(false);
  const [showModels, setShowModels] = useState(false);
  const [detectedApp, setDetectedApp] = useState<string | null>(null);
  const [toastError, setToastError] = useState<string | null>(null);

  const audioRef = useRef<HTMLAudioElement | null>(null);
  const activeStreamIdRef = useRef<{ enhance?: string; qa?: string }>({});
  const activeMeetingIdRef = useRef<string | null>(null);
  const isRecordingRef = useRef(false);

  useEffect(() => {
    activeMeetingIdRef.current = activeMeeting?.id ?? null;
  }, [activeMeeting?.id]);

  useEffect(() => {
    isRecordingRef.current = isRecording;
  }, [isRecording]);

  // Apply theme attribute
  useEffect(() => {
    const theme = settings?.theme || "system";
    if (theme === "light" || theme === "dark") {
      document.documentElement.setAttribute("data-theme", theme);
    } else {
      document.documentElement.removeAttribute("data-theme");
    }
  }, [settings?.theme]);

  const refreshMeetings = useCallback(async (q = searchQuery) => {
    const list = await api.listMeetings(q);
    setMeetings(list);
    return list;
  }, [searchQuery]);

  const selectMeeting = useCallback(async (id: string) => {
    const detail = await api.getMeeting(id);
    setActiveMeeting(detail);
  }, []);

  // Initial load
  useEffect(() => {
    (async () => {
      try {
        const [s, tpls, list, recStatus] = await Promise.all([
          api.getSettings(),
          api.listTemplates(),
          api.listMeetings(),
          api.getRecordingStatus(),
        ]);
        setSettings(s);
        setTemplates(tpls);
        setMeetings(list);
        setIsRecording(recStatus.isRecording);
        setRecordingMeetingId(recStatus.meetingId);
        if (recStatus.meetingId) {
          const detail = await api.getMeeting(recStatus.meetingId);
          setActiveMeeting(detail);
        } else if (list.length > 0) {
          const detail = await api.getMeeting(list[0].id);
          setActiveMeeting(detail);
        }
      } catch (e) {
        setToastError(String(e));
      }
    })();
  }, []);

  // Search debounce
  useEffect(() => {
    const t = setTimeout(() => {
      api.listMeetings(searchQuery).then(setMeetings).catch(() => {});
    }, 140);
    return () => clearTimeout(t);
  }, [searchQuery]);

  const handleStartRecording = useCallback(async (reuseActiveIfDraft = false) => {
    setToastError(null);
    setDetectedApp(null);
    try {
      const targetId =
        reuseActiveIfDraft && activeMeeting && activeMeeting.status === "draft" && !activeMeeting.audioPath
          ? activeMeeting.id
          : undefined;
      const detail = await api.startRecording(targetId);
      setIsRecording(true);
      setRecordingMeetingId(detail.id);
      setElapsedSecs(0);
      setActiveMeeting(detail);
      setIsDrawerOpen(true);
      await refreshMeetings();
    } catch (e) {
      setToastError(String(e));
    }
  }, [activeMeeting, refreshMeetings]);

  const handleStopRecording = useCallback(async () => {
    setToastError(null);
    try {
      const detail = await api.stopRecording(true);
      setIsRecording(false);
      setRecordingMeetingId(null);
      setMicLevel(0);
      setSystemLevel(0);
      setActiveMeeting(detail);
      await refreshMeetings();
    } catch (e) {
      setToastError(String(e));
    }
  }, [refreshMeetings]);

  // Subscribe to Tauri backend events
  useEffect(() => {
    const unlisteners: Array<() => void> = [];

    listenEvent<AudioLevelPayload>("audio-level", (p) => {
      setMicLevel(p.micLevel);
      setSystemLevel(p.systemLevel);
      setElapsedSecs(p.elapsedSecs);
    }).then((u) => unlisteners.push(u));

    listenEvent<AudioCaptureWarningPayload>("audio-capture-warning", (p) => {
      setToastError(p.message);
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
        setToastError(p.message);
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

    listenEvent<LlmStreamChunkPayload>("llm-stream-chunk", (chunk) => {
      if (chunk.streamId === activeStreamIdRef.current.enhance) {
        if (!chunk.done) {
          setEnhanceStreamText((prev) => prev + chunk.delta);
        }
      } else if (chunk.streamId === activeStreamIdRef.current.qa) {
        if (!chunk.done) {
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
  }, [refreshMeetings, handleStartRecording, handleStopRecording]);

  const handleNewMeeting = async () => {
    try {
      const m = await api.createMeeting();
      await refreshMeetings();
      setActiveMeeting(m);
    } catch (e) {
      setToastError(String(e));
    }
  };

  const handleImportAudio = async () => {
    if (!isTauriEnv()) {
      setToastError("Audio file import is available in the desktop app.");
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
        setActiveMeeting(m);
        setIsDrawerOpen(true);
      }
    } catch (e) {
      setToastError(String(e));
    }
  };

  const handleDeleteMeeting = async (id: string) => {
    try {
      await api.deleteMeeting(id);
      const list = await refreshMeetings();
      if (activeMeeting?.id === id) {
        if (list.length > 0) {
          await selectMeeting(list[0].id);
        } else {
          setActiveMeeting(null);
        }
      }
    } catch (e) {
      setToastError(String(e));
    }
  };

  const handleUpdateMeeting = async (patch: {
    title?: string;
    manualNotes?: string;
    enhancedNotes?: string;
    localOnly?: boolean;
    language?: string;
    summaryLanguage?: string;
    templateId?: string;
  }) => {
    if (!activeMeeting) return;
    try {
      const updated = await api.updateMeeting({ id: activeMeeting.id, ...patch });
      setActiveMeeting(updated);
      await refreshMeetings();
    } catch (e) {
      setToastError(String(e));
    }
  };

  const handleRenameSpeaker = async (speakerKey: string, newName: string) => {
    if (!activeMeeting) return;
    try {
      const speakers = await api.renameSpeaker(activeMeeting.id, speakerKey, newName);
      setActiveMeeting((prev) => (prev ? { ...prev, speakers } : prev));
    } catch (e) {
      setToastError(String(e));
    }
  };

  const handleRetranscribe = async () => {
    if (!activeMeeting) return;
    setToastError(null);
    try {
      setActiveMeeting((prev) => (prev ? { ...prev, status: "transcribing" } : prev));
      await api.retranscribeMeeting(activeMeeting.id);
    } catch (e) {
      setToastError(String(e));
      const fresh = await api.getMeeting(activeMeeting.id);
      setActiveMeeting(fresh);
    }
  };

  const handleEnhanceNotes = async (templateId: string) => {
    if (!activeMeeting) return;
    setToastError(null);
    const streamId = `enh-${Date.now()}`;
    activeStreamIdRef.current.enhance = streamId;
    setEnhanceStreamText("");
    setIsEnhancing(true);
    try {
      const updated = await api.enhanceMeetingNotes(activeMeeting.id, templateId, streamId);
      setActiveMeeting(updated);
      await refreshMeetings();
    } catch (e) {
      setToastError(String(e));
    } finally {
      setIsEnhancing(false);
    }
  };

  const handleAskAi = async (question: string) => {
    if (!activeMeeting) return;
    setToastError(null);
    const streamId = `qa-${Date.now()}`;
    activeStreamIdRef.current.qa = streamId;
    setQaStreamingText("");
    setIsAskingAi(true);
    setActiveMeeting((prev) =>
      prev
        ? {
            ...prev,
            qaMessages: [
              ...prev.qaMessages,
              {
                id: `tmp-${Date.now()}`,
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
      await api.askMeetingAi(activeMeeting.id, question, streamId);
      const fresh = await api.getMeeting(activeMeeting.id);
      setActiveMeeting(fresh);
    } catch (e) {
      setToastError(String(e));
    } finally {
      setIsAskingAi(false);
      setQaStreamingText("");
    }
  };

  const handleClearQa = async () => {
    if (!activeMeeting) return;
    await api.clearMeetingQa(activeMeeting.id);
    setActiveMeeting((prev) => (prev ? { ...prev, qaMessages: [] } : prev));
  };

  const handleCopyMarkdown = async () => {
    if (!activeMeeting) return;
    const md = await api.exportMeetingMarkdown(activeMeeting.id);
    await navigator.clipboard.writeText(md);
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
    }
  };

  const handleSeekAudio = (seconds: number) => {
    if (audioRef.current) {
      audioRef.current.currentTime = Math.max(0, seconds);
      audioRef.current.play().catch(() => {});
    }
  };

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

  return (
    <div className="h-screen w-screen flex overflow-hidden relative">
      <Sidebar
        meetings={meetings}
        activeMeetingId={activeMeeting?.id ?? null}
        recordingMeetingId={recordingMeetingId}
        searchQuery={searchQuery}
        onSearchChange={setSearchQuery}
        onSelectMeeting={selectMeeting}
        onNewMeeting={handleNewMeeting}
        onImportAudio={handleImportAudio}
        onDeleteMeeting={handleDeleteMeeting}
        onOpenModels={() => setShowModels(true)}
        onOpenSettings={() => setShowSettings(true)}
        strictLocalOnly={settings?.strictLocalOnly ?? false}
      />

      {activeMeeting ? (
        <>
          <MeetingWorkspace
            meeting={activeMeeting}
            templates={templates}
            isDrawerOpen={isDrawerOpen}
            onOpenDrawer={() => setIsDrawerOpen(true)}
            onUpdateMeeting={handleUpdateMeeting}
            onEnhanceNotes={handleEnhanceNotes}
            isEnhancing={isEnhancing}
            enhanceStreamText={enhanceStreamText}
            liveNotesEnabled={settings?.liveNotesEnabled ?? true}
            liveNotesIntervalSecs={settings?.liveNotesIntervalSecs ?? 60}
            liveNotesStatusText={liveNotesStatusText}
            liveNotesStreamText={liveNotesStreamText}
            onToggleLiveNotes={handleToggleLiveNotes}
            onCopyMarkdown={handleCopyMarkdown}
            onExportMarkdown={handleExportMarkdown}
            audioRef={audioRef}
          />
          <RightDrawer
            meeting={activeMeeting}
            isOpen={isDrawerOpen}
            onClose={() => setIsDrawerOpen(false)}
            onRenameSpeaker={handleRenameSpeaker}
            onRetranscribe={handleRetranscribe}
            onSeekAudio={handleSeekAudio}
            onAskAi={handleAskAi}
            onClearQa={handleClearQa}
            qaStreamingText={qaStreamingText}
            isAskingAi={isAskingAi}
            transcriptionProgress={transcriptionProgress}
          />
        </>
      ) : (
        <main className="flex-1 flex items-center justify-center p-8">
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
        elapsedSecs={elapsedSecs}
        micLevel={micLevel}
        systemLevel={systemLevel}
        transcriptionMessage={transcriptionProgress}
        liveNotesBadge={liveNotesStatusText}
        onStartRecording={() => handleStartRecording(true)}
        onStopRecording={handleStopRecording}
      />

      {detectedApp && (
        <MeetingDetectedBanner
          appName={detectedApp}
          onStartRecording={() => handleStartRecording(true)}
          onDismiss={() => setDetectedApp(null)}
        />
      )}

      {toastError && (
        <div
          className="fixed bottom-20 right-5 z-50 max-w-md px-4 py-3 rounded-xl border flex items-start gap-3 text-[13px]"
          style={{
            backgroundColor: "var(--bg-elevated)",
            borderColor: "var(--recording)",
            boxShadow: "var(--shadow-bar)",
          }}
        >
          <span className="flex-1" style={{ color: "var(--recording)" }}>
            {toastError}
          </span>
          <button
            type="button"
            onClick={() => setToastError(null)}
            className="p-0.5 cursor-pointer"
            style={{ color: "var(--ink-muted)" }}
          >
            <X className="w-4 h-4" />
          </button>
        </div>
      )}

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
