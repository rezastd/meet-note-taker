import React from "react";
import { Edit2 } from "lucide-react";
import type { Speaker, TranscriptSegment } from "../../types";
import { formatMs, renderHighlightedText } from "./transcriptUtils";

function NewSpeakerInlineInput({
  value,
  onChange,
  onAdd,
  onCancel,
}: {
  value: string;
  onChange: (val: string) => void;
  onAdd: () => void;
  onCancel: () => void;
}) {
  return (
    <div className="flex items-center gap-1.5">
      <input
        type="text"
        autoFocus
        value={value}
        onChange={(e) => onChange(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            onAdd();
          } else if (e.key === "Escape") {
            onCancel();
          }
        }}
        placeholder="New speaker name..."
        className="flex-1 min-w-0 px-2 py-1 rounded-md border text-[12px] outline-none"
        style={{
          backgroundColor: "var(--bg-surface)",
          borderColor: "var(--accent)",
        }}
      />
      <button
        type="button"
        onClick={onAdd}
        disabled={!value.trim()}
        className="px-2 py-1 rounded-md text-[11.5px] font-medium cursor-pointer disabled:opacity-45"
        style={{
          backgroundColor: "var(--accent)",
          color: "var(--accent-ink)",
        }}
      >
        Add
      </button>
    </div>
  );
}

function SegmentEditForm({
  speakers,
  segDraftText,
  segDraftSpeakerKey,
  isAddingSegSpeaker,
  newSegSpeakerName,
  savingSegment,
  onChangeDraftText,
  onSelectSpeakerKey,
  onStartAddingSpeaker,
  onChangeNewSpeakerName,
  onAddInlineSpeaker,
  onCancelAddSpeaker,
  onSave,
  onCancel,
}: {
  speakers: Speaker[];
  segDraftText: string;
  segDraftSpeakerKey: string;
  isAddingSegSpeaker: boolean;
  newSegSpeakerName: string;
  savingSegment: boolean;
  onChangeDraftText: (val: string) => void;
  onSelectSpeakerKey: (key: string) => void;
  onStartAddingSpeaker: () => void;
  onChangeNewSpeakerName: (val: string) => void;
  onAddInlineSpeaker: () => void;
  onCancelAddSpeaker: () => void;
  onSave: () => void;
  onCancel: () => void;
}) {
  return (
    <div
      className="mt-1 p-2 rounded-lg border space-y-2"
      style={{
        backgroundColor: "var(--bg-canvas)",
        borderColor: "var(--border-strong)",
      }}
    >
      <div className="flex items-center gap-1.5">
        <select
          value={isAddingSegSpeaker ? "__new__" : segDraftSpeakerKey}
          onChange={(e) => {
            if (e.target.value === "__new__") {
              onStartAddingSpeaker();
            } else {
              onSelectSpeakerKey(e.target.value);
            }
          }}
          aria-label="Segment speaker"
          className="flex-1 min-w-0 px-2 py-1 rounded-md border text-[12px] outline-none"
          style={{
            backgroundColor: "var(--bg-surface)",
            borderColor: "var(--border-hairline)",
          }}
        >
          {speakers.map((s) => (
            <option key={s.speakerKey} value={s.speakerKey}>
              {s.displayName}
            </option>
          ))}
          <option value="__new__">+ New speaker...</option>
        </select>
      </div>

      {isAddingSegSpeaker && (
        <NewSpeakerInlineInput
          value={newSegSpeakerName}
          onChange={onChangeNewSpeakerName}
          onAdd={onAddInlineSpeaker}
          onCancel={onCancelAddSpeaker}
        />
      )}

      <textarea
        value={segDraftText}
        onChange={(e) => onChangeDraftText(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            onCancel();
          } else if ((e.metaKey || e.ctrlKey) && e.key === "Enter") {
            e.preventDefault();
            onSave();
          }
        }}
        rows={3}
        className="w-full px-2 py-1.5 rounded-md border text-[13px] leading-relaxed outline-none resize-y"
        style={{
          backgroundColor: "var(--bg-surface)",
          borderColor: "var(--border-hairline)",
        }}
      />

      <div className="flex items-center justify-end gap-1.5">
        <button
          type="button"
          onClick={onCancel}
          className="px-2.5 py-1 rounded-md border text-[12px] cursor-pointer"
          style={{
            borderColor: "var(--border-hairline)",
            color: "var(--ink-secondary)",
          }}
        >
          Cancel
        </button>
        <button
          type="button"
          onClick={onSave}
          disabled={!segDraftText.trim() || savingSegment || isAddingSegSpeaker}
          className="px-2.5 py-1 rounded-md text-[12px] font-medium cursor-pointer disabled:opacity-45"
          style={{
            backgroundColor: "var(--accent)",
            color: "var(--accent-ink)",
          }}
        >
          {savingSegment ? "Saving..." : "Save"}
        </button>
      </div>
    </div>
  );
}

