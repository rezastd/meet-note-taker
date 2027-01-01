import React, { useEffect, useRef, useState } from "react";
import type { MeetingDetail, Speaker } from "../../types";
import { api } from "../../lib";
import {
  filterTranscriptSegments,
  findActiveSegmentId,
  findJumpTargetSegment,
  getEmptyTranscriptMessage,
  shouldClearSearchForJump,
} from "./transcriptUtils";
import { SpeakerBar } from "./SpeakerControls";
import { KeyMomentsSection } from "./KeyMomentsSection";
import { TranscriptSegmentRow } from "./TranscriptSegmentRow";
import { useSegmentEditing, useSpeakerEditing } from "./useTranscriptEditing";

interface TranscriptTabProps {
  meeting: MeetingDetail;
  jumpRequest: { ms: number; seq: number } | null;
  transcriptionProgress: string | null;
  playbackTimeMs: number | null;
  isAudioPlaying: boolean;
  onSwitchToTranscript: () => void;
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
}

export const TranscriptTab: React.FC<TranscriptTabProps> = ({
  meeting,
  jumpRequest,
  transcriptionProgress,
  playbackTimeMs,
  isAudioPlaying,
  onSwitchToTranscript,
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
}) => {
  const [selectedSpeaker, setSelectedSpeaker] = useState<string | null>(null);
  const [transcriptSearch, setTranscriptSearch] = useState("");
  const [highlightedSegmentId, setHighlightedSegmentId] = useState<string | null>(null);
  const [voiceprintReady, setVoiceprintReady] = useState(false);

  const transcriptEndRef = useRef<HTMLDivElement | null>(null);
  const segmentRefs = useRef<Map<string, HTMLDivElement>>(new Map());

  useEffect(() => {
    let cancelled = false;
    api
      .getVoiceprintStatus()
      .then((ready) => {
        if (!cancelled) setVoiceprintReady(ready);
      })
      .catch(() => {
        if (!cancelled) setVoiceprintReady(false);
      });
    return () => {
      cancelled = true;
    };
  }, [meeting.id]);

  const speakerEdit = useSpeakerEditing({
    meetingId: meeting.id,
    speakers: meeting.speakers,
    selectedSpeaker,
    setSelectedSpeaker,
    voiceprintReady,
    onRenameSpeaker,
    onMergeSpeakers,
  });

  const segmentEdit = useSegmentEditing({
    meetingId: meeting.id,
    onAddSpeaker,
    onUpdateSegment,
  });

  useEffect(() => {
    setSelectedSpeaker(null);
    setTranscriptSearch("");
    setHighlightedSegmentId(null);
  }, [meeting.id]);

  useEffect(() => {
    if (!jumpRequest) return;
    onSwitchToTranscript();
    const target = findJumpTargetSegment(meeting.segments, jumpRequest.ms);
    if (!target) return;

    if (selectedSpeaker && selectedSpeaker !== target.speakerKey) setSelectedSpeaker(null);
    if (shouldClearSearchForJump(transcriptSearch, target, meeting.speakers)) setTranscriptSearch("");

    setHighlightedSegmentId(target.id);
    const raf = requestAnimationFrame(() => {
      segmentRefs.current.get(target.id)?.scrollIntoView({ behavior: "smooth", block: "center" });
    });
    const timer = setTimeout(() => {
      setHighlightedSegmentId((cur) => (cur === target.id ? null : cur));
    }, 2200);
    return () => {
      cancelAnimationFrame(raf);
      clearTimeout(timer);
    };
  }, [jumpRequest?.seq]);

  useEffect(() => {
    if (meeting.status === "recording") {
      transcriptEndRef.current?.scrollIntoView({ behavior: "smooth" });
    }
  }, [meeting.segments.length, meeting.status]);

  const speakerMap = new Map(meeting.speakers.map((s) => [s.speakerKey, s]));
  const searchNeedle = transcriptSearch.trim().toLowerCase();
  const filteredSegments = filterTranscriptSegments(
    meeting.segments,
    speakerMap,
    selectedSpeaker,
    searchNeedle
  );
  const activeSegmentId = findActiveSegmentId(filteredSegments, playbackTimeMs, isAudioPlaying);

  useEffect(() => {
    if (isAudioPlaying && activeSegmentId) {
      segmentRefs.current.get(activeSegmentId)?.scrollIntoView({
        behavior: "smooth",
        block: "nearest",
      });
    }
  }, [activeSegmentId, isAudioPlaying]);

  return (
    <div className="flex-1 flex flex-col min-h-0">
      <SpeakerBar
        meeting={meeting}
        filteredCount={filteredSegments.length}
        transcriptSearch={transcriptSearch}
        transcriptionProgress={transcriptionProgress}
        selectedSpeaker={selectedSpeaker}
        editingSpeaker={speakerEdit.editingSpeaker}
        speakerDraft={speakerEdit.speakerDraft}
        voiceprintReady={voiceprintReady}
        rememberVoice={speakerEdit.rememberVoice}
        mergeTargets={speakerEdit.mergeTargets}
        effectiveMergeTarget={speakerEdit.effectiveMergeTarget}
        onChangeSearch={setTranscriptSearch}
        onRetranscribe={() => void onRetranscribe()}
        onApplyGlossary={onApplyGlossary ? () => void onApplyGlossary() : undefined}
        onSelectSpeaker={setSelectedSpeaker}
        onStartEditSpeaker={speakerEdit.startEditSpeaker}
        onChangeSpeakerDraft={speakerEdit.setSpeakerDraft}
        onChangeRememberVoice={speakerEdit.setRememberVoice}
        onChangeMergeTarget={speakerEdit.setMergeTargetKey}
        onSaveSpeaker={(e) => void speakerEdit.handleSaveSpeaker(e)}
        onMergeSpeaker={() => void speakerEdit.handleMergeSpeaker()}
        onCancelEditSpeaker={speakerEdit.cancelEditSpeaker}
        onAcceptSuggestion={(sp) => {
          if (sp.suggestedSpeakerName) {
            void onRenameSpeaker(sp.speakerKey, sp.suggestedSpeakerName, true);
          }
        }}
        onDismissSuggestion={(speakerKey) => {
          if (onDismissSpeakerSuggestion) {
            void onDismissSpeakerSuggestion(speakerKey);
          }
        }}
      />

      <KeyMomentsSection
        bookmarks={meeting.bookmarks}
        onSeekAudio={onSeekAudio}
        onUpdateBookmark={onUpdateBookmark}
        onDeleteBookmark={onDeleteBookmark}
      />

      <div className="flex-1 overflow-y-auto px-3.5 py-3 space-y-3.5 pb-20">
        {filteredSegments.length === 0 ? (
          <div className="text-center py-12 text-[13px]" style={{ color: "var(--ink-muted)" }}>
            {getEmptyTranscriptMessage(meeting.status, Boolean(searchNeedle || selectedSpeaker))}
          </div>
        ) : (
          filteredSegments.map((seg) => (
            <TranscriptSegmentRow
              key={seg.id}
              seg={seg}
              speaker={speakerMap.get(seg.speakerKey)}
              speakers={meeting.speakers}
              isActive={seg.id === activeSegmentId || seg.id === highlightedSegmentId}
              isEditing={segmentEdit.editingSegmentId === seg.id}
              isRecording={meeting.status === "recording"}
              searchNeedle={searchNeedle}
              segDraftText={segmentEdit.segDraftText}
              segDraftSpeakerKey={segmentEdit.segDraftSpeakerKey}
              isAddingSegSpeaker={segmentEdit.isAddingSegSpeaker}
              newSegSpeakerName={segmentEdit.newSegSpeakerName}
              savingSegment={segmentEdit.savingSegment}
              setRowRef={(el) => {
                if (el) segmentRefs.current.set(seg.id, el);
                else segmentRefs.current.delete(seg.id);
              }}
              onRenameSpeakerClick={speakerEdit.startEditSpeaker}
              onStartEditSegment={segmentEdit.startEditSegment}
              onSeekAudio={onSeekAudio}
              onChangeDraftText={segmentEdit.setSegDraftText}
              onSelectSpeakerKey={(key) => {
                segmentEdit.setIsAddingSegSpeaker(false);
                segmentEdit.setSegDraftSpeakerKey(key);
              }}
              onStartAddingSpeaker={() => segmentEdit.setIsAddingSegSpeaker(true)}
              onChangeNewSpeakerName={segmentEdit.setNewSegSpeakerName}
              onAddInlineSpeaker={() => void segmentEdit.handleAddInlineSpeaker()}
              onCancelAddSpeaker={() => {
                segmentEdit.setIsAddingSegSpeaker(false);
                segmentEdit.setNewSegSpeakerName("");
              }}
              onSaveSegment={() => void segmentEdit.handleSaveSegment(seg.id)}
              onCancelEditSegment={segmentEdit.cancelEditSegment}
            />
          ))
        )}
        <div ref={transcriptEndRef} />
      </div>
    </div>
  );
};
