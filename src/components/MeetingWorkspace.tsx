import React, { useEffect, useRef, useState } from "react";
import { Mail, X } from "lucide-react";
import type {
  Folder,
  MeetingDetail,
  MeetingPatch,
  MeetingSyncState,
  NoteRevision,
  SyncTarget,
  Template,
  TranscriptExportFormat,
} from "../types";
import { api } from "../lib";
import { AudioPlayerBar } from "./AudioPlayerBar";
import { useWorkspaceDrafts } from "./workspace/useWorkspaceDrafts";
import { WorkspaceToolbar } from "./workspace/WorkspaceToolbar";
import { WorkspaceMetadata } from "./workspace/WorkspaceMetadata";
import { WorkspaceNoteViews } from "./workspace/WorkspaceNoteViews";
import { EmailComposeDialog } from "./workspace/EmailComposeDialog";

// Meetings whose "summary ready" email prompt was dismissed this
// session (DESIGN.md §11 Q5-A); never re-prompt for them.
const dismissedEmailPrompts = new Set<string>();

export function shouldShowEmailPrompt(args: {
  localOnly: boolean;
  enhancedNotes: string;
  notesBefore: string;
  alreadyDismissed: boolean;
}): boolean {
  return (
    !args.localOnly &&
    args.enhancedNotes.trim().length > 0 &&
    args.enhancedNotes !== args.notesBefore &&
    !args.alreadyDismissed
  );
}

export type { MeetingPatch };

interface MeetingWorkspaceProps {
  meeting: MeetingDetail;
  templates: Template[];
  allTags: string[];
  folders?: Folder[];
  isSidebarOpen: boolean;
  onOpenSidebar: () => void;
  isDrawerOpen: boolean;
  onOpenDrawer: () => void;
  onUpdateMeeting: (meetingId: string, patch: MeetingPatch) => Promise<void>;
  onEnhanceNotes: (templateId: string) => Promise<void>;
  onCancelEnhance: () => void;
  isEnhancing: boolean;
  enhanceStreamText: string;
  liveNotesEnabled: boolean;
  liveNotesIntervalSecs: number;
  liveNotesStatusText: string | null;
  liveNotesErrorText: string | null;
  liveNotesStreamText: string;
  onToggleLiveNotes: () => Promise<void>;
  onCopyMarkdown: () => Promise<void>;
  onExportMarkdown: () => Promise<void>;
  onExportHtml: () => Promise<void>;
  onExportTranscript?: (format: TranscriptExportFormat) => Promise<void>;
  onPrintMeeting: () => void;
  onExportAudio: () => Promise<void>;
  onAddPlaybackBookmark?: (timestampMs: number) => void;
  onRestoreRevision?: (meetingId: string, revisionId: string) => Promise<void>;
  onTogglePin?: (meetingId: string, pinned: boolean) => Promise<void>;
  currentTimestampSecs?: number | null;
  syncTargets: SyncTarget[];
  syncStates: MeetingSyncState[];
  isSyncing: boolean;
  onSyncNow: (targetId?: string) => Promise<void>;
  onOpenSyncSettings: () => void;
  onJumpToTimestamp: (seconds: number) => void;
  audioRef: React.RefObject<HTMLAudioElement | null>;
  onPlaybackUpdate: (currentTimeMs: number, isPlaying: boolean) => void;
}

