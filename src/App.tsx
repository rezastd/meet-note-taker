import { Suspense, lazy, useCallback, useEffect, useRef, useState } from "react";
import { api } from "./lib";
import type {
  AppSettings,
  CalendarEvent,
  Folder,
  MeetingDetail,
  MeetingSummary,
  MeetingSyncState,
  QaErrorState,
  SemanticHit,
  SyncTarget,
  Template,
  ToastItem,
} from "./types";
import type { SettingsTabId } from "./components/settings/constants";
import {
  ConfirmDialog,
  EmptyWorkspace,
  MeetingDetectedBanner,
  MeetingWorkspace,
  RecordingBar,
  RightDrawer,
  Sidebar,
  ToastContainer,
  UpdateBanner,
} from "./components";

const ActionItemsWorkspace = lazy(() =>
  import("./components/ActionItemsWorkspace").then((m) => ({ default: m.ActionItemsWorkspace }))
);
const CommandPalette = lazy(() =>
  import("./components/CommandPalette").then((m) => ({ default: m.CommandPalette }))
);
const ModelManagerModal = lazy(() =>
  import("./components/ModelManagerModal").then((m) => ({ default: m.ModelManagerModal }))
);
const OnboardingWizard = lazy(() =>
  import("./components/OnboardingWizard").then((m) => ({ default: m.OnboardingWizard }))
);
const SettingsModal = lazy(() =>
  import("./components/SettingsModal").then((m) => ({ default: m.SettingsModal }))
);
const ShortcutsModal = lazy(() =>
  import("./components/ShortcutsModal").then((m) => ({ default: m.ShortcutsModal }))
);
const MeetingPrintSheet = lazy(() =>
  import("./components/workspace/MeetingPrintSheet").then((m) => ({
    default: m.MeetingPrintSheet,
  }))
);
import { useAppBootstrap } from "./useAppBootstrap";
import { useAudioImportQueue } from "./useAudioImportQueue";
import { useLlmActions } from "./useLlmActions";
import { useMeetingActions } from "./useMeetingActions";
import { useMeetingExports } from "./useMeetingExports";
import { useRecording } from "./useRecording";
import { useTauriEvents } from "./useTauriEvents";
import { useToasts } from "./useToasts";
import { useUpdater, type UseUpdaterReturn } from "./useUpdater";

function resolveActiveLlmViewState(
  activeId: string | null,
  enhancingMeetingId: string | null,
  askingMeetingId: string | null,
  qaError: QaErrorState | null
) {
  const isEnhancingActive = Boolean(activeId && enhancingMeetingId === activeId);
  const isAskingActive = Boolean(activeId && askingMeetingId === activeId);
  const activeQaError = qaError && qaError.meetingId === activeId ? qaError : null;
  return { isEnhancingActive, isAskingActive, activeQaError };
}

function resolveAppPrefs(settings: AppSettings | null) {
  return {
    strictLocalOnly: settings ? settings.strictLocalOnly : false,
    liveNotesEnabled: settings ? settings.liveNotesEnabled : true,
    liveNotesIntervalSecs: settings ? settings.liveNotesIntervalSecs : 60,
  };
}

