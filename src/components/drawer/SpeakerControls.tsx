import React, { useState } from "react";
import { Check, Copy, Edit2, GitMerge, RefreshCw, Search, X } from "lucide-react";
import type { MeetingDetail, Speaker } from "../../types";
import {
  computeSpeakerTalkStats,
  formatMs,
  formatTalkDuration,
  type SpeakerTalkStat,
} from "./transcriptUtils";

function TranscriptSearchInput({
  value,
  matchCount,
  onChange,
}: {
  value: string;
  matchCount: number;
  onChange: (val: string) => void;
}) {
  return (
    <div
      className="flex items-center gap-1.5 px-2.5 py-1 rounded-lg border"
      style={{
        backgroundColor: "var(--bg-canvas)",
        borderColor: "var(--border-hairline)",
      }}
    >
      <Search className="w-3.5 h-3.5 shrink-0" style={{ color: "var(--ink-muted)" }} />
      <input
        type="text"
        value={value}
        onChange={(e) => onChange(e.target.value)}
        placeholder="Search transcript..."
        aria-label="Search transcript"
        className="flex-1 min-w-0 bg-transparent border-none outline-none text-[12.5px] placeholder:opacity-60"
      />
      {value.trim() && (
        <>
          <span className="font-mono-time text-[11px] shrink-0" style={{ color: "var(--ink-muted)" }}>
            {matchCount}
          </span>
          <button
            type="button"
            onClick={() => onChange("")}
            aria-label="Clear transcript search"
            className="p-0.5 cursor-pointer shrink-0"
            style={{ color: "var(--ink-muted)" }}
          >
            <X className="w-3 h-3" />
          </button>
        </>
      )}
    </div>
  );
}

function SpeakerPills({
  speakers,
  talkStats,
  selectedSpeaker,
  onToggleSpeaker,
  onStartEditSpeaker,
  onAcceptSuggestion,
  onDismissSuggestion,
}: {
  speakers: Speaker[];
  talkStats: SpeakerTalkStat[];
  selectedSpeaker: string | null;
  onToggleSpeaker: (speakerKey: string | null) => void;
  onStartEditSpeaker: (sp: Speaker) => void;
  onAcceptSuggestion?: (sp: Speaker) => void;
  onDismissSuggestion?: (speakerKey: string) => void;
}) {
  const statsByKey = new Map(talkStats.map((s) => [s.speakerKey, s]));
  return (
    <div className="space-y-1.5">
      <div className="flex flex-wrap items-center gap-1.5">
        {speakers.map((sp) => {
          const active = selectedSpeaker === sp.speakerKey;
          const suggestion = sp.suggestedSpeakerName?.trim();
          const stat = statsByKey.get(sp.speakerKey);
          return (
            <div key={sp.id} className="inline-flex items-center gap-1">
              <div
                className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[12px] border"
                style={{
                  backgroundColor: active ? "var(--bg-active)" : "var(--bg-canvas)",
                  borderColor: active ? "var(--accent)" : "var(--border-hairline)",
                }}
              >
                <button
                  type="button"
                  onClick={() => onToggleSpeaker(active ? null : sp.speakerKey)}
                  className="inline-flex items-center gap-1.5 cursor-pointer"
                >
                  <span
                    className="w-2 h-2 rounded-full"
                    style={{ backgroundColor: sp.color }}
                    aria-hidden="true"
                  />
                  <span>{sp.displayName}</span>
                  {stat && (
                    <span
                      className="font-mono-time text-[10.5px]"
                      style={{ color: "var(--ink-muted)" }}
                      title={formatTalkDuration(stat.durationMs)}
                    >
                      · {stat.percent}%
                    </span>
                  )}
                </button>
                <button
                  type="button"
                  title={`Rename ${sp.displayName}`}
                  onClick={() => onStartEditSpeaker(sp)}
                  className="p-0.5 opacity-60 hover:opacity-100 cursor-pointer"
                >
                  <Edit2 className="w-2.5 h-2.5" aria-hidden="true" />
                </button>
              </div>
              {suggestion && (
                <div
                  className="inline-flex items-center rounded-full border text-[11px] overflow-hidden"
                  style={{
                    backgroundColor: "var(--accent-subtle)",
                    borderColor: "var(--accent)",
                    color: "var(--accent)",
                  }}
                >
                  <button
                    type="button"
                    onClick={() => onAcceptSuggestion?.(sp)}
                    title={
                      sp.suggestedConfidence
                        ? `Accept voice match (${Math.round(sp.suggestedConfidence * 100)}%)`
                        : `Rename ${sp.displayName} to ${suggestion}`
                    }
                    className="px-2 py-0.5 font-medium cursor-pointer"
                  >
                    {suggestion}?
                  </button>
                  <button
                    type="button"
                    onClick={() => onDismissSuggestion?.(sp.speakerKey)}
                    aria-label={`Dismiss suggestion ${suggestion}`}
                    title="Dismiss suggestion"
                    className="pr-1.5 pl-0.5 py-0.5 opacity-75 hover:opacity-100 cursor-pointer"
                  >
                    <X className="w-2.5 h-2.5" aria-hidden="true" />
                  </button>
                </div>
              )}
            </div>
          );
        })}
      </div>
      {talkStats.length > 0 && (
        <div
          role="img"
          aria-label={`Speaker talk time: ${talkStats
            .map((s) => `${s.displayName} ${s.percent}% (${formatTalkDuration(s.durationMs)})`)
            .join(", ")}`}
          className="h-1.5 w-full rounded-full overflow-hidden flex gap-px"
          style={{ backgroundColor: "var(--border-hairline)" }}
        >
          {talkStats.map((stat) => (
            <span
              key={stat.speakerKey}
              style={{
                width: `${Math.max(1, stat.percent)}%`,
                backgroundColor: stat.color,
              }}
              title={`${stat.displayName}: ${stat.percent}% (${formatTalkDuration(stat.durationMs)})`}
            />
          ))}
        </div>
      )}
    </div>
  );
}