export const MeetingWorkspace: React.FC<MeetingWorkspaceProps> = ({
  meeting,
  templates,
  allTags,
  folders = [],
  isSidebarOpen,
  onOpenSidebar,
  isDrawerOpen,
  onOpenDrawer,
  onUpdateMeeting,
  onEnhanceNotes,
  onCancelEnhance,
  isEnhancing,
  enhanceStreamText,
  liveNotesEnabled,
  liveNotesIntervalSecs,
  liveNotesStatusText,
  liveNotesErrorText,
  liveNotesStreamText,
  onToggleLiveNotes,
  onCopyMarkdown,
  onExportMarkdown,
  onExportHtml,
  onExportTranscript,
  onPrintMeeting,
  onExportAudio,
  onAddPlaybackBookmark,
  onRestoreRevision,
  onTogglePin,
  currentTimestampSecs = null,
  syncTargets,
  syncStates,
  isSyncing,
  onSyncNow,
  onOpenSyncSettings,
  onJumpToTimestamp,
  audioRef,
  onPlaybackUpdate,
}) => {
  const [copied, setCopied] = useState(false);
  const [showEmailCompose, setShowEmailCompose] = useState(false);
  const [showEmailPrompt, setShowEmailPrompt] = useState(false);
  const wasEnhancingRef = useRef(false);
  const notesAtEnhanceStartRef = useRef<string | null>(null);
  const pendingEmailPromptRef = useRef<string | null>(null);
  const [audioSrc, setAudioSrc] = useState<string | null>(null);
  const [revisions, setRevisions] = useState<NoteRevision[]>([]);
  const [isRestoringRevision, setIsRestoringRevision] = useState(false);
  const drafts = useWorkspaceDrafts({ meeting, onUpdateMeeting });

  // Prompt once when an enhance run finishes with changed, non-empty
  // enhanced notes (DESIGN.md §11 Q5-A/Q7-A). The refreshed meeting may
  // land after the enhancing flag drops, so the prompt arms on the
  // transition and fires when the new notes arrive.
  useEffect(() => {
    if (isEnhancing && !wasEnhancingRef.current) {
      notesAtEnhanceStartRef.current = meeting.enhancedNotes;
    }
    if (!isEnhancing && wasEnhancingRef.current) {
      pendingEmailPromptRef.current = notesAtEnhanceStartRef.current ?? "";
      notesAtEnhanceStartRef.current = null;
    }
    wasEnhancingRef.current = isEnhancing;
  }, [isEnhancing, meeting.enhancedNotes]);

  useEffect(() => {
    const before = pendingEmailPromptRef.current;
    if (before === null) return;
    if (
      shouldShowEmailPrompt({
        localOnly: meeting.localOnly,
        enhancedNotes: meeting.enhancedNotes,
        notesBefore: before,
        alreadyDismissed: dismissedEmailPrompts.has(meeting.id),
      })
    ) {
      pendingEmailPromptRef.current = null;
      setShowEmailPrompt(true);
    }
  }, [meeting.enhancedNotes, meeting.id, meeting.localOnly]);

  const openEmailCompose = () => {
    dismissedEmailPrompts.add(meeting.id);
    setShowEmailPrompt(false);
    setShowEmailCompose(true);
  };
  const dismissEmailPrompt = () => {
    dismissedEmailPrompts.add(meeting.id);
    setShowEmailPrompt(false);
  };

  useEffect(() => {
    let cancelled = false;
    api
      .listNoteRevisions(meeting.id)
      .then((list) => {
        if (!cancelled) setRevisions(list);
      })
      .catch(() => {
        if (!cancelled) setRevisions([]);
      });
    return () => {
      cancelled = true;
    };
  }, [meeting.id, meeting.enhancedNotes]);

  const handleRestoreRevision = async (revisionId: string) => {
    if (!onRestoreRevision) return;
    setIsRestoringRevision(true);
    try {
      await onRestoreRevision(meeting.id, revisionId);
    } finally {
      setIsRestoringRevision(false);
    }
  };

  useEffect(() => {
    let cancelled = false;
    if (!meeting.audioPath || meeting.status === "recording") {
      setAudioSrc(null);
      onPlaybackUpdate(0, false);
      return;
    }
    api
      .getAudioUrl(meeting.id)
      .then((url) => {
        if (!cancelled) setAudioSrc(url);
      })
      .catch(() => {
        if (!cancelled) setAudioSrc(null);
      });
    return () => {
      cancelled = true;
    };
  }, [meeting.id, meeting.audioPath, meeting.status, meeting.durationSecs]);

  const renderedEnhanced = isEnhancing
    ? enhanceStreamText
    : liveNotesStreamText || drafts.enhancedNotes;

  const handleCopy = async () => {
    await onCopyMarkdown();
    setCopied(true);
    setTimeout(() => setCopied(false), 1800);
  };

  return (
    <main className="@container/workspace flex-1 h-full flex flex-col min-w-0 overflow-hidden">
      <WorkspaceToolbar
        meeting={meeting}
        templates={templates}
        viewMode={drafts.viewMode}
        isSidebarOpen={isSidebarOpen}
        isDrawerOpen={isDrawerOpen}
        isEnhancing={isEnhancing}
        copied={copied}
        liveNotesEnabled={liveNotesEnabled}
        liveNotesIntervalSecs={liveNotesIntervalSecs}
        liveNotesStatusText={liveNotesStatusText}
        liveNotesErrorText={liveNotesErrorText}
        syncTargets={syncTargets}
        syncStates={syncStates}
        isSyncing={isSyncing}
        onOpenSidebar={onOpenSidebar}
        onOpenDrawer={onOpenDrawer}
        onChangeViewMode={drafts.setViewMode}
        onUpdateMeeting={onUpdateMeeting}
        onEnhanceNotes={onEnhanceNotes}
        onCancelEnhance={onCancelEnhance}
        onToggleLiveNotes={onToggleLiveNotes}
        onCopy={handleCopy}
        onExportMarkdown={onExportMarkdown}
        onExportHtml={onExportHtml}
        onExportTranscript={onExportTranscript}
        onPrintMeeting={onPrintMeeting}
        onSyncNow={onSyncNow}
        onOpenSyncSettings={onOpenSyncSettings}
        onEmailSummary={() => setShowEmailCompose(true)}
      />

      {showEmailPrompt && !meeting.localOnly && (
        <div
          role="status"
          className="px-4 @[780px]/workspace:px-6 py-2 border-b flex items-center gap-3 shrink-0"
          style={{
            borderColor: "var(--border-hairline)",
            backgroundColor: "var(--accent-subtle)",
            color: "var(--ink-primary)",
          }}
        >
          <Mail className="w-4 h-4 shrink-0" aria-hidden="true" />
          <p className="text-[13px] m-0 flex-1 min-w-0 truncate">
            Summary ready — email it to the attendees?
          </p>
          <button
            type="button"
            onClick={openEmailCompose}
            className="px-2.5 py-1 rounded-lg border text-[12.5px] font-medium cursor-pointer shrink-0"
            style={{
              backgroundColor: "var(--bg-surface)",
              borderColor: "var(--border-strong)",
              color: "var(--ink-primary)",
            }}
          >
            Email summary
          </button>
          <button
            type="button"
            onClick={dismissEmailPrompt}
            aria-label="Dismiss email suggestion"
            className="p-1 rounded-lg cursor-pointer shrink-0"
            style={{ color: "var(--ink-secondary)" }}
          >
            <X className="w-4 h-4" />
          </button>
        </div>
      )}

      <div className="flex-1 overflow-y-auto px-4 @[560px]/workspace:px-6 @[760px]/workspace:px-8 py-5 @[760px]/workspace:py-7 pb-28">
        <div
          className={`mx-auto ${drafts.viewMode === "split" ? "max-w-[1040px]" : "max-w-[68ch]"}`}
        >
          <input
            type="text"
            value={drafts.title}
            onChange={(e) => drafts.handleTitleChange(e.target.value)}
            placeholder="Untitled meeting"
            className="w-full bg-transparent border-none outline-none font-serif-display text-[24px] @[560px]/workspace:text-[32px] font-medium tracking-tight leading-tight mb-2"
            style={{ color: "var(--ink-primary)" }}
          />

          <WorkspaceMetadata
            meeting={meeting}
            allTags={allTags}
            folders={folders}
            onUpdateMeeting={onUpdateMeeting}
            onTogglePin={onTogglePin}
          />

          {audioSrc && (
            <AudioPlayerBar
              audioRef={audioRef}
              audioSrc={audioSrc}
              fallbackDurationSecs={meeting.durationSecs}
              bookmarks={meeting.bookmarks}
              segments={meeting.segments}
              speakers={meeting.speakers}
              onPlaybackUpdate={onPlaybackUpdate}
              onExportAudio={onExportAudio}
              onAddBookmark={onAddPlaybackBookmark}
            />
          )}

          {showEmailCompose && (
            <EmailComposeDialog
              meetingId={meeting.id}
              onClose={() => setShowEmailCompose(false)}
            />
          )}

          <WorkspaceNoteViews
            viewMode={drafts.viewMode}
            manualNotes={drafts.manualNotes}
            enhancedNotes={drafts.enhancedNotes}
            renderedEnhanced={renderedEnhanced}
            isEnhancing={isEnhancing}
            editingEnhanced={drafts.editingEnhanced}
            currentTimestampSecs={currentTimestampSecs}
            revisions={revisions}
            templates={templates}
            isRestoringRevision={isRestoringRevision}
            onRestoreRevision={onRestoreRevision ? handleRestoreRevision : undefined}
            onChangeManual={drafts.handleManualNotesChange}
            onChangeEnhanced={drafts.handleEnhancedNotesChange}
            onToggleEditingEnhanced={drafts.toggleEnhancedEditing}
            onSwitchToManual={() => drafts.setViewMode("manual")}
            onGenerate={() => void onEnhanceNotes(meeting.templateId)}
            onJumpToTimestamp={onJumpToTimestamp}
          />
        </div>
      </div>
    </main>
  );
};