function AppOverlays({
  detectedApp,
  toasts,
  pendingDeleteMeeting,
  pendingBulkDeleteIds,
  settings,
  templates,
  syncTargets,
  showSettings,
  settingsInitialTab,
  showModels,
  showShortcuts,
  activeRecordingLocalOnly,
  onStartRecordingFromBanner,
  onDismissBanner,
  onDismissToast,
  onConfirmDelete,
  onCancelDelete,
  onConfirmBulkDelete,
  onCancelBulkDelete,
  onCloseSettings,
  onSettingsUpdated,
  onTemplatesUpdated,
  onSyncTargetsUpdated,
  onCompleteOnboarding,
  onOpenSettings,
  onOpenHotkeySettings,
  onCloseModels,
  onCloseShortcuts,
  updater,
}: {
  detectedApp: string | null;
  toasts: ToastItem[];
  pendingDeleteMeeting: MeetingSummary | null;
  pendingBulkDeleteIds: string[] | null;
  settings: AppSettings | null;
  templates: Template[];
  syncTargets: SyncTarget[];
  showSettings: boolean;
  settingsInitialTab: SettingsTabId;
  showModels: boolean;
  showShortcuts: boolean;
  activeRecordingLocalOnly: boolean;
  onStartRecordingFromBanner: () => void;
  onDismissBanner: () => void;
  onDismissToast: (id: string) => void;
  onConfirmDelete: () => void;
  onCancelDelete: () => void;
  onConfirmBulkDelete: () => void;
  onCancelBulkDelete: () => void;
  onCloseSettings: () => void;
  onSettingsUpdated: (s: AppSettings) => void;
  onTemplatesUpdated: (t: Template[]) => void;
  onSyncTargetsUpdated: (targets: SyncTarget[]) => void;
  onCompleteOnboarding: () => Promise<void>;
  onOpenSettings: () => void;
  onOpenHotkeySettings: () => void;
  onCloseModels: () => void;
  onCloseShortcuts: () => void;
  updater: UseUpdaterReturn;
}) {
  const deleteDescription = pendingDeleteMeeting
    ? `Permanently delete "${pendingDeleteMeeting.title}", including its notes, transcript, and saved audio recording? This cannot be undone.`
    : "";
  const bulkCount = pendingBulkDeleteIds?.length ?? 0;

  return (
    <>
      {detectedApp && (
        <MeetingDetectedBanner
          appName={detectedApp}
          onStartRecording={onStartRecordingFromBanner}
          onDismiss={onDismissBanner}
        />
      )}

      <UpdateBanner updater={updater} />

      <ToastContainer toasts={toasts} onDismiss={onDismissToast} />

      <ConfirmDialog
        isOpen={pendingDeleteMeeting !== null}
        title="Delete meeting?"
        description={deleteDescription}
        confirmLabel="Delete meeting"
        destructive={true}
        onConfirm={onConfirmDelete}
        onCancel={onCancelDelete}
      />

      <ConfirmDialog
        isOpen={bulkCount > 0}
        title={`Delete ${bulkCount} ${bulkCount === 1 ? "meeting" : "meetings"}?`}
        description="Permanently delete the selected meetings, including their notes, transcripts, and saved audio recordings? This cannot be undone."
        confirmLabel={`Delete ${bulkCount}`}
        destructive={true}
        onConfirm={onConfirmBulkDelete}
        onCancel={onCancelBulkDelete}
      />

      <Suspense fallback={null}>
        {settings && (
          <>
            {showSettings && (
              <SettingsModal
                isOpen={showSettings}
                initialTab={settingsInitialTab}
                onClose={onCloseSettings}
                settings={settings}
                templates={templates}
                activeRecordingLocalOnly={activeRecordingLocalOnly}
                syncTargets={syncTargets}
                updater={updater}
                onSettingsUpdated={onSettingsUpdated}
                onTemplatesUpdated={onTemplatesUpdated}
                onSyncTargetsUpdated={onSyncTargetsUpdated}
              />
            )}
            {!settings.onboardingCompleted && (
              <OnboardingWizard
                isOpen={!settings.onboardingCompleted}
                onComplete={onCompleteOnboarding}
                onOpenSettings={onOpenSettings}
              />
            )}
          </>
        )}

        {showModels && <ModelManagerModal isOpen={showModels} onClose={onCloseModels} />}
        {showShortcuts && (
          <ShortcutsModal
            isOpen={showShortcuts}
            settings={settings}
            onClose={onCloseShortcuts}
            onOpenHotkeySettings={onOpenHotkeySettings}
          />
        )}
      </Suspense>
    </>
  );
}

