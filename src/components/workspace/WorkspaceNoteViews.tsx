import React from "react";
import { Edit3 } from "lucide-react";
import type { NoteRevision, Template } from "../../types";
import { MarkdownWithTimestamps } from "../MarkdownWithTimestamps";
import { EditorialMarkdownEditor } from "./EditorialMarkdownEditor";
import { NoteHistoryPanel } from "./NoteHistoryPanel";
import type { WorkspaceViewMode } from "./useWorkspaceDrafts";

function ManualNotesView({
  manualNotes,
  currentTimestampSecs,
  onChange,
  onJumpToTimestamp,
}: {
  manualNotes: string;
  currentTimestampSecs: number | null;
  onChange: (val: string) => void;
  onJumpToTimestamp: (seconds: number) => void;
}) {
  return (
    <EditorialMarkdownEditor
      value={manualNotes}
      onChange={onChange}
      ariaLabel="My rough notes"
      placeholder={
        "Jot down rough thoughts, names, or key bullets during the meeting...\n\nWhen the call wraps up, click Enhance notes to weave your notes together with the diarized transcript."
      }
      minRows={16}
      currentTimestampSecs={currentTimestampSecs}
      allowPreviewToggle={true}
      onJumpToTimestamp={onJumpToTimestamp}
    />
  );
}

function EnhancedEmptyState({
  onSwitchToManual,
  onGenerate,
}: {
  onSwitchToManual: () => void;
  onGenerate: () => void;
}) {
  return (
    <div
      className="py-10 px-6 rounded-xl border text-center space-y-3"
      style={{
        backgroundColor: "var(--bg-sidebar)",
        borderColor: "var(--border-hairline)",
      }}
    >
      <p className="text-[15px] font-medium m-0">No enhanced notes yet</p>
      <p className="text-[13.5px] max-w-md mx-auto m-0" style={{ color: "var(--ink-secondary)" }}>
        Jot rough bullets in <strong>My notes</strong> while talking, or click{" "}
        <strong>Enhance notes</strong> once you have a transcript to generate structured notes.
      </p>
      <div className="pt-2 flex flex-wrap items-center justify-center gap-2">
        <button
          type="button"
          onClick={onSwitchToManual}
          className="px-3 py-1.5 rounded-lg border text-[13px] cursor-pointer"
          style={{
            borderColor: "var(--border-strong)",
            backgroundColor: "var(--bg-surface)",
          }}
        >
          Write rough notes
        </button>
        <button
          type="button"
          onClick={onGenerate}
          className="px-3 py-1.5 rounded-lg text-[13px] font-medium cursor-pointer"
          style={{
            backgroundColor: "var(--accent)",
            color: "var(--accent-ink)",
          }}
        >
          Generate from transcript
        </button>
      </div>
    </div>
  );
}

function EnhancedNotesView({
  renderedEnhanced,
  enhancedNotes,
  isEnhancing,
  editingEnhanced,
  currentTimestampSecs,
  revisions = [],
  templates = [],
  isRestoringRevision = false,
  onRestoreRevision,
  onToggleEditing,
  onChangeEnhanced,
  onSwitchToManual,
  onGenerate,
  onJumpToTimestamp,
}: {
  renderedEnhanced: string;
  enhancedNotes: string;
  isEnhancing: boolean;
  editingEnhanced: boolean;
  currentTimestampSecs: number | null;
  revisions?: NoteRevision[];
  templates?: Template[];
  isRestoringRevision?: boolean;
  onRestoreRevision?: (revisionId: string) => Promise<void>;
  onToggleEditing: () => void;
  onChangeEnhanced: (val: string) => void;
  onSwitchToManual: () => void;
  onGenerate: () => void;
  onJumpToTimestamp: (seconds: number) => void;
}) {
  if (!renderedEnhanced.trim() && !isEnhancing) {
    return (
      <div className="space-y-3">
        {revisions.length > 0 && onRestoreRevision && (
          <div className="flex justify-end">
            <NoteHistoryPanel
              revisions={revisions}
              templates={templates}
              isRestoring={isRestoringRevision}
              onRestore={onRestoreRevision}
              onJumpToTimestamp={onJumpToTimestamp}
            />
          </div>
        )}
        <EnhancedEmptyState onSwitchToManual={onSwitchToManual} onGenerate={onGenerate} />
      </div>
    );
  }

  const showEditor = editingEnhanced && !isEnhancing;

  return (
    <div>
      {!isEnhancing && (
        <div className="flex flex-wrap items-start justify-end gap-2 mb-2">
          {revisions.length > 0 && onRestoreRevision && (
            <NoteHistoryPanel
              revisions={revisions}
              templates={templates}
              isRestoring={isRestoringRevision}
              onRestore={onRestoreRevision}
              onJumpToTimestamp={onJumpToTimestamp}
            />
          )}
          <button
            type="button"
            onClick={onToggleEditing}
            className="inline-flex items-center gap-1.5 text-[12.5px] px-2.5 py-1 rounded-md border cursor-pointer"
            style={{
              borderColor: "var(--border-hairline)",
              color: "var(--ink-secondary)",
            }}
          >
            <Edit3 className="w-3.5 h-3.5" aria-hidden="true" />
            {editingEnhanced ? "Done editing" : "Edit Markdown"}
          </button>
        </div>
      )}
      {showEditor ? (
        <EditorialMarkdownEditor
          value={enhancedNotes}
          onChange={onChangeEnhanced}
          ariaLabel="Enhanced notes Markdown"
          minRows={18}
          monospace={true}
          bordered={true}
          textClassName="text-[14.5px] leading-relaxed"
          currentTimestampSecs={currentTimestampSecs}
          onJumpToTimestamp={onJumpToTimestamp}
        />
      ) : (
        <MarkdownWithTimestamps
          content={renderedEnhanced}
          onTimestampClick={onJumpToTimestamp}
          className="folio-markdown"
        />
      )}
    </div>
  );
}

