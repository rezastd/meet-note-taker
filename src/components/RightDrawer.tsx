import React, { useState } from "react";
import { ListChecks, MessageSquare, PanelRightClose, Users } from "lucide-react";
import type { Folder, LibraryFilter, LibraryQaMessage, MeetingDetail, Speaker } from "../types";
import { TranscriptTab } from "./drawer/TranscriptTab";
import { AskAiTab } from "./drawer/AskAiTab";
import { ActionsTab } from "./drawer/ActionsTab";

interface RightDrawerProps {
  meeting: MeetingDetail;
  folders?: Folder[];
  allTags?: string[];
  isOpen: boolean;
  onClose: () => void;
  onRenameSpeaker: (
    speakerKey: string,
    newName: string,
    rememberVoice?: boolean
  ) => Promise<void>;
  onDismissSpeakerSuggestion?: (speakerKey: string) => Promise<void>;
  onAddSpeaker: (displayName: string) => Promise<Speaker | null>;
  onMergeSpeakers: (fromSpeakerKey: string, intoSpeakerKey: string) => Promise<void>;
  onUpdateSegment: (
    segmentId: string,
    patch: { text?: string; speakerKey?: string }
  ) => Promise<void>;
  onRetranscribe: () => Promise<void>;
  onApplyGlossary?: () => Promise<void>;
  onUpdateBookmark?: (id: string, label: string) => Promise<void>;
  onDeleteBookmark?: (id: string) => Promise<void>;
  onSeekAudio: (seconds: number) => void;
  onJumpToTimestamp: (seconds: number) => void;
  jumpRequest: { ms: number; seq: number } | null;
  onAskAi: (question: string) => Promise<void>;
  onCancelAskAi: () => void;
  onClearQa: () => Promise<void>;
  qaStreamingText: string;
  isAskingAi: boolean;
  qaError: { question: string; message: string } | null;
  onRetryAskAi: () => void;
  onDismissQaError: () => void;
  libraryMessages?: LibraryQaMessage[];
  libraryStreamingText?: string;
  isAskingLibrary?: boolean;
  libraryError?: { question: string; message: string; filter?: LibraryFilter } | null;
  onAskLibraryAi?: (question: string, filter?: LibraryFilter) => Promise<void>;
  onCancelLibraryAskAi?: () => void;
  onClearLibraryQa?: () => Promise<void>;
  onRetryLibraryAskAi?: () => void;
  onDismissLibraryError?: () => void;
  onOpenCitation?: (meetingId: string, startMs: number | null) => void;
  transcriptionProgress: string | null;
  playbackTimeMs: number | null;
  isAudioPlaying: boolean;
  onActionItemsChanged?: () => void;
}