function SpeakerEditorForm({
  editingSpeaker,
  speakerDraft,
  voiceprintReady,
  rememberVoice,
  mergeTargets,
  effectiveMergeTarget,
  onChangeDraft,
  onChangeRememberVoice,
  onChangeMergeTarget,
  onSave,
  onMerge,
  onCancel,
}: {
  editingSpeaker: Speaker;
  speakerDraft: string;
  voiceprintReady: boolean;
  rememberVoice: boolean;
  mergeTargets: Speaker[];
  effectiveMergeTarget: string;
  onChangeDraft: (val: string) => void;
  onChangeRememberVoice?: (val: boolean) => void;
  onChangeMergeTarget: (key: string) => void;
  onSave: (e: React.FormEvent) => void;
  onMerge: () => void;
  onCancel: () => void;
}) {
  const showRemember = voiceprintReady && editingSpeaker.speakerKey !== "you";

  return (
    <div className="space-y-1.5 pt-1">
      <form onSubmit={onSave} className="space-y-1.5">
        <div className="flex items-center gap-1.5">
          <input
            type="text"
            autoFocus
            value={speakerDraft}
            onChange={(e) => onChangeDraft(e.target.value)}
            placeholder="Speaker name"
            className="flex-1 min-w-0 px-2 py-1 text-[12.5px] rounded-md border outline-none"
            style={{
              backgroundColor: "var(--bg-canvas)",
              borderColor: "var(--accent)",
            }}
          />
          <button
            type="submit"
            title="Save speaker name"
            className="p-1.5 rounded-md cursor-pointer"
            style={{
              backgroundColor: "var(--accent)",
              color: "var(--accent-ink)",
            }}
          >
            <Check className="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            onClick={onCancel}
            title="Cancel"
            className="p-1.5 rounded-md cursor-pointer"
            style={{ color: "var(--ink-muted)" }}
          >
            <X className="w-3.5 h-3.5" />
          </button>
        </div>

        {showRemember && (
          <label
            className="flex items-center gap-1.5 text-[11.5px] cursor-pointer select-none"
            style={{ color: "var(--ink-secondary)" }}
          >
            <input
              type="checkbox"
              checked={rememberVoice}
              onChange={(e) => onChangeRememberVoice?.(e.target.checked)}
            />
            Remember voice offline
          </label>
        )}
      </form>

      {mergeTargets.length > 0 && (
        <div className="flex items-center gap-1.5 text-[11.5px]">
          <span className="shrink-0" style={{ color: "var(--ink-muted)" }}>
            Merge into
          </span>
          <select
            value={effectiveMergeTarget}
            onChange={(e) => onChangeMergeTarget(e.target.value)}
            aria-label="Merge speaker into"
            className="flex-1 min-w-0 px-2 py-1 rounded-md border text-[12px] outline-none"
            style={{
              backgroundColor: "var(--bg-canvas)",
              borderColor: "var(--border-hairline)",
            }}
          >
            {mergeTargets.map((target) => (
              <option key={target.speakerKey} value={target.speakerKey}>
                {target.displayName}
              </option>
            ))}
          </select>
          <button
            type="button"
            onClick={onMerge}
            className="inline-flex items-center gap-1 px-2 py-1 rounded-md border text-[11.5px] cursor-pointer shrink-0"
            style={{
              backgroundColor: "var(--bg-canvas)",
              borderColor: "var(--border-strong)",
              color: "var(--ink-primary)",
            }}
          >
            <GitMerge className="w-3 h-3" />
            Merge
          </button>
        </div>
      )}
    </div>
  );
}