export function App() {
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [templates, setTemplates] = useState<Template[]>([]);
  const [syncTargets, setSyncTargets] = useState<SyncTarget[]>([]);
  const [activeSyncStates, setActiveSyncStates] = useState<MeetingSyncState[]>([]);
  const [isManualSyncing, setIsManualSyncing] = useState(false);
  const [meetings, setMeetings] = useState<MeetingSummary[]>([]);
  const [allTags, setAllTags] = useState<string[]>([]);
  const [selectedTag, setSelectedTag] = useState<string | null>(null);
  const [folders, setFolders] = useState<Folder[]>([]);
  const [selectedFolderId, setSelectedFolderId] = useState<string | null>(null);
  const [activeMeeting, setActiveMeeting] = useState<MeetingDetail | null>(null);
  const [searchQuery, setSearchQuery] = useState("");
  const [semanticSearchEnabled, setSemanticSearchEnabled] = useState(false);
  const [semanticHits, setSemanticHits] = useState<Record<string, SemanticHit>>({});
  const [workspaceMode, setWorkspaceMode] = useState<"meetings" | "actions">("meetings");
  const [showCommandPalette, setShowCommandPalette] = useState(false);
  const [isSidebarOpen, setIsSidebarOpen] = useState(true);
  const [isDrawerOpen, setIsDrawerOpen] = useState(true);
  const [jumpRequest, setJumpRequest] = useState<{ ms: number; seq: number } | null>(null);

  const [transcriptionProgress, setTranscriptionProgress] = useState<string | null>(null);
  const [liveNotesStatusText, setLiveNotesStatusText] = useState<string | null>(null);
  const [liveNotesErrorText, setLiveNotesErrorText] = useState<string | null>(null);
  const [liveNotesStreamText, setLiveNotesStreamText] = useState("");

  const [playbackTimeMs, setPlaybackTimeMs] = useState<number | null>(null);
  const [isAudioPlaying, setIsAudioPlaying] = useState(false);

  const [showSettings, setShowSettings] = useState(false);
  const [settingsInitialTab, setSettingsInitialTab] = useState<SettingsTabId>("providers");
  const [showModels, setShowModels] = useState(false);
  const [showShortcuts, setShowShortcuts] = useState(false);
  const [upcomingEvents, setUpcomingEvents] = useState<CalendarEvent[]>([]);
  const [pendingDeleteMeeting, setPendingDeleteMeeting] = useState<MeetingSummary | null>(null);
  const [pendingBulkDeleteIds, setPendingBulkDeleteIds] = useState<string[] | null>(null);

  const audioRef = useRef<HTMLAudioElement | null>(null);
  const activeMeetingIdRef = useRef<string | null>(null);
  const activeId = activeMeeting ? activeMeeting.id : null;

  useEffect(() => {
    activeMeetingIdRef.current = activeId;
  }, [activeId]);

  useEffect(() => {
    if (showSettings) return;
    let cancelled = false;
    api
      .listCalendarEvents()
      .then((events) => {
        if (!cancelled) setUpcomingEvents(events);
      })
      .catch(() => {
        // Upcoming calendar strip is best-effort.
      });
    return () => {
      cancelled = true;
    };
  }, [showSettings]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && !e.shiftKey && !e.altKey && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setShowCommandPalette((prev) => !prev);
        return;
      }
      if (!e.metaKey && !e.ctrlKey && !e.altKey && e.key === "?") {
        const target = e.target as HTMLElement | null;
        const tag = target?.tagName;
        if (
          tag === "INPUT" ||
          tag === "TEXTAREA" ||
          tag === "SELECT" ||
          target?.isContentEditable
        ) {
          return;
        }
        e.preventDefault();
        setShowShortcuts((prev) => !prev);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  useEffect(() => {
    if (!activeId) {
      setActiveSyncStates([]);
      return;
    }
    let cancelled = false;
    api
      .listMeetingSyncStates(activeId)
      .then((states) => {
        if (!cancelled) setActiveSyncStates(states);
      })
      .catch(() => {
        if (!cancelled) setActiveSyncStates([]);
      });
    return () => {
      cancelled = true;
    };
  }, [activeId, syncTargets]);

  const { toasts, pushToast, dismissToast } = useToasts();

  const openSettingsTab = useCallback((tab: SettingsTabId = "providers") => {
    setSettingsInitialTab(tab);
    setShowSettings(true);
  }, []);

  const handleSyncMeeting = useCallback(
    async (targetId?: string) => {
      if (!activeId) return;
      setIsManualSyncing(true);
      try {
        const states = await api.syncMeetingNow(activeId, targetId);
        setActiveSyncStates(states);
        const relevant = states.filter((s) => !targetId || s.targetId === targetId);
        const failed = relevant.filter((s) => s.status === "error");
        const synced = relevant.filter((s) => s.status === "synced");
        const skipped = relevant.filter((s) => s.status === "skipped_local");
        if (failed.length > 0) {
          pushToast("error", failed[0].lastError || `Sync failed for ${failed[0].targetName}.`);
        } else if (synced.length === 0 && skipped.length > 0) {
          pushToast(
            "info",
            skipped[0].lastError || "Skipped due to Local-Only privacy settings."
          );
        } else {
          pushToast("success", "Synced meeting notes.");
        }
      } catch (e) {
        pushToast("error", String(e));
      } finally {
        setIsManualSyncing(false);
      }
    },
    [activeId, pushToast]
  );

  const refreshMeetings = useCallback(
    async (q = searchQuery) => {
      const [list, tags, nextFolders] = await Promise.all([
        api.listMeetings(q),
        api.listAllTags(),
        api.listFolders(),
      ]);
      setMeetings(list);
      setAllTags(tags);
      setFolders(nextFolders);
      setSelectedTag((cur) => (cur && !tags.includes(cur) ? null : cur));
      setSelectedFolderId((cur) =>
        cur && cur !== "__unfiled__" && !nextFolders.some((f) => f.id === cur) ? null : cur
      );
      return list;
    },
    [searchQuery]
  );

  const isSemanticActive = semanticSearchEnabled && searchQuery.trim().length > 0;

  // Semantic sidebar search: when enabled, order the list by fused
  // BM25+embedding hits instead of the default FTS ordering.
  useEffect(() => {
    if (!semanticSearchEnabled || !searchQuery.trim()) {
      setSemanticHits({});
      if (semanticSearchEnabled) void refreshMeetings();
      return;
    }
    let cancelled = false;
    const scopeFilter =
      selectedFolderId || selectedTag
        ? {
            folderId: selectedFolderId ?? undefined,
            tag: selectedTag ?? undefined,
          }
        : undefined;
    const timer = window.setTimeout(() => {
      (async () => {
        try {
          const [hits, all] = await Promise.all([
            api.searchMeetingsSemantic(searchQuery.trim(), scopeFilter),
            api.listMeetings(""),
          ]);
          if (cancelled) return;
          const byId = new Map(all.map((m) => [m.id, m]));
          const seen = new Set<string>();
          const bestHits: Record<string, SemanticHit> = {};
          const ordered = hits.flatMap((h) => {
            const summary = byId.get(h.meetingId);
            if (!summary || seen.has(h.meetingId)) return [];
            seen.add(h.meetingId);
            bestHits[h.meetingId] = h;
            return [summary];
          });
          setSemanticHits(bestHits);
          setMeetings(ordered);
        } catch {
          // Fall back to the standard search results.
          if (!cancelled) {
            setSemanticHits({});
            void refreshMeetings();
          }
        }
      })();
    }, 400);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [semanticSearchEnabled, searchQuery, selectedFolderId, selectedTag]);

  const selectMeeting = useCallback(async (id: string) => {
    setWorkspaceMode("meetings");
    setPlaybackTimeMs(null);
    setIsAudioPlaying(false);
    setTranscriptionProgress(null);
    setLiveNotesStatusText(null);
    setLiveNotesErrorText(null);
    setLiveNotesStreamText("");
    setActiveMeeting(await api.getMeeting(id));
  }, []);

  const importQueue = useAudioImportQueue({
    refreshMeetings,
    selectMeeting,
    setIsDrawerOpen,
    pushToast,
  });

  const recording = useRecording({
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
  });

  const llm = useLlmActions({
    activeMeeting,
    activeMeetingIdRef,
    setActiveMeeting,
    refreshMeetings,
    pushToast,
  });

  const exports = useMeetingExports(activeMeeting, pushToast);

  const meetingActions = useMeetingActions({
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
  });

  const handleNewMeeting = useCallback(async () => {
    setWorkspaceMode("meetings");
    await meetingActions.handleNewMeeting(selectedFolderId);
  }, [meetingActions, selectedFolderId]);

  const handleUpsertFolder = useCallback(
    async (params: {
      id?: string | null;
      name: string;
      color?: string;
      defaultTemplateId?: string | null;
    }) => {
      try {
        await api.upsertFolder(params);
        await refreshMeetings();
      } catch (e) {
        pushToast("error", String(e));
      }
    },
    [refreshMeetings, pushToast]
  );

  const handleRestoreRevision = useCallback(
    async (meetingId: string, revisionId: string) => {
      try {
        const updated = await api.restoreNoteRevision(meetingId, revisionId);
        if (activeMeetingIdRef.current === meetingId) {
          setActiveMeeting(updated);
        }
        await refreshMeetings();
        pushToast("info", "Restored previous notes snapshot.");
      } catch (e) {
        pushToast("error", String(e));
      }
    },
    [refreshMeetings, pushToast]
  );

  const handleDeleteFolder = useCallback(
    async (id: string) => {
      try {
        await api.deleteFolder(id);
        setSelectedFolderId((cur) => (cur === id ? null : cur));
        setActiveMeeting((prev) =>
          prev && prev.folderId === id ? { ...prev, folderId: null } : prev
        );
        await refreshMeetings();
      } catch (e) {
        pushToast("error", String(e));
      }
    },
    [refreshMeetings, pushToast]
  );

  const handleStartRecordingAndFocus = useCallback(
    async (reuseActiveIfDraft = false) => {
      setWorkspaceMode("meetings");
      await recording.handleStartRecording(reuseActiveIfDraft);
    },
    [recording]
  );

  const handleBookmarkMoment = useCallback(async () => {
    try {
      const bm = await api.addMeetingBookmark({
        meetingId: recording.recordingMeetingId ?? undefined,
      });
      const totalSecs = Math.max(0, Math.floor(bm.timestampMs / 1000));
      const mins = String(Math.floor(totalSecs / 60)).padStart(2, "0");
      const secs = String(totalSecs % 60).padStart(2, "0");
      pushToast("success", `Bookmarked moment at ${mins}:${secs}`);
    } catch (e) {
      pushToast("error", String(e));
    }
  }, [recording.recordingMeetingId, pushToast]);

  const handleBookmarkAddedFromEvent = useCallback(
    (payload: { bookmark: { timestampMs: number } }) => {
      const totalSecs = Math.max(0, Math.floor(payload.bookmark.timestampMs / 1000));
      const mins = String(Math.floor(totalSecs / 60)).padStart(2, "0");
      const secs = String(totalSecs % 60).padStart(2, "0");
      pushToast("info", `Bookmarked ★ ${mins}:${secs}`);
    },
    [pushToast]
  );

  useAppBootstrap({
    settings,
    searchQuery,
    setSettings,
    setTemplates,
    setSyncTargets,
    setMeetings,
    setAllTags,
    setFolders,
    setActiveMeeting,
    setIsRecording: recording.setIsRecording,
    setIsPaused: recording.setIsPaused,
    setRecordingMeetingId: recording.setRecordingMeetingId,
    pushToast,
  });

  useTauriEvents({
    activeMeetingIdRef,
    activeStreamIdRef: llm.activeStreamIdRef,
    enhancingMeetingIdRef: llm.enhancingMeetingIdRef,
    askingMeetingIdRef: llm.askingMeetingIdRef,
    isRecordingRef: recording.isRecordingRef,
    setActiveMeeting,
    setMicLevel: recording.setMicLevel,
    setSystemLevel: recording.setSystemLevel,
    setElapsedSecs: recording.setElapsedSecs,
    setIsPaused: recording.setIsPaused,
    setTranscriptionProgress,
    setLiveNotesStatusText,
    setLiveNotesErrorText,
    setLiveNotesStreamText,
    setEnhanceStreamId: llm.setEnhanceStreamId,
    setEnhancingMeetingId: llm.setEnhancingMeetingId,
    setEnhanceStreamText: llm.setEnhanceStreamText,
    setQaStreamingText: llm.setQaStreamingText,
    setLibraryStreamingText: llm.setLibraryStreamingText,
    setDetectedApp: recording.setDetectedApp,
    setActiveSyncStates,
    refreshMeetings,
    handleStartRecording: handleStartRecordingAndFocus,
    handleStopRecording: recording.handleStopRecording,
    onRecordingStopped: recording.resetRecordingUiState,
    onBookmarkAdded: handleBookmarkAddedFromEvent,
    pushToast,
  });

  const handleSeekAudio = (seconds: number) => {
    if (!audioRef.current) return;
    const target = Math.max(0, seconds);
    audioRef.current.currentTime = target;
    setPlaybackTimeMs(target * 1000);
    audioRef.current.play().catch(() => {});
  };

  const handleJumpToTimestamp = (seconds: number) => {
    const targetSecs = Math.max(0, seconds);
    handleSeekAudio(targetSecs);
    setPlaybackTimeMs(targetSecs * 1000);
    setIsDrawerOpen(true);
    setJumpRequest((prev) => ({ ms: targetSecs * 1000, seq: (prev ? prev.seq : 0) + 1 }));
  };

  // Cross-meeting citation jumps may target a non-active meeting: select it,
  // then seek once its audio element is loaded (best-effort polling).
  const pendingCitationSeekRef = useRef<{ meetingId: string; ms: number } | null>(null);

  const handleOpenCitation = useCallback(
    (meetingId: string, startMs: number | null) => {
      setWorkspaceMode("meetings");
      if (meetingId === activeMeetingIdRef.current) {
        if (startMs != null) handleJumpToTimestamp(startMs / 1000);
        else setIsDrawerOpen(true);
        return;
      }
      pendingCitationSeekRef.current =
        startMs != null ? { meetingId, ms: startMs } : null;
      void selectMeeting(meetingId);
    },
    // handleJumpToTimestamp is stable enough for this app's wiring.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [selectMeeting]
  );

  useEffect(() => {
    const pending = pendingCitationSeekRef.current;
    if (!pending || pending.meetingId !== activeMeeting?.id) return;
    let attempts = 0;
    const timer = window.setInterval(() => {
      attempts += 1;
      const audio = audioRef.current;
      if (audio && audio.readyState >= 1) {
        window.clearInterval(timer);
        pendingCitationSeekRef.current = null;
        handleJumpToTimestamp(pending.ms / 1000);
      } else if (attempts >= 25) {
        window.clearInterval(timer);
        pendingCitationSeekRef.current = null;
      }
    }, 200);
    return () => window.clearInterval(timer);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [activeMeeting?.id]);

  const handlePlaybackUpdate = useCallback((currentTimeMs: number, playing: boolean) => {
    setPlaybackTimeMs(currentTimeMs);
    setIsAudioPlaying(playing);
  }, []);

  const llmView = resolveActiveLlmViewState(
    activeId,
    llm.enhancingMeetingId,
    llm.askingMeetingId,
    llm.qaError
  );
  const prefs = resolveAppPrefs(settings);
  const updater = useUpdater({
    strictLocalOnly: prefs.strictLocalOnly,
    onboardingCompleted: settings?.onboardingCompleted ?? false,
    isBusy: recording.isRecording || transcriptionProgress !== null,
  });
  const [overdueActionCount, setOverdueActionCount] = useState(0);
  const refreshOverdueActionCount = useCallback(async () => {
    try {
      setOverdueActionCount(await api.countOpenOverdueActionItems());
    } catch {
      // The sidebar badge is best-effort.
    }
  }, []);
  useEffect(() => {
    void refreshOverdueActionCount();
  }, [refreshOverdueActionCount, activeId, meetings.length]);
  const handleActionItemsChanged = useCallback(async () => {
    if (activeId) {
      try {
        setActiveMeeting(await api.getMeeting(activeId));
      } catch {
        // Drawer state already reflects the change locally.
      }
    }
    await refreshOverdueActionCount();
  }, [activeId, refreshOverdueActionCount]);
  const canResumeMeeting =
    !recording.isRecording && activeMeeting !== null && activeMeeting.status === "ready";
  const activeRecordingLocalOnly =
    recording.isRecording && recording.recordingMeetingId
      ? activeMeeting?.id === recording.recordingMeetingId
        ? activeMeeting.localOnly
        : meetings.find((m) => m.id === recording.recordingMeetingId)?.localOnly ?? false
      : false;
  const currentTimestampSecs =
    activeMeeting && recording.isRecording && recording.recordingMeetingId === activeMeeting.id
      ? recording.elapsedSecs
      : playbackTimeMs != null
      ? Math.floor(playbackTimeMs / 1000)
      : null;
  const handleToggleCallPill = useCallback(() => {
    void api.toggleCallPill().catch((e) => pushToast("error", String(e)));
  }, [pushToast]);
  const handleExportFolder = useCallback(
    (folderId: string) => {
      const ids = meetings.filter((m) => m.folderId === folderId).map((m) => m.id);
      void exports.handleExportBundle(ids, "markdown");
    },
    [meetings, exports]
  );
  const handlePrepEvent = useCallback(
    async (eventId: string) => {
      setWorkspaceMode("meetings");
      await meetingActions.handlePrepCalendarEvent(eventId, selectedFolderId);
    },
    [meetingActions, selectedFolderId]
  );
  const handleConfirmBulkDelete = useCallback(() => {
    const ids = pendingBulkDeleteIds;
    if (!ids || ids.length === 0) return;
    setPendingBulkDeleteIds(null);
    void meetingActions.handleBulkDeleteMeetings(ids);
  }, [pendingBulkDeleteIds, meetingActions]);
  const visibleMeetingIds = meetings
    .filter((m) => {
      if (selectedFolderId === "__unfiled__") {
        if (m.folderId) return false;
      } else if (selectedFolderId && m.folderId !== selectedFolderId) {
        return false;
      }
      if (selectedTag && !m.tags.includes(selectedTag)) {
        return false;
      }
      return true;
    })
    .map((m) => m.id);

  return (
    <div className="h-dvh w-full flex overflow-hidden relative">
      <Sidebar
        meetings={meetings}
        allTags={allTags}
        selectedTag={selectedTag}
        onSelectTag={setSelectedTag}
        folders={folders}
        templates={templates}
        selectedFolderId={selectedFolderId}
        onSelectFolder={setSelectedFolderId}
        onUpsertFolder={handleUpsertFolder}
        onDeleteFolder={handleDeleteFolder}
        onExportFolder={handleExportFolder}
        onTogglePin={meetingActions.handleTogglePin}
        onBulkMoveToFolder={meetingActions.handleBulkMoveToFolder}
        onBulkAddTag={meetingActions.handleBulkAddTag}
        onBulkExportBundle={exports.handleExportBundle}
        onRequestBulkDelete={setPendingBulkDeleteIds}
        upcomingEvents={upcomingEvents}
        onPrepCalendarEvent={handlePrepEvent}
        activeMeetingId={activeId}
        recordingMeetingId={recording.recordingMeetingId}
        searchQuery={searchQuery}
        semanticEnabled={semanticSearchEnabled}
        onSemanticToggle={setSemanticSearchEnabled}
        isSemanticActive={isSemanticActive}
        semanticHits={semanticHits}
        onOpenCitation={handleOpenCitation}
        workspaceMode={workspaceMode}
        onOpenActionItems={() => setWorkspaceMode("actions")}
        onOpenCommandPalette={() => setShowCommandPalette(true)}
        importQueue={importQueue.queue}
        onCancelImport={importQueue.cancelItem}
        onClearFinishedImports={importQueue.clearFinished}
        isOpen={isSidebarOpen}
        onClose={() => setIsSidebarOpen(false)}
        onSearchChange={setSearchQuery}
        onSelectMeeting={selectMeeting}
        onNewMeeting={() => void handleNewMeeting()}
        onImportAudio={() => void importQueue.openImportDialog()}
        onRequestDeleteMeeting={setPendingDeleteMeeting}
        onOpenModels={() => setShowModels(true)}
        onOpenSettings={() => openSettingsTab("providers")}
        onOpenShortcuts={() => setShowShortcuts(true)}
        strictLocalOnly={prefs.strictLocalOnly}
        overdueActionCount={overdueActionCount}
      />

      {workspaceMode === "actions" ? (
        <Suspense fallback={null}>
          <ActionItemsWorkspace
            meetings={meetings}
            isSidebarOpen={isSidebarOpen}
            onOpenSidebar={() => setIsSidebarOpen(true)}
            onOpenMeeting={(id) => void selectMeeting(id)}
            onOpenCitation={handleOpenCitation}
            onActionItemsChanged={() => void handleActionItemsChanged()}
            pushToast={pushToast}
          />
        </Suspense>
      ) : activeMeeting ? (
        <>
          <MeetingWorkspace
            meeting={activeMeeting}
            templates={templates}
            allTags={allTags}
            folders={folders}
            isSidebarOpen={isSidebarOpen}
            onOpenSidebar={() => setIsSidebarOpen(true)}
            isDrawerOpen={isDrawerOpen}
            onOpenDrawer={() => setIsDrawerOpen(true)}
            onUpdateMeeting={meetingActions.handleUpdateMeeting}
            onEnhanceNotes={llm.handleEnhanceNotes}
            onCancelEnhance={llm.handleCancelEnhance}
            isEnhancing={llmView.isEnhancingActive}
            enhanceStreamText={llmView.isEnhancingActive ? llm.enhanceStreamText : ""}
            liveNotesEnabled={prefs.liveNotesEnabled}
            liveNotesIntervalSecs={prefs.liveNotesIntervalSecs}
            liveNotesStatusText={liveNotesStatusText}
            liveNotesErrorText={liveNotesErrorText}
            liveNotesStreamText={liveNotesStreamText}
            onToggleLiveNotes={meetingActions.handleToggleLiveNotes}
            onCopyMarkdown={exports.handleCopyMarkdown}
            onExportMarkdown={exports.handleExportMarkdown}
            onExportHtml={exports.handleExportHtml}
            onExportTranscript={exports.handleExportTranscript}
            onPrintMeeting={exports.handlePrintMeeting}
            onExportAudio={exports.handleExportAudio}
            onAddPlaybackBookmark={(timestampMs) =>
              void meetingActions.handleAddPlaybackBookmark(timestampMs)
            }
            onRestoreRevision={handleRestoreRevision}
            onTogglePin={meetingActions.handleTogglePin}
            currentTimestampSecs={currentTimestampSecs}
            syncTargets={syncTargets}
            syncStates={activeSyncStates}
            isSyncing={isManualSyncing}
            onSyncNow={handleSyncMeeting}
            onOpenSyncSettings={() => openSettingsTab("sync")}
            onJumpToTimestamp={handleJumpToTimestamp}
            audioRef={audioRef}
            onPlaybackUpdate={handlePlaybackUpdate}
          />
          <RightDrawer
            meeting={activeMeeting}
            folders={folders}
            allTags={allTags}
            isOpen={isDrawerOpen}
            onClose={() => setIsDrawerOpen(false)}
            onRenameSpeaker={meetingActions.handleRenameSpeaker}
            onDismissSpeakerSuggestion={meetingActions.handleDismissSpeakerSuggestion}
            onAddSpeaker={meetingActions.handleAddSpeaker}
            onMergeSpeakers={meetingActions.handleMergeSpeakers}
            onUpdateSegment={meetingActions.handleUpdateSegment}
            onRetranscribe={meetingActions.handleRetranscribe}
            onApplyGlossary={meetingActions.handleApplyGlossary}
            onUpdateBookmark={meetingActions.handleUpdateBookmark}
            onDeleteBookmark={meetingActions.handleDeleteBookmark}
            onSeekAudio={handleSeekAudio}
            onJumpToTimestamp={handleJumpToTimestamp}
            jumpRequest={jumpRequest}
            onAskAi={llm.handleAskAi}
            onCancelAskAi={llm.handleCancelAskAi}
            onClearQa={llm.handleClearQa}
            qaStreamingText={llmView.isAskingActive ? llm.qaStreamingText : ""}
            isAskingAi={llmView.isAskingActive}
            qaError={llmView.activeQaError}
            onRetryAskAi={() => {
              if (llmView.activeQaError) void llm.handleAskAi(llmView.activeQaError.question);
            }}
            onDismissQaError={() => llm.setQaError(null)}
            libraryMessages={llm.libraryMessages}
            libraryStreamingText={llm.libraryStreamingText}
            isAskingLibrary={llm.isAskingLibrary}
            libraryError={llm.libraryError}
            onAskLibraryAi={llm.handleAskLibraryAi}
            onCancelLibraryAskAi={llm.handleCancelLibraryAskAi}
            onClearLibraryQa={llm.handleClearLibraryQa}
            onRetryLibraryAskAi={() => {
              if (llm.libraryError) {
                void llm.handleAskLibraryAi(llm.libraryError.question, llm.libraryError.filter);
              }
            }}
            onDismissLibraryError={() => llm.setLibraryError(null)}
            onOpenCitation={handleOpenCitation}
            transcriptionProgress={transcriptionProgress}
            playbackTimeMs={playbackTimeMs}
            isAudioPlaying={isAudioPlaying}
            onActionItemsChanged={() => void handleActionItemsChanged()}
          />
        </>
      ) : (
        <EmptyWorkspace
          isSidebarOpen={isSidebarOpen}
          onOpenSidebar={() => setIsSidebarOpen(true)}
          onStartRecording={() => void handleStartRecordingAndFocus(false)}
          onImportAudio={() => void importQueue.openImportDialog()}
          onNewMeeting={() => void handleNewMeeting()}
          onOpenMeeting={(id) => void selectMeeting(id)}
          upcomingEvents={upcomingEvents}
          onPrepCalendarEvent={handlePrepEvent}
        />
      )}

      <RecordingBar
        isRecording={recording.isRecording}
        isPaused={recording.isPaused}
        isStopping={recording.isStopping}
        elapsedSecs={recording.elapsedSecs}
        micLevel={recording.micLevel}
        systemLevel={recording.systemLevel}
        transcriptionMessage={transcriptionProgress}
        liveNotesBadge={liveNotesStatusText}
        canResumeMeeting={canResumeMeeting}
        onStartRecording={() => void handleStartRecordingAndFocus(true)}
        onResumeMeeting={() => {
          setWorkspaceMode("meetings");
          void recording.handleResumeMeeting();
        }}
        onStopRecording={recording.handleStopRecording}
        onPauseRecording={recording.handlePauseRecording}
        onResumeRecording={recording.handleResumeRecording}
        onBookmarkMoment={() => void handleBookmarkMoment()}
        onToggleCallPill={handleToggleCallPill}
      />

      {importQueue.isDragOver && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center p-6 pointer-events-none"
          style={{ backgroundColor: "rgba(31, 94, 75, 0.12)" }}
        >
          <div
            className="px-10 py-8 rounded-2xl border-2 border-dashed text-center space-y-2 backdrop-blur-md"
            style={{
              backgroundColor: "var(--bg-elevated)",
              borderColor: "var(--accent)",
              boxShadow: "var(--shadow-modal)",
            }}
          >
            <div className="font-serif-display text-[24px] font-medium" style={{ color: "var(--ink-primary)" }}>
              Drop audio or video files to import
            </div>
            <p className="text-[13px] m-0" style={{ color: "var(--ink-secondary)" }}>
              Queued sequentially to protect GPU memory (WAV, MP3, M4A, FLAC, OGG, Opus, MP4, WebM, MKV).
            </p>
          </div>
        </div>
      )}

      <Suspense fallback={null}>
        {showCommandPalette && (
          <CommandPalette
            isOpen={showCommandPalette}
            onClose={() => setShowCommandPalette(false)}
            meetings={meetings}
            folders={folders}
            upcomingEvents={upcomingEvents}
            hasActiveMeeting={activeMeeting !== null}
            hasActiveTranscript={(activeMeeting?.segments.length ?? 0) > 0}
            activeMeetingLocalOnly={activeMeeting?.localOnly ?? false}
            activeMeetingPinned={activeMeeting?.isPinned ?? false}
            isRecording={recording.isRecording}
            isPaused={recording.isPaused}
            semanticSearchEnabled={semanticSearchEnabled}
            onSelectMeeting={(id) => void selectMeeting(id)}
            onSelectFolder={setSelectedFolderId}
            onPrepCalendarEvent={(eventId) => void handlePrepEvent(eventId)}
            onOpenActionItems={() => setWorkspaceMode("actions")}
            onNewMeeting={() => void handleNewMeeting()}
            onImportAudio={() => void importQueue.openImportDialog()}
            onStartRecording={() => void handleStartRecordingAndFocus(true)}
            onStopRecording={() => void recording.handleStopRecording()}
            onTogglePause={() => {
              if (recording.isPaused) void recording.handleResumeRecording();
              else void recording.handlePauseRecording();
            }}
            onBookmarkMoment={() => void handleBookmarkMoment()}
            onToggleCallPill={handleToggleCallPill}
            onToggleSemanticSearch={() => setSemanticSearchEnabled((v) => !v)}
            onToggleDrawer={() => setIsDrawerOpen((v) => !v)}
            onEnhanceNotes={() => {
              if (activeMeeting) {
                setWorkspaceMode("meetings");
                void llm.handleEnhanceNotes(activeMeeting.templateId);
              }
            }}
            onTogglePin={() => {
              if (activeMeeting) {
                void meetingActions.handleTogglePin(activeMeeting.id, !activeMeeting.isPinned);
              }
            }}
            onCopyMarkdown={() => void exports.handleCopyMarkdown()}
            onExportMarkdown={() => void exports.handleExportMarkdown()}
            onExportHtml={() => void exports.handleExportHtml()}
            onExportTranscript={(format) => void exports.handleExportTranscript(format)}
            onExportBundle={(format) => void exports.handleExportBundle(visibleMeetingIds, format)}
            onPrintMeeting={exports.handlePrintMeeting}
            onToggleLocalOnly={() => {
              if (activeMeeting) {
                void meetingActions.handleUpdateMeeting(activeMeeting.id, {
                  localOnly: !activeMeeting.localOnly,
                });
              }
            }}
            onOpenSettings={() => openSettingsTab("providers")}
            onOpenModels={() => setShowModels(true)}
            onOpenShortcuts={() => setShowShortcuts(true)}
          />
        )}

        {exports.isPrinting && activeMeeting && <MeetingPrintSheet meeting={activeMeeting} />}
      </Suspense>

      <AppOverlays
        detectedApp={recording.detectedApp}
        toasts={toasts}
        pendingDeleteMeeting={pendingDeleteMeeting}
        pendingBulkDeleteIds={pendingBulkDeleteIds}
        settings={settings}
        templates={templates}
        syncTargets={syncTargets}
        showSettings={showSettings}
        settingsInitialTab={settingsInitialTab}
        showModels={showModels}
        showShortcuts={showShortcuts}
        activeRecordingLocalOnly={activeRecordingLocalOnly}
        onStartRecordingFromBanner={() => void handleStartRecordingAndFocus(true)}
        onDismissBanner={() => recording.setDetectedApp(null)}
        onDismissToast={dismissToast}
        onConfirmDelete={meetingActions.handleConfirmDeleteMeeting}
        onCancelDelete={() => setPendingDeleteMeeting(null)}
        onConfirmBulkDelete={handleConfirmBulkDelete}
        onCancelBulkDelete={() => setPendingBulkDeleteIds(null)}
        onCloseSettings={() => setShowSettings(false)}
        onSettingsUpdated={setSettings}
        onTemplatesUpdated={setTemplates}
        onSyncTargetsUpdated={setSyncTargets}
        onCompleteOnboarding={meetingActions.completeOnboarding}
        onOpenSettings={() => openSettingsTab("providers")}
        onOpenHotkeySettings={() => openSettingsTab("audio")}
        onCloseModels={() => setShowModels(false)}
        onCloseShortcuts={() => setShowShortcuts(false)}
        updater={updater}
      />
    </div>
  );
}

export default App;
