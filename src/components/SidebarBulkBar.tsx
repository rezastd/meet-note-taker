import React, { useId, useState } from "react";
import { Download, FolderInput, Tag, Trash2, X } from "lucide-react";
import type { Folder } from "../types";

interface SidebarBulkBarProps {
  selectedCount: number;
  totalSelectableCount: number;
  folders: Folder[];
  onSelectAll: () => void;
  onClearSelection: () => void;
  onExitSelection: () => void;
  onMoveToFolder: (folderId: string | null) => Promise<void>;
  onAddTag: (tag: string) => Promise<void>;
  onExportBundle: (format: "markdown" | "html") => Promise<void>;
  onRequestDelete: () => void;
}

export const SidebarBulkBar: React.FC<SidebarBulkBarProps> = ({
  selectedCount,
  totalSelectableCount,
  folders,
  onSelectAll,
  onClearSelection,
  onExitSelection,
  onMoveToFolder,
  onAddTag,
  onExportBundle,
  onRequestDelete,
}) => {
  const [showTagForm, setShowTagForm] = useState(false);
  const [tagDraft, setTagDraft] = useState("");
  const [busy, setBusy] = useState(false);
  const folderSelectId = useId();
  const tagInputId = useId();

  const hasSelection = selectedCount > 0;
  const allSelected = totalSelectableCount > 0 && selectedCount >= totalSelectableCount;

  const runAction = async (fn: () => Promise<void>) => {
    if (busy) return;
    setBusy(true);
    try {
      await fn();
    } finally {
      setBusy(false);
    }
  };

  const handleTagSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    const trimmed = tagDraft.trim();
    if (!trimmed || !hasSelection || busy) return;
    await runAction(async () => {
      await onAddTag(trimmed);
      setTagDraft("");
      setShowTagForm(false);
    });
  };

  return (
    <div
      role="toolbar"
      aria-label="Bulk meeting actions"
      className="mx-2 mb-2 p-2 rounded-xl border space-y-2"
      style={{
        backgroundColor: "var(--bg-surface)",
        borderColor: "var(--border-hairline)",
      }}
    >
      <div className="flex items-center justify-between gap-1.5 text-[11.5px]">
        <span className="font-medium truncate" style={{ color: "var(--ink-primary)" }}>
          {selectedCount} selected
        </span>
        <div className="flex items-center gap-1.5 shrink-0">
          <button
            type="button"
            onClick={allSelected ? onClearSelection : onSelectAll}
            disabled={totalSelectableCount === 0}
            className="text-[11px] underline cursor-pointer disabled:opacity-40"
            style={{ color: "var(--accent)" }}
          >
            {allSelected ? "Clear" : "Select all"}
          </button>
          <button
            type="button"
            onClick={onExitSelection}
            aria-label="Exit selection mode"
            title="Exit selection mode"
            className="p-0.5 rounded cursor-pointer"
            style={{ color: "var(--ink-muted)" }}
          >
            <X className="w-3.5 h-3.5" aria-hidden="true" />
          </button>
        </div>
      </div>

      <div className="flex flex-wrap items-center gap-1">
        <label htmlFor={folderSelectId} className="sr-only">
          Move selected meetings to folder
        </label>
        <div
          className="inline-flex items-center gap-1 px-1.5 py-1 rounded-md border flex-1 min-w-[104px]"
          style={{
            backgroundColor: "var(--bg-canvas)",
            borderColor: "var(--border-hairline)",
            color: "var(--ink-secondary)",
          }}
        >
          <FolderInput className="w-3 h-3 shrink-0" aria-hidden="true" />
          <select
            id={folderSelectId}
            aria-label="Move selected meetings to folder"
            value=""
            disabled={!hasSelection || busy}
            onChange={(e) => {
              const val = e.target.value;
              if (!val) return;
              const target = val === "__none__" ? null : val;
              void runAction(() => onMoveToFolder(target));
            }}
            className="w-full min-w-0 bg-transparent border-none outline-none text-[11px] cursor-pointer disabled:opacity-45"
            style={{ color: "var(--ink-primary)" }}
          >
            <option value="">Move to...</option>
            <option value="__none__">No folder</option>
            {folders.map((folder) => (
              <option key={folder.id} value={folder.id}>
                {folder.name}
              </option>
            ))}
          </select>
        </div>

        <button
          type="button"
          onClick={() => setShowTagForm((v) => !v)}
          disabled={!hasSelection || busy}
          aria-label="Add tag to selected meetings"
          title="Add tag"
          className="inline-flex items-center gap-1 px-2 py-1 rounded-md border text-[11px] cursor-pointer disabled:opacity-45"
          style={{
            backgroundColor: "var(--bg-canvas)",
            borderColor: "var(--border-hairline)",
            color: "var(--ink-secondary)",
          }}
        >
          <Tag className="w-3 h-3" aria-hidden="true" />
          Tag
        </button>

        <button
          type="button"
          onClick={() => void runAction(() => onExportBundle("markdown"))}
          disabled={!hasSelection || busy}
          aria-label="Export selected meetings as Markdown zip"
          title="Export Markdown (.zip)"
          className="inline-flex items-center gap-1 px-2 py-1 rounded-md border text-[11px] cursor-pointer disabled:opacity-45"
          style={{
            backgroundColor: "var(--bg-canvas)",
            borderColor: "var(--border-hairline)",
            color: "var(--ink-secondary)",
          }}
        >
          <Download className="w-3 h-3" aria-hidden="true" />
          .zip
        </button>

        <button
          type="button"
          onClick={() => void runAction(() => onExportBundle("html"))}
          disabled={!hasSelection || busy}
          aria-label="Export selected meetings as HTML zip"
          title="Export Editorial HTML (.zip)"
          className="inline-flex items-center gap-1 px-2 py-1 rounded-md border text-[11px] cursor-pointer disabled:opacity-45"
          style={{
            backgroundColor: "var(--bg-canvas)",
            borderColor: "var(--border-hairline)",
            color: "var(--ink-secondary)",
          }}
        >
          <Download className="w-3 h-3" aria-hidden="true" />
          HTML
        </button>

        <button
          type="button"
          onClick={onRequestDelete}
          disabled={!hasSelection || busy}
          aria-label="Delete selected meetings"
          title="Delete selected meetings"
          className="inline-flex items-center justify-center p-1 rounded-md border cursor-pointer disabled:opacity-45"
          style={{
            backgroundColor: "var(--bg-canvas)",
            borderColor: "var(--border-hairline)",
            color: "var(--recording)",
          }}
        >
          <Trash2 className="w-3.5 h-3.5" aria-hidden="true" />
        </button>
      </div>

      {showTagForm && (
        <form onSubmit={(e) => void handleTagSubmit(e)} className="flex items-center gap-1">
          <label htmlFor={tagInputId} className="sr-only">
            Tag name for selected meetings
          </label>
          <input
            id={tagInputId}
            type="text"
            autoFocus
            maxLength={32}
            value={tagDraft}
            onChange={(e) => setTagDraft(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && (e.nativeEvent.isComposing || e.keyCode === 229)) {
                e.preventDefault();
              } else if (e.key === "Escape") {
                setShowTagForm(false);
                setTagDraft("");
              }
            }}
            placeholder="Tag name..."
            className="flex-1 min-w-0 px-2 py-1 rounded-md border text-[11.5px] outline-none"
            style={{
              backgroundColor: "var(--bg-canvas)",
              borderColor: "var(--border-hairline)",
              color: "var(--ink-primary)",
            }}
          />
          <button
            type="submit"
            disabled={!tagDraft.trim() || !hasSelection || busy}
            className="px-2 py-1 rounded-md text-[11px] font-medium cursor-pointer disabled:opacity-45"
            style={{
              backgroundColor: "var(--accent)",
              color: "var(--accent-ink)",
            }}
          >
            Add
          </button>
        </form>
      )}
    </div>
  );
};
