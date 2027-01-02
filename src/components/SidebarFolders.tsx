import React, { useId, useState } from "react";
import { Check, Download, Edit2, Folder as FolderIcon, Plus, Trash2, X } from "lucide-react";
import type { Folder, MeetingSummary, Template } from "../types";

const FOLDER_COLORS = ["#1F5E4B", "#3B6E8C", "#8C5E3B", "#6D4C7D", "#4E7A51", "#915362"];

interface SidebarFoldersProps {
  folders: Folder[];
  meetings: MeetingSummary[];
  templates?: Template[];
  selectedFolderId: string | null;
  onSelectFolder: (folderId: string | null) => void;
  onUpsertFolder?: (params: {
    id?: string | null;
    name: string;
    color?: string;
    defaultTemplateId?: string | null;
  }) => Promise<void>;
  onDeleteFolder?: (id: string) => Promise<void>;
  onExportFolder?: (folderId: string) => void;
}

function FolderInlineForm({
  initialName = "",
  initialColor = FOLDER_COLORS[0],
  initialDefaultTemplateId = "",
  templates = [],
  submitLabel,
  onSubmit,
  onCancel,
}: {
  initialName?: string;
  initialColor?: string;
  initialDefaultTemplateId?: string;
  templates?: Template[];
  submitLabel: string;
  onSubmit: (name: string, color: string, defaultTemplateId: string | null) => Promise<void>;
  onCancel: () => void;
}) {
  const [name, setName] = useState(initialName);
  const [color, setColor] = useState(initialColor);
  const [defaultTemplateId, setDefaultTemplateId] = useState(initialDefaultTemplateId);
  const [busy, setBusy] = useState(false);
  const inputId = useId();
  const tplSelectId = useId();

  const handleSave = async (e: React.FormEvent) => {
    e.preventDefault();
    const trimmed = name.trim();
    if (!trimmed || busy) return;
    setBusy(true);
    try {
      await onSubmit(trimmed, color, defaultTemplateId || null);
    } finally {
      setBusy(false);
    }
  };

  return (
    <form
      onSubmit={(e) => void handleSave(e)}
      className="px-2 py-2 rounded-lg border space-y-2"
      style={{
        backgroundColor: "var(--bg-canvas)",
        borderColor: "var(--border-hairline)",
      }}
    >
      <label htmlFor={inputId} className="sr-only">
        Folder name
      </label>
      <input
        id={inputId}
        name="folderName"
        type="text"
        autoFocus
        maxLength={64}
        value={name}
        onChange={(e) => setName(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter" && (e.nativeEvent.isComposing || e.keyCode === 229)) {
            e.preventDefault();
          } else if (e.key === "Escape") {
            onCancel();
          }
        }}
        placeholder="Folder name..."
        className="w-full px-2 py-1 rounded-md border text-[12.5px] outline-none"
        style={{
          backgroundColor: "var(--bg-surface)",
          borderColor: "var(--border-hairline)",
          color: "var(--ink-primary)",
        }}
      />
      {templates.length > 0 && (
        <div className="space-y-0.5">
          <label
            htmlFor={tplSelectId}
            className="block text-[11px]"
            style={{ color: "var(--ink-muted)" }}
          >
            Default template
          </label>
          <select
            id={tplSelectId}
            value={defaultTemplateId}
            onChange={(e) => setDefaultTemplateId(e.target.value)}
            className="w-full px-1.5 py-1 rounded-md border text-[11.5px] outline-none"
            style={{
              backgroundColor: "var(--bg-surface)",
              borderColor: "var(--border-hairline)",
              color: "var(--ink-primary)",
            }}
          >
            <option value="">App default</option>
            {templates.map((t) => (
              <option key={t.id} value={t.id}>
                {t.name}
              </option>
            ))}
          </select>
        </div>
      )}
      <div className="flex items-center justify-between gap-1">
        <div className="flex items-center gap-1" role="group" aria-label="Folder color">
          {FOLDER_COLORS.map((swatch) => {
            const active = swatch === color;
            return (
              <button
                key={swatch}
                type="button"
                aria-label={`Color ${swatch}`}
                aria-pressed={active}
                onClick={() => setColor(swatch)}
                className="w-4 h-4 rounded-full cursor-pointer transition-transform"
                style={{
                  backgroundColor: swatch,
                  outline: active ? "2px solid var(--ink-primary)" : "none",
                  outlineOffset: "1px",
                }}
              />
            );
          })}
        </div>
        <div className="flex items-center gap-1">
          <button
            type="button"
            onClick={onCancel}
            aria-label="Cancel folder"
            className="p-1 rounded-md cursor-pointer"
            style={{ color: "var(--ink-muted)" }}
          >
            <X className="w-3.5 h-3.5" aria-hidden="true" />
          </button>
          <button
            type="submit"
            disabled={busy || !name.trim()}
            aria-label={submitLabel}
            className="p-1 rounded-md cursor-pointer disabled:opacity-45"
            style={{
              backgroundColor: "var(--accent)",
              color: "var(--accent-ink)",
            }}
          >
            <Check className="w-3.5 h-3.5" aria-hidden="true" />
          </button>
        </div>
      </div>
    </form>
  );
}