interface SpeakerBarProps {
  meeting: MeetingDetail;
  filteredCount: number;
  transcriptSearch: string;
  transcriptionProgress: string | null;
  selectedSpeaker: string | null;
  editingSpeaker: Speaker | null;
  speakerDraft: string;
  voiceprintReady?: boolean;
  rememberVoice?: boolean;
  mergeTargets: Speaker[];
  effectiveMergeTarget: string;
  onChangeSearch: (val: string) => void;
  onRetranscribe: () => void;
  onApplyGlossary?: () => void;
  onSelectSpeaker: (key: string | null) => void;
  onStartEditSpeaker: (sp: Speaker) => void;
  onChangeSpeakerDraft: (val: string) => void;
  onChangeRememberVoice?: (val: boolean) => void;
  onChangeMergeTarget: (key: string) => void;
  onSaveSpeaker: (e: React.FormEvent) => void;
  onMergeSpeaker: () => void;
  onCancelEditSpeaker: () => void;
  onAcceptSuggestion?: (sp: Speaker) => void;
  onDismissSuggestion?: (speakerKey: string) => void;
}

export const SpeakerBar: React.FC<SpeakerBarProps> = ({
  meeting,
  filteredCount,
  transcriptSearch,
  transcriptionProgress,
  selectedSpeaker,
  editingSpeaker,
  speakerDraft,
  voiceprintReady = false,
  rememberVoice = false,
  mergeTargets,
  effectiveMergeTarget,
  onChangeSearch,
  onRetranscribe,
  onApplyGlossary,
  onSelectSpeaker,
  onStartEditSpeaker,
  onChangeSpeakerDraft,
  onChangeRememberVoice,
  onChangeMergeTarget,
  onSaveSpeaker,
  onMergeSpeaker,
  onCancelEditSpeaker,
  onAcceptSuggestion,
  onDismissSuggestion,
}) => {
  const [copiedTranscript, setCopiedTranscript] = useState(false);
  const canRetranscribe = Boolean(meeting.audioPath && meeting.status !== "recording");
  const canCopyTranscript = meeting.segments.length > 0;
  const canApplyGlossary = Boolean(
    onApplyGlossary && meeting.segments.length > 0 && meeting.status !== "recording"
  );
  const isTranscribing = meeting.status === "transcribing";
  const talkStats = computeSpeakerTalkStats(meeting.segments, meeting.speakers);

  const handleCopyTranscript = async () => {
    const names = new Map(meeting.speakers.map((s) => [s.speakerKey, s.displayName]));
    const formatted = meeting.segments
      .map((seg) => `[${formatMs(seg.startMs)}] ${names.get(seg.speakerKey) ?? seg.speakerKey}: ${seg.text.trim()}`)
      .join("\n");
    try {
      await navigator.clipboard.writeText(formatted);
      setCopiedTranscript(true);
      window.setTimeout(() => setCopiedTranscript(false), 1800);
    } catch {
      // Clipboard unavailable in some restricted environments.
    }
  };

  return (
    <div className="px-3.5 py-2.5 border-b space-y-2" style={{ borderColor: "var(--border-hairline)" }}>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span className="text-[12px]" style={{ color: "var(--ink-secondary)" }}>
          {meeting.segments.length} segments
          {meeting.speakers.length > 0 ? `, ${meeting.speakers.length} speakers` : ""}
        </span>
        {(canCopyTranscript || canRetranscribe || canApplyGlossary) && (
          <div className="flex flex-wrap items-center gap-1.5 shrink-0">
            {canCopyTranscript && (
              <button
                type="button"
                onClick={() => void handleCopyTranscript()}
                aria-label="Copy transcript"
                title="Copy timestamped transcript"
                className="inline-flex items-center gap-1 text-[12px] px-2 py-1 rounded-md border whitespace-nowrap shrink-0 cursor-pointer focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-[var(--accent)]"
                style={{
                  borderColor: "var(--border-hairline)",
                  backgroundColor: "var(--bg-canvas)",
                  color: "var(--ink-primary)",
                }}
              >
                {copiedTranscript ? (
                  <Check className="w-3 h-3" aria-hidden="true" />
                ) : (
                  <Copy className="w-3 h-3" aria-hidden="true" />
                )}
                {copiedTranscript ? "Copied" : "Copy"}
              </button>
            )}
            {canApplyGlossary && onApplyGlossary && (
              <button
                type="button"
                onClick={onApplyGlossary}
                disabled={isTranscribing}
                title="Apply glossary auto-replace rules to existing segments"
                className="inline-flex items-center gap-1 text-[12px] px-2 py-1 rounded-md border whitespace-nowrap shrink-0 cursor-pointer disabled:opacity-50"
                style={{
                  borderColor: "var(--border-hairline)",
                  backgroundColor: "var(--bg-canvas)",
                  color: "var(--ink-primary)",
                }}
              >
                Apply glossary
              </button>
            )}
            {canRetranscribe && (
              <button
                type="button"
                onClick={onRetranscribe}
                disabled={isTranscribing}
                className="inline-flex items-center gap-1 text-[12px] px-2 py-1 rounded-md border whitespace-nowrap shrink-0 cursor-pointer disabled:opacity-50"
                style={{
                  borderColor: "var(--border-hairline)",
                  backgroundColor: "var(--bg-canvas)",
                  color: "var(--ink-primary)",
                }}
              >
                <RefreshCw className={`w-3 h-3 ${isTranscribing ? "animate-spin" : ""}`} aria-hidden="true" />
                {isTranscribing ? "Processing..." : "Re-transcribe"}
              </button>
            )}
          </div>
        )}
      </div>

      {meeting.segments.length > 0 && (
        <TranscriptSearchInput
          value={transcriptSearch}
          matchCount={filteredCount}
          onChange={onChangeSearch}
        />
      )}

      {transcriptionProgress && (
        <div
          className="text-[12px] px-2.5 py-1.5 rounded-md"
          style={{
            backgroundColor: "var(--accent-subtle)",
            color: "var(--accent)",
          }}
        >
          {transcriptionProgress}
        </div>
      )}

      {meeting.speakers.length > 0 && (
        <SpeakerPills
          speakers={meeting.speakers}
          talkStats={talkStats}
          selectedSpeaker={selectedSpeaker}
          onToggleSpeaker={onSelectSpeaker}
          onStartEditSpeaker={onStartEditSpeaker}
          onAcceptSuggestion={onAcceptSuggestion}
          onDismissSuggestion={onDismissSuggestion}
        />
      )}

      {editingSpeaker && (
        <SpeakerEditorForm
          editingSpeaker={editingSpeaker}
          speakerDraft={speakerDraft}
          voiceprintReady={voiceprintReady}
          rememberVoice={rememberVoice}
          mergeTargets={mergeTargets}
          effectiveMergeTarget={effectiveMergeTarget}
          onChangeDraft={onChangeSpeakerDraft}
          onChangeRememberVoice={onChangeRememberVoice}
          onChangeMergeTarget={onChangeMergeTarget}
          onSave={onSaveSpeaker}
          onMerge={onMergeSpeaker}
          onCancel={onCancelEditSpeaker}
        />
      )}
    </div>
  );
};