function SplitNotesView({
  manualNotes,
  renderedEnhanced,
  currentTimestampSecs,
  onChangeManual,
  onJumpToTimestamp,
}: {
  manualNotes: string;
  renderedEnhanced: string;
  currentTimestampSecs: number | null;
  onChangeManual: (val: string) => void;
  onJumpToTimestamp: (seconds: number) => void;
}) {
  return (
    <div className="grid grid-cols-1 @[680px]/workspace:grid-cols-2 gap-6 @[680px]/workspace:gap-8">
      <div className="min-w-0">
        <div
          className="text-[13px] font-medium pb-2 mb-3 border-b"
          style={{
            color: "var(--ink-secondary)",
            borderColor: "var(--border-hairline)",
          }}
        >
          My rough notes
        </div>
        <EditorialMarkdownEditor
          value={manualNotes}
          onChange={onChangeManual}
          ariaLabel="My rough notes"
          placeholder="Jot down rough thoughts..."
          minRows={18}
          textClassName="text-[14.5px] leading-relaxed"
          currentTimestampSecs={currentTimestampSecs}
          onJumpToTimestamp={onJumpToTimestamp}
        />
      </div>
      <div className="min-w-0">
        <div
          className="text-[13px] font-medium pb-2 mb-3 border-b"
          style={{
            color: "var(--ink-secondary)",
            borderColor: "var(--border-hairline)",
          }}
        >
          Enhanced notes
        </div>
        {renderedEnhanced.trim() ? (
          <MarkdownWithTimestamps
            content={renderedEnhanced}
            onTimestampClick={onJumpToTimestamp}
            className="folio-markdown text-[14.5px]"
          />
        ) : (
          <p className="text-[13.5px]" style={{ color: "var(--ink-muted)" }}>
            Click Enhance notes to synthesize your rough notes and transcript.
          </p>
        )}
      </div>
    </div>
  );
}

export const WorkspaceNoteViews: React.FC<{
  viewMode: WorkspaceViewMode;
  manualNotes: string;
  enhancedNotes: string;
  renderedEnhanced: string;
  isEnhancing: boolean;
  editingEnhanced: boolean;
  currentTimestampSecs?: number | null;
  revisions?: NoteRevision[];
  templates?: Template[];
  isRestoringRevision?: boolean;
  onRestoreRevision?: (revisionId: string) => Promise<void>;
  onChangeManual: (val: string) => void;
  onChangeEnhanced: (val: string) => void;
  onToggleEditingEnhanced: () => void;
  onSwitchToManual: () => void;
  onGenerate: () => void;
  onJumpToTimestamp: (seconds: number) => void;
}> = ({
  viewMode,
  manualNotes,
  enhancedNotes,
  renderedEnhanced,
  isEnhancing,
  editingEnhanced,
  currentTimestampSecs = null,
  revisions = [],
  templates = [],
  isRestoringRevision = false,
  onRestoreRevision,
  onChangeManual,
  onChangeEnhanced,
  onToggleEditingEnhanced,
  onSwitchToManual,
  onGenerate,
  onJumpToTimestamp,
}) => {
  if (viewMode === "manual") {
    return (
      <ManualNotesView
        manualNotes={manualNotes}
        currentTimestampSecs={currentTimestampSecs}
        onChange={onChangeManual}
        onJumpToTimestamp={onJumpToTimestamp}
      />
    );
  }

  if (viewMode === "enhanced") {
    return (
      <EnhancedNotesView
        renderedEnhanced={renderedEnhanced}
        enhancedNotes={enhancedNotes}
        isEnhancing={isEnhancing}
        editingEnhanced={editingEnhanced}
        currentTimestampSecs={currentTimestampSecs}
        revisions={revisions}
        templates={templates}
        isRestoringRevision={isRestoringRevision}
        onRestoreRevision={onRestoreRevision}
        onToggleEditing={onToggleEditingEnhanced}
        onChangeEnhanced={onChangeEnhanced}
        onSwitchToManual={onSwitchToManual}
        onGenerate={onGenerate}
        onJumpToTimestamp={onJumpToTimestamp}
      />
    );
  }

  return (
    <SplitNotesView
      manualNotes={manualNotes}
      renderedEnhanced={renderedEnhanced}
      currentTimestampSecs={currentTimestampSecs}
      onChangeManual={onChangeManual}
      onJumpToTimestamp={onJumpToTimestamp}
    />
  );
};
