import React, { useEffect, useState } from "react";
import { Check, Folder as FolderIcon, Globe, Pin, Plus, Tag, X } from "lucide-react";
import type { Folder, MeetingDetail, MeetingPatch } from "../../types";
import { AUDIO_LANGUAGES, SUMMARY_LANGUAGES } from "../../lib";

function formatDurationHuman(secs: number): string {
  if (!secs) return "0m";
  const m = Math.floor(secs / 60);
  const s = secs % 60;
  if (m >= 60) return `${Math.floor(m / 60)}h ${m % 60}m`;
  return m > 0 ? `${m}m ${s}s` : `${s}s`;
}

function normalizeTag(raw: string): string {
  return raw
    .trim()
    .replace(/^#+/, "")
    .replace(/\s+/g, " ")
    .toLowerCase()
    .slice(0, 32)
    .trim();
}

function TagInputPopover({
  tagDraft,
  suggestions,
  onChangeDraft,
  onAddTag,
  onClose,
}: {
  tagDraft: string;
  suggestions: string[];
  onChangeDraft: (val: string) => void;
  onAddTag: (raw: string) => void;
  onClose: () => void;
}) {
  return (
    <div className="inline-flex flex-wrap items-center gap-1.5">
      <div
        className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full border"
        style={{
          backgroundColor: "var(--bg-surface)",
          borderColor: "var(--accent)",
        }}
      >
        <Tag className="w-3 h-3 shrink-0" style={{ color: "var(--accent)" }} />
        <input
          type="text"
          autoFocus
          value={tagDraft}
          onChange={(e) => {
            const val = e.target.value;
            if (val.endsWith(",")) {
              onAddTag(val.slice(0, -1));
            } else {
              onChangeDraft(val);
            }
          }}
          onKeyDown={(e) => {
            if (e.key === "Enter") {
              e.preventDefault();
              onAddTag(tagDraft);
            } else if (e.key === "Escape") {
              onClose();
            }
          }}
          placeholder="Add tag..."
          className="w-28 bg-transparent border-none outline-none text-[12px]"
          style={{ color: "var(--ink-primary)" }}
        />
        <button
          type="button"
          onClick={() => {
            if (tagDraft.trim()) onAddTag(tagDraft);
            onClose();
          }}
          aria-label="Done adding tags"
          className="p-0.5 cursor-pointer"
          style={{ color: "var(--ink-muted)" }}
        >
          <Check className="w-3 h-3" />
        </button>
      </div>
      {suggestions.map((sug) => (
        <button
          key={sug}
          type="button"
          onClick={() => onAddTag(sug)}
          className="px-2 py-0.5 rounded-full border text-[11.5px] cursor-pointer transition-colors"
          style={{
            backgroundColor: "transparent",
            borderColor: "var(--border-hairline)",
            color: "var(--ink-secondary)",
          }}
        >
          + #{sug}
        </button>
      ))}
    </div>
  );
}

function WorkspaceTagEditor({
  meeting,
  allTags,
  onUpdateTags,
}: {
  meeting: MeetingDetail;
  allTags: string[];
  onUpdateTags: (tags: string[]) => void;
}) {
  const [isAddingTag, setIsAddingTag] = useState(false);
  const [tagDraft, setTagDraft] = useState("");

  useEffect(() => {
    setIsAddingTag(false);
    setTagDraft("");
  }, [meeting.id]);

  const handleAddTag = (raw: string) => {
    const clean = normalizeTag(raw);
    if (!clean) {
      setTagDraft("");
      return;
    }
    if (!meeting.tags.includes(clean)) {
      onUpdateTags([...meeting.tags, clean]);
    }
    setTagDraft("");
  };

  const normalizedDraft = normalizeTag(tagDraft);
  const tagSuggestions = allTags
    .filter(
      (t) =>
        !meeting.tags.includes(t) &&
        (!normalizedDraft || t.includes(normalizedDraft))
    )
    .slice(0, 6);

  return (
    <div className="flex flex-wrap items-center gap-1.5 text-[12px]">
      {meeting.tags.map((tag) => (
        <span
          key={tag}
          className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full border"
          style={{
            backgroundColor: "var(--bg-sidebar)",
            borderColor: "var(--border-hairline)",
            color: "var(--ink-primary)",
          }}
        >
          <span>#{tag}</span>
          <button
            type="button"
            onClick={() => onUpdateTags(meeting.tags.filter((t) => t !== tag))}
            aria-label={`Remove tag ${tag}`}
            className="p-0.5 rounded-full opacity-60 hover:opacity-100 cursor-pointer"
            style={{ color: "var(--ink-secondary)" }}
          >
            <X className="w-2.5 h-2.5" />
          </button>
        </span>
      ))}

      {isAddingTag ? (
        <TagInputPopover
          tagDraft={tagDraft}
          suggestions={tagSuggestions}
          onChangeDraft={setTagDraft}
          onAddTag={handleAddTag}
          onClose={() => {
            setIsAddingTag(false);
            setTagDraft("");
          }}
        />
      ) : (
        <button
          type="button"
          onClick={() => setIsAddingTag(true)}
          className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full border text-[11.5px] cursor-pointer transition-colors"
          style={{
            borderColor: "var(--border-hairline)",
            color: "var(--ink-muted)",
          }}
        >
          <Plus className="w-3 h-3" />
          Tag
        </button>
      )}
    </div>
  );
}

export const WorkspaceMetadata: React.FC<{
  meeting: MeetingDetail;
  allTags: string[];
  folders?: Folder[];
  onUpdateMeeting: (meetingId: string, patch: MeetingPatch) => Promise<void>;
  onTogglePin?: (meetingId: string, pinned: boolean) => Promise<void>;
}> = ({ meeting, allTags, folders = [], onUpdateMeeting, onTogglePin }) => {
  const createdLabel = new Date(meeting.createdAt).toLocaleDateString(undefined, {
    weekday: "short",
    month: "short",
    day: "numeric",
    year: "numeric",
  });

  return (
    <div
      className="pb-4 mb-6 border-b space-y-2.5"
      style={{
        color: "var(--ink-secondary)",
        borderColor: "var(--border-hairline)",
      }}
    >
      <div className="flex flex-wrap items-center gap-x-4 gap-y-1.5 text-[13px]">
        <span>{createdLabel}</span>
        <span>Duration {formatDurationHuman(meeting.durationSecs)}</span>

        {onTogglePin && (
          <button
            type="button"
            onClick={() => void onTogglePin(meeting.id, !meeting.isPinned)}
            aria-pressed={meeting.isPinned}
            aria-label={meeting.isPinned ? "Unpin meeting" : "Pin meeting"}
            title={meeting.isPinned ? "Unpin meeting" : "Pin meeting"}
            className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full border text-[12px] cursor-pointer transition-colors"
            style={{
              backgroundColor: meeting.isPinned ? "var(--accent-subtle)" : "transparent",
              borderColor: meeting.isPinned ? "var(--accent)" : "var(--border-hairline)",
              color: meeting.isPinned ? "var(--accent)" : "var(--ink-secondary)",
            }}
          >
            <Pin className="w-3 h-3 shrink-0" aria-hidden="true" />
            {meeting.isPinned ? "Pinned" : "Pin"}
          </button>
        )}

        <label className="inline-flex items-center gap-1.5 max-w-full">
          <FolderIcon className="w-3.5 h-3.5 shrink-0" aria-hidden="true" />
          <span className="sr-only">Meeting folder</span>
          <select
            aria-label="Meeting folder"
            value={meeting.folderId ?? ""}
            onChange={(e) =>
              void onUpdateMeeting(meeting.id, { folderId: e.target.value || null })
            }
            className="bg-transparent border-none outline-none cursor-pointer text-[13px] max-w-[160px] truncate"
            style={{ color: "var(--ink-secondary)" }}
            title="Folder / series"
          >
            <option value="">No folder</option>
            {folders.map((folder) => (
              <option key={folder.id} value={folder.id}>
                {folder.name}
              </option>
            ))}
          </select>
        </label>

        <label className="inline-flex items-center gap-1.5 max-w-full">
          <Globe className="w-3.5 h-3.5 shrink-0" />
          <span className="sr-only">Transcript language</span>
          <select
            value={meeting.language}
            onChange={(e) => void onUpdateMeeting(meeting.id, { language: e.target.value })}
            className="bg-transparent border-none outline-none cursor-pointer text-[13px] max-w-full"
            style={{ color: "var(--ink-secondary)" }}
            title="Spoken language"
          >
            {AUDIO_LANGUAGES.map((l) => (
              <option key={l.code} value={l.code}>
                Audio: {l.label}
              </option>
            ))}
          </select>
        </label>

        <label className="inline-flex items-center gap-1.5 max-w-full">
          <select
            value={meeting.summaryLanguage}
            onChange={(e) =>
              void onUpdateMeeting(meeting.id, { summaryLanguage: e.target.value })
            }
            className="bg-transparent border-none outline-none cursor-pointer text-[13px] max-w-full"
            style={{ color: "var(--ink-secondary)" }}
            title="Summary output language"
          >
            {SUMMARY_LANGUAGES.map((l) => (
              <option key={l.code} value={l.code}>
                Notes: {l.label}
              </option>
            ))}
          </select>
        </label>
      </div>

      <WorkspaceTagEditor
        meeting={meeting}
        allTags={allTags}
        onUpdateTags={(tags) => void onUpdateMeeting(meeting.id, { tags })}
      />
    </div>
  );
};