interface TranscriptSegmentRowProps {
  seg: TranscriptSegment;
  speaker: Speaker | undefined;
  speakers: Speaker[];
  isActive: boolean;
  isEditing: boolean;
  isRecording: boolean;
  searchNeedle: string;
  segDraftText: string;
  segDraftSpeakerKey: string;
  isAddingSegSpeaker: boolean;
  newSegSpeakerName: string;
  savingSegment: boolean;
  setRowRef: (el: HTMLDivElement | null) => void;
  onRenameSpeakerClick: (sp: Speaker) => void;
  onStartEditSegment: (seg: TranscriptSegment) => void;
  onSeekAudio: (seconds: number) => void;
  onChangeDraftText: (val: string) => void;
  onSelectSpeakerKey: (key: string) => void;
  onStartAddingSpeaker: () => void;
  onChangeNewSpeakerName: (val: string) => void;
  onAddInlineSpeaker: () => void;
  onCancelAddSpeaker: () => void;
  onSaveSegment: () => void;
  onCancelEditSegment: () => void;
}

export const TranscriptSegmentRow: React.FC<TranscriptSegmentRowProps> = ({
  seg,
  speaker,
  speakers,
  isActive,
  isEditing,
  isRecording,
  searchNeedle,
  segDraftText,
  segDraftSpeakerKey,
  isAddingSegSpeaker,
  newSegSpeakerName,
  savingSegment,
  setRowRef,
  onRenameSpeakerClick,
  onStartEditSegment,
  onSeekAudio,
  onChangeDraftText,
  onSelectSpeakerKey,
  onStartAddingSpeaker,
  onChangeNewSpeakerName,
  onAddInlineSpeaker,
  onCancelAddSpeaker,
  onSaveSegment,
  onCancelEditSegment,
}) => {
  const displayName = speaker?.displayName || seg.speakerKey;
  const color = speaker?.color || "var(--accent)";
  const activeStyle = isActive
    ? { backgroundColor: "var(--bg-active)", borderLeftColor: "var(--accent)" }
    : undefined;

  return (
    <div
      ref={setRowRef}
      className={`group rounded-lg transition-colors ${
        isActive ? "px-2.5 py-2 -mx-2.5 border-l-2" : ""
      }`}
      style={activeStyle}
    >
      <div className="flex items-center justify-between gap-2 mb-0.5">
        <button
          type="button"
          onClick={() => {
            if (speaker) onRenameSpeakerClick(speaker);
          }}
          className="inline-flex items-center gap-1.5 text-[12.5px] font-medium cursor-pointer hover:underline"
          style={{ color }}
        >
          {displayName}
        </button>
        <div className="flex items-center gap-1.5">
          {!seg.isFinal && (
            <span
              className="text-[10.5px] px-1.5 rounded"
              style={{
                backgroundColor: "var(--bg-hover)",
                color: "var(--ink-muted)",
              }}
            >
              Live
            </span>
          )}
          {!isRecording && !isEditing && (
            <button
              type="button"
              onClick={() => onStartEditSegment(seg)}
              title="Edit transcript line or speaker"
              aria-label="Edit transcript line"
              className="opacity-0 group-hover:opacity-100 focus-visible:opacity-100 p-0.5 rounded transition-opacity cursor-pointer"
              style={{ color: "var(--ink-muted)" }}
            >
              <Edit2 className="w-3 h-3" />
            </button>
          )}
          <button
            type="button"
            onClick={() => onSeekAudio(seg.startMs / 1000)}
            title="Jump audio to timestamp"
            className="font-mono-time text-[11.5px] cursor-pointer hover:underline"
            style={{ color: "var(--ink-muted)" }}
          >
            {formatMs(seg.startMs)}
          </button>
        </div>
      </div>

      {isEditing ? (
        <SegmentEditForm
          speakers={speakers}
          segDraftText={segDraftText}
          segDraftSpeakerKey={segDraftSpeakerKey}
          isAddingSegSpeaker={isAddingSegSpeaker}
          newSegSpeakerName={newSegSpeakerName}
          savingSegment={savingSegment}
          onChangeDraftText={onChangeDraftText}
          onSelectSpeakerKey={onSelectSpeakerKey}
          onStartAddingSpeaker={onStartAddingSpeaker}
          onChangeNewSpeakerName={onChangeNewSpeakerName}
          onAddInlineSpeaker={onAddInlineSpeaker}
          onCancelAddSpeaker={onCancelAddSpeaker}
          onSave={onSaveSegment}
          onCancel={onCancelEditSegment}
        />
      ) : (
        <p className="text-[13.5px] leading-relaxed m-0 break-words" style={{ color: "var(--ink-primary)" }}>
          {renderHighlightedText(seg.text, searchNeedle)}
        </p>
      )}
    </div>
  );
};