export const RightDrawer: React.FC<RightDrawerProps> = ({
  meeting,
  folders = [],
  allTags = [],
  isOpen,
  onClose,
  onRenameSpeaker,
  onDismissSpeakerSuggestion,
  onAddSpeaker,
  onMergeSpeakers,
  onUpdateSegment,
  onRetranscribe,
  onApplyGlossary,
  onUpdateBookmark,
  onDeleteBookmark,
  onSeekAudio,
  onJumpToTimestamp,
  jumpRequest,
  onAskAi,
  onCancelAskAi,
  onClearQa,
  qaStreamingText,
  isAskingAi,
  qaError,
  onRetryAskAi,
  onDismissQaError,
  libraryMessages,
  libraryStreamingText,
  isAskingLibrary,
  libraryError,
  onAskLibraryAi,
  onCancelLibraryAskAi,
  onClearLibraryQa,
  onRetryLibraryAskAi,
  onDismissLibraryError,
  onOpenCitation,
  transcriptionProgress,
  playbackTimeMs,
  isAudioPlaying,
  onActionItemsChanged,
}) => {
  const [tab, setTab] = useState<"transcript" | "ask" | "actions">("transcript");
  const openActionCount = meeting.actionItems.filter((i) => i.status !== "done").length;

  if (!isOpen) return null;

  return (
    <aside
      className="w-[292px] lg:w-[308px] xl:w-[336px] 2xl:w-[380px] shrink-0 h-full flex flex-col border-l max-[899px]:fixed max-[899px]:inset-y-0 max-[899px]:right-0 max-[899px]:z-40 max-[899px]:shadow-2xl max-[899px]:max-w-[85vw]"
      style={{
        backgroundColor: "var(--bg-sidebar)",
        borderColor: "var(--border-hairline)",
      }}
    >
      <div
        className="px-3.5 py-2.5 border-b flex items-center justify-between gap-2"
        style={{ borderColor: "var(--border-hairline)" }}
      >
        <div
          className="flex items-center p-0.5 rounded-lg border min-w-0"
          style={{
            backgroundColor: "var(--bg-canvas)",
            borderColor: "var(--border-hairline)",
          }}
        >
          <button
            type="button"
            onClick={() => setTab("transcript")}
            className="flex items-center gap-1.5 px-2.5 py-1 rounded-md text-[12.5px] font-medium whitespace-nowrap cursor-pointer transition-colors"
            style={{
              backgroundColor: tab === "transcript" ? "var(--bg-active)" : "transparent",
              color: tab === "transcript" ? "var(--accent)" : "var(--ink-secondary)",
            }}
          >
            <Users className="w-3.5 h-3.5 shrink-0" />
            Transcript
          </button>
          <button
            type="button"
            onClick={() => setTab("ask")}
            className="flex items-center gap-1.5 px-2.5 py-1 rounded-md text-[12.5px] font-medium whitespace-nowrap cursor-pointer transition-colors"
            style={{
              backgroundColor: tab === "ask" ? "var(--bg-active)" : "transparent",
              color: tab === "ask" ? "var(--accent)" : "var(--ink-secondary)",
            }}
          >
            <MessageSquare className="w-3.5 h-3.5 shrink-0" />
            Ask AI
          </button>
          <button
            type="button"
            onClick={() => setTab("actions")}
            className="flex items-center gap-1.5 px-2.5 py-1 rounded-md text-[12.5px] font-medium whitespace-nowrap cursor-pointer transition-colors"
            style={{
              backgroundColor: tab === "actions" ? "var(--bg-active)" : "transparent",
              color: tab === "actions" ? "var(--accent)" : "var(--ink-secondary)",
            }}
          >
            <ListChecks className="w-3.5 h-3.5 shrink-0" />
            Actions
            {openActionCount > 0 && (
              <span
                className="text-[10.5px] font-semibold px-1 rounded-full"
                style={{ backgroundColor: "var(--bg-active)", color: "var(--ink-secondary)" }}
              >
                {openActionCount}
              </span>
            )}
          </button>
        </div>

        <button
          type="button"
          onClick={onClose}
          title="Close panel"
          className="p-1.5 rounded-md cursor-pointer shrink-0"
          style={{ color: "var(--ink-secondary)" }}
        >
          <PanelRightClose className="w-4 h-4" />
        </button>
      </div>

      {tab === "transcript" ? (
        <TranscriptTab
          meeting={meeting}
          jumpRequest={jumpRequest}
          transcriptionProgress={transcriptionProgress}
          playbackTimeMs={playbackTimeMs}
          isAudioPlaying={isAudioPlaying}
          onSwitchToTranscript={() => setTab("transcript")}
          onRenameSpeaker={onRenameSpeaker}
          onDismissSpeakerSuggestion={onDismissSpeakerSuggestion}
          onAddSpeaker={onAddSpeaker}
          onMergeSpeakers={onMergeSpeakers}
          onUpdateSegment={onUpdateSegment}
          onRetranscribe={onRetranscribe}
          onApplyGlossary={onApplyGlossary}
          onUpdateBookmark={onUpdateBookmark}
          onDeleteBookmark={onDeleteBookmark}
          onSeekAudio={onSeekAudio}
        />
      ) : tab === "ask" ? (
        <AskAiTab
          qaMessages={meeting.qaMessages}
          qaStreamingText={qaStreamingText}
          isAskingAi={isAskingAi}
          qaError={qaError}
          onAskAi={onAskAi}
          onCancelAskAi={onCancelAskAi}
          onClearQa={onClearQa}
          onRetryAskAi={onRetryAskAi}
          onDismissQaError={onDismissQaError}
          onJumpToTimestamp={onJumpToTimestamp}
          folders={folders}
          allTags={allTags}
          libraryMessages={libraryMessages}
          libraryStreamingText={libraryStreamingText}
          isAskingLibrary={isAskingLibrary}
          libraryError={libraryError}
          onAskLibraryAi={onAskLibraryAi}
          onCancelLibraryAskAi={onCancelLibraryAskAi}
          onClearLibraryQa={onClearLibraryQa}
          onRetryLibraryAskAi={onRetryLibraryAskAi}
          onDismissLibraryError={onDismissLibraryError}
          onOpenCitation={onOpenCitation}
        />
      ) : (
        <ActionsTab
          key={meeting.id}
          meeting={meeting}
          onJumpToTimestamp={onJumpToTimestamp}
          onItemsChanged={onActionItemsChanged}
        />
      )}
    </aside>
  );
};
