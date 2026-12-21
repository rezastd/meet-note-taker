import React, { useState } from "react";
import { ListChecks, Plus, X } from "lucide-react";
import type { ActionItem, MeetingDetail } from "../../types";
import { api } from "../../lib";

interface ActionsTabProps {
  meeting: MeetingDetail;
  onJumpToTimestamp: (seconds: number) => void;
  onItemsChanged?: () => void;
}

function todayIsoLocal(): string {
  const now = new Date();
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`;
}

function formatEvidence(ms: number): string {
  const totalSeconds = Math.floor(ms / 1000);
  const seconds = totalSeconds % 60;
  const minutes = Math.floor(totalSeconds / 60) % 60;
  const hours = Math.floor(totalSeconds / 3600);
  const pad = (n: number) => String(n).padStart(2, "0");
  return hours > 0
    ? `${hours}:${pad(minutes)}:${pad(seconds)}`
    : `${pad(minutes)}:${pad(seconds)}`;
}

function sortItems(items: ActionItem[]): ActionItem[] {
  return [...items].sort((a, b) => {
    const doneDiff = Number(a.status === "done") - Number(b.status === "done");
    if (doneDiff !== 0) return doneDiff;
    if (a.dueDate === null && b.dueDate !== null) return 1;
    if (a.dueDate !== null && b.dueDate === null) return -1;
    if (a.dueDate && b.dueDate && a.dueDate !== b.dueDate) {
      return a.dueDate < b.dueDate ? -1 : 1;
    }
    return a.createdAt < b.createdAt ? -1 : a.createdAt > b.createdAt ? 1 : 0;
  });
}

function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

const ROW_INPUT_STYLE: React.CSSProperties = {
  backgroundColor: "transparent",
  border: "none",
  outline: "none",
  color: "inherit",
  font: "inherit",
  minWidth: 0,
};

/**
 * Structured action items for the active meeting. Remounted per meeting by
 * the drawer (`key={meeting.id}`), so local state starts from the meeting's
 * loaded items and every mutation round-trips through the API.
 */
export const ActionsTab: React.FC<ActionsTabProps> = ({
  meeting,
  onJumpToTimestamp,
  onItemsChanged,
}) => {
  const [items, setItems] = useState<ActionItem[]>(() => sortItems(meeting.actionItems));
  const [newTitle, setNewTitle] = useState("");
  const [newOwner, setNewOwner] = useState("");
  const [newDue, setNewDue] = useState("");
  const [error, setError] = useState<string | null>(null);

  const today = todayIsoLocal();
  const openItems = items.filter((i) => i.status !== "done");
  const doneItems = items.filter((i) => i.status === "done");
  const ownersListId = `action-owners-${meeting.id}`;

  const replaceItem = (updated: ActionItem) => {
    setItems((current) =>
      sortItems(current.map((i) => (i.id === updated.id ? updated : i))),
    );
  };

  const notifyChanged = () => {
    onItemsChanged?.();
  };

  const toggleDone = async (item: ActionItem) => {
    const nextStatus = item.status === "done" ? "open" : "done";
    setError(null);
    setItems((current) =>
      sortItems(
        current.map((i) => (i.id === item.id ? { ...i, status: nextStatus } : i)),
      ),
    );
    try {
      const updated = await api.updateActionItem(item.id, { status: nextStatus });
      replaceItem(updated);
      notifyChanged();
    } catch (err) {
      setItems((current) =>
        sortItems(current.map((i) => (i.id === item.id ? item : i))),
      );
      setError(errorText(err));
    }
  };

  const saveField = async (
    item: ActionItem,
    patch: { title?: string; ownerName?: string | null; dueDate?: string | null },
  ) => {
    setError(null);
    try {
      const updated = await api.updateActionItem(item.id, patch);
      replaceItem(updated);
      notifyChanged();
    } catch (err) {
      setError(errorText(err));
    }
  };

  const removeItem = async (item: ActionItem) => {
    setError(null);
    setItems((current) => current.filter((i) => i.id !== item.id));
    try {
      await api.deleteActionItem(item.id);
      notifyChanged();
    } catch (err) {
      setItems((current) => sortItems([...current, item]));
      setError(errorText(err));
    }
  };

  const handleAdd = async () => {
    const title = newTitle.trim();
    if (!title) return;
    setError(null);
    try {
      const created = await api.addActionItem({
        meetingId: meeting.id,
        title,
        ownerName: newOwner.trim() ? newOwner.trim() : null,
        dueDate: newDue ? newDue : null,
      });
      setItems((current) => sortItems([...current, created]));
      setNewTitle("");
      setNewOwner("");
      setNewDue("");
      notifyChanged();
    } catch (err) {
      setError(errorText(err));
    }
  };

  const renderRow = (item: ActionItem) => {
    const overdue =
      item.status === "open" && item.dueDate !== null && item.dueDate < today;
    return (
      <li
        key={item.id}
        className="flex items-start gap-2 px-2.5 py-2 rounded-lg border"
        style={{
          borderColor: "var(--border-hairline)",
          backgroundColor: "var(--bg-surface)",
        }}
      >
        <input
          type="checkbox"
          checked={item.status === "done"}
          onChange={() => void toggleDone(item)}
          aria-label={item.status === "done" ? "Reopen action item" : "Mark action item done"}
          className="mt-0.5 shrink-0 cursor-pointer"
        />
        <div className="flex-1 min-w-0">
          <input
            key={`${item.id}-title-${item.title}`}
            type="text"
            defaultValue={item.title}
            aria-label="Action item title"
            onBlur={(e) => {
              const value = e.target.value.trim();
              if (value && value !== item.title) void saveField(item, { title: value });
            }}
            className="w-full text-[13px]"
            style={{
              ...ROW_INPUT_STYLE,
              textDecoration: item.status === "done" ? "line-through" : "none",
              color: item.status === "done" ? "var(--ink-muted)" : "var(--ink-primary)",
            }}
          />
          <div className="flex flex-wrap items-center gap-x-2 gap-y-0.5 mt-0.5">
            <input
              key={`${item.id}-owner-${item.ownerName ?? ""}`}
              type="text"
              defaultValue={item.ownerName ?? ""}
              placeholder="Owner"
              aria-label="Action item owner"
              list={ownersListId}
              onBlur={(e) => {
                const value = e.target.value.trim();
                if (value !== (item.ownerName ?? "")) {
                  void saveField(item, { ownerName: value ? value : null });
                }
              }}
              className="w-[104px] text-[12px]"
              style={{ ...ROW_INPUT_STYLE, color: "var(--ink-secondary)" }}
            />
            <input
              key={`${item.id}-due-${item.dueDate ?? ""}`}
              type="date"
              defaultValue={item.dueDate ?? ""}
              aria-label="Action item due date"
              onChange={(e) => {
                const value = e.target.value;
                if (value !== (item.dueDate ?? "")) {
                  void saveField(item, { dueDate: value ? value : null });
                }
              }}
              className="text-[12px] cursor-pointer"
              style={{
                ...ROW_INPUT_STYLE,
                color: overdue ? "var(--recording)" : "var(--ink-secondary)",
                fontWeight: overdue ? 600 : 400,
              }}
            />
            {item.evidenceStartMs !== null && (
              <button
                type="button"
                onClick={() => onJumpToTimestamp(item.evidenceStartMs! / 1000)}
                title="Jump to where this was agreed"
                className="folio-ts-chip font-mono-time cursor-pointer"
              >
                {formatEvidence(item.evidenceStartMs)}
              </button>
            )}
            {overdue && (
              <span className="text-[11px] font-medium" style={{ color: "var(--recording)" }}>
                overdue
              </span>
            )}
          </div>
        </div>
        <button
          type="button"
          onClick={() => void removeItem(item)}
          aria-label="Delete action item"
          title="Delete action item"
          className="p-0.5 rounded cursor-pointer shrink-0"
          style={{ color: "var(--ink-muted)" }}
        >
          <X className="w-3.5 h-3.5" />
        </button>
      </li>
    );
  };

  return (
    <div className="flex-1 flex flex-col min-h-0">
      <div className="flex-1 overflow-y-auto px-3.5 py-3 space-y-3">
        <div className="flex items-center gap-2">
          <ListChecks className="w-4 h-4 shrink-0" style={{ color: "var(--accent)" }} />
          <span className="text-[12.5px]" style={{ color: "var(--ink-secondary)" }}>
            {openItems.length} open
            {doneItems.length > 0 ? ` · ${doneItems.length} done` : ""}
          </span>
        </div>

        <div className="flex flex-wrap items-center gap-1.5">
          <input
            type="text"
            value={newTitle}
            placeholder="New action item"
            aria-label="New action item title"
            onChange={(e) => setNewTitle(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") void handleAdd();
            }}
            className="flex-1 min-w-[120px] px-2.5 py-1.5 rounded-lg border outline-none text-[13px]"
            style={{
              backgroundColor: "var(--bg-surface)",
              borderColor: "var(--border-hairline)",
              color: "var(--ink-primary)",
            }}
          />
          <input
            type="text"
            value={newOwner}
            placeholder="Owner"
            aria-label="New action item owner"
            list={ownersListId}
            onChange={(e) => setNewOwner(e.target.value)}
            className="w-[96px] px-2.5 py-1.5 rounded-lg border outline-none text-[13px]"
            style={{
              backgroundColor: "var(--bg-surface)",
              borderColor: "var(--border-hairline)",
              color: "var(--ink-primary)",
            }}
          />
          <input
            type="date"
            value={newDue}
            aria-label="New action item due date"
            onChange={(e) => setNewDue(e.target.value)}
            className="px-2 py-1.5 rounded-lg border outline-none text-[12.5px] cursor-pointer"
            style={{
              backgroundColor: "var(--bg-surface)",
              borderColor: "var(--border-hairline)",
              color: "var(--ink-secondary)",
            }}
          />
          <button
            type="button"
            onClick={() => void handleAdd()}
            disabled={!newTitle.trim()}
            aria-label="Add action item"
            className="p-1.5 rounded-lg cursor-pointer disabled:opacity-50"
            style={{ backgroundColor: "var(--accent)", color: "var(--accent-ink)" }}
          >
            <Plus className="w-4 h-4" />
          </button>
          <datalist id={ownersListId}>
            {meeting.speakers.map((s) => (
              <option key={s.id} value={s.displayName} />
            ))}
          </datalist>
        </div>

        {error && (
          <p className="text-[12.5px] m-0" style={{ color: "var(--recording)" }}>
            {error}
          </p>
        )}

        {items.length === 0 ? (
          <p className="text-[12.5px] leading-relaxed" style={{ color: "var(--ink-secondary)" }}>
            No action items yet. They are extracted automatically from the
            transcript after you enhance notes — or add one above.
          </p>
        ) : (
          <>
            <ul className="space-y-2">{openItems.map(renderRow)}</ul>
            {doneItems.length > 0 && (
              <>
                <div
                  className="text-[11px] font-medium uppercase tracking-wide pt-1"
                  style={{ color: "var(--ink-muted)" }}
                >
                  Done
                </div>
                <ul className="space-y-2">{doneItems.map(renderRow)}</ul>
              </>
            )}
          </>
        )}
      </div>
    </div>
  );
};