export const SidebarFolders: React.FC<SidebarFoldersProps> = ({
  folders,
  meetings,
  templates = [],
  selectedFolderId,
  onSelectFolder,
  onUpsertFolder,
  onDeleteFolder,
  onExportFolder,
}) => {
  const [isCreating, setIsCreating] = useState(false);
  const [editingFolderId, setEditingFolderId] = useState<string | null>(null);

  const unfiledCount = meetings.filter((m) => !m.folderId).length;
  const totalCount = folders.reduce((sum, f) => sum + f.meetingCount, 0) + unfiledCount;
  const displayTotal = Math.max(meetings.length, totalCount);

  return (
    <div className="px-2 pb-2 space-y-1">
      <div className="px-1 flex items-center justify-between">
        <span
          className="text-[11px] font-medium uppercase tracking-wider"
          style={{ color: "var(--ink-muted)" }}
        >
          Folders
        </span>
        {onUpsertFolder && (
          <button
            type="button"
            aria-label="New folder"
            title="New folder"
            onClick={() => {
              setEditingFolderId(null);
              setIsCreating((v) => !v);
            }}
            className="p-0.5 rounded cursor-pointer opacity-75 hover:opacity-100"
            style={{ color: "var(--ink-secondary)" }}
          >
            <Plus className="w-3.5 h-3.5" aria-hidden="true" />
          </button>
        )}
      </div>

      {isCreating && onUpsertFolder && (
        <FolderInlineForm
          templates={templates}
          submitLabel="Create folder"
          onSubmit={async (name, color, defaultTemplateId) => {
            await onUpsertFolder({ name, color, defaultTemplateId });
            setIsCreating(false);
          }}
          onCancel={() => setIsCreating(false)}
        />
      )}

      <div className="space-y-0.5">
        <button
          type="button"
          onClick={() => onSelectFolder(null)}
          aria-pressed={selectedFolderId === null}
          className="w-full flex items-center justify-between gap-2 px-2 py-1 rounded-lg text-[12.5px] cursor-pointer transition-colors"
          style={{
            backgroundColor: selectedFolderId === null ? "var(--bg-active)" : "transparent",
            color: selectedFolderId === null ? "var(--accent)" : "var(--ink-secondary)",
          }}
        >
          <span className="inline-flex items-center gap-1.5 min-w-0">
            <FolderIcon className="w-3.5 h-3.5 shrink-0" aria-hidden="true" />
            <span className="truncate font-medium">All meetings</span>
          </span>
          <span className="font-mono-time text-[11px] shrink-0" style={{ color: "var(--ink-muted)" }}>
            {displayTotal}
          </span>
        </button>

        {folders.map((folder) => {
          if (editingFolderId === folder.id && onUpsertFolder) {
            return (
              <FolderInlineForm
                key={folder.id}
                initialName={folder.name}
                initialColor={folder.color}
                initialDefaultTemplateId={folder.defaultTemplateId ?? ""}
                templates={templates}
                submitLabel="Save folder"
                onSubmit={async (name, color, defaultTemplateId) => {
                  await onUpsertFolder({ id: folder.id, name, color, defaultTemplateId });
                  setEditingFolderId(null);
                }}
                onCancel={() => setEditingFolderId(null)}
              />
            );
          }

          const active = selectedFolderId === folder.id;
          return (
            <div
              key={folder.id}
              className="group flex items-center justify-between gap-1 px-2 py-1 rounded-lg transition-colors"
              style={{
                backgroundColor: active ? "var(--bg-active)" : "transparent",
              }}
            >
              <button
                type="button"
                onClick={() => onSelectFolder(active ? null : folder.id)}
                aria-pressed={active}
                className="flex-1 min-w-0 flex items-center gap-1.5 text-left text-[12.5px] cursor-pointer"
                style={{
                  color: active ? "var(--accent)" : "var(--ink-primary)",
                }}
              >
                <span
                  className="w-2 h-2 rounded-full shrink-0"
                  style={{ backgroundColor: folder.color }}
                  aria-hidden="true"
                />
                <span className="truncate">{folder.name}</span>
              </button>
              <div className="flex items-center gap-0.5 shrink-0">
                {onExportFolder && folder.meetingCount > 0 && (
                  <button
                    type="button"
                    aria-label={`Export folder ${folder.name}`}
                    title="Export folder as Markdown (.zip)"
                    onClick={() => onExportFolder(folder.id)}
                    className="opacity-0 group-hover:opacity-100 focus:opacity-100 p-0.5 rounded cursor-pointer"
                    style={{ color: "var(--ink-muted)" }}
                  >
                    <Download className="w-3 h-3" aria-hidden="true" />
                  </button>
                )}
                {onUpsertFolder && (
                  <button
                    type="button"
                    aria-label={`Rename folder ${folder.name}`}
                    title="Rename folder"
                    onClick={() => {
                      setIsCreating(false);
                      setEditingFolderId(folder.id);
                    }}
                    className="opacity-0 group-hover:opacity-100 focus:opacity-100 p-0.5 rounded cursor-pointer"
                    style={{ color: "var(--ink-muted)" }}
                  >
                    <Edit2 className="w-3 h-3" aria-hidden="true" />
                  </button>
                )}
                {onDeleteFolder && (
                  <button
                    type="button"
                    aria-label={`Delete folder ${folder.name}`}
                    title="Delete folder"
                    onClick={() => void onDeleteFolder(folder.id)}
                    className="opacity-0 group-hover:opacity-100 focus:opacity-100 p-0.5 rounded cursor-pointer"
                    style={{ color: "var(--ink-muted)" }}
                  >
                    <Trash2 className="w-3 h-3" aria-hidden="true" />
                  </button>
                )}
                <span
                  className="font-mono-time text-[11px] min-w-[1ch] text-right pl-0.5"
                  style={{ color: "var(--ink-muted)" }}
                >
                  {folder.meetingCount}
                </span>
              </div>
            </div>
          );
        })}

        {folders.length > 0 && (
          <button
            type="button"
            onClick={() =>
              onSelectFolder(selectedFolderId === "__unfiled__" ? null : "__unfiled__")
            }
            aria-pressed={selectedFolderId === "__unfiled__"}
            className="w-full flex items-center justify-between gap-2 px-2 py-1 rounded-lg text-[12.5px] cursor-pointer transition-colors"
            style={{
              backgroundColor:
                selectedFolderId === "__unfiled__" ? "var(--bg-active)" : "transparent",
              color:
                selectedFolderId === "__unfiled__" ? "var(--accent)" : "var(--ink-secondary)",
            }}
          >
            <span className="truncate pl-3.5">Unfiled</span>
            <span
              className="font-mono-time text-[11px] shrink-0"
              style={{ color: "var(--ink-muted)" }}
            >
              {unfiledCount}
            </span>
          </button>
        )}
      </div>
    </div>
  );
};
