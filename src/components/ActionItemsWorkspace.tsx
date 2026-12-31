import React, { useCallback, useEffect, useMemo, useState } from "react";
import {
  Calendar,
  CheckCircle2,
  Circle,
  Clock,
  PanelLeftOpen,
  Plus,
  Search,
  Trash2,
  User,
} from "lucide-react";
import { api } from "../lib";
import type { ActionItemWithMeeting, MeetingSummary, ToastItem } from "../types";

type InboxFilter = "open" | "overdue" | "today" | "done" | "all";

interface ActionItemsWorkspaceProps {
  meetings: MeetingSummary[];
  isSidebarOpen: boolean;
  onOpenSidebar: () => void;
  onOpenMeeting: (meetingId: string) => void;
  onOpenCitation: (meetingId: string, startMs: number | null) => void;
  onActionItemsChanged: () => void;
  pushToast: (kind: ToastItem["kind"], message: string) => void;
}

function getTodayIso(): string {
  const now = new Date();
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`;
}

function formatTimestamp(ms: number): string {
  const totalSecs = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(totalSecs / 3600);
  const m = Math.floor((totalSecs % 3600) / 60);
  const s = totalSecs % 60;
  const pad = (n: number) => String(n).padStart(2, "0");
  return h > 0 ? `${h}:${pad(m)}:${pad(s)}` : `${pad(m)}:${pad(s)}`;
}

function ActionItemInboxRow({
  item,
  todayIso,
  onToggleStatus,
  onUpdate,
  onDelete,
  onOpenMeeting,
  onOpenCitation,
}: {
  item: ActionItemWithMeeting;
  todayIso: string;
  onToggleStatus: (item: ActionItemWithMeeting) => void;
  onUpdate: (
    id: string,
    patch: { title?: string; ownerName?: string | null; dueDate?: string | null }
  ) => void;
  onDelete: (id: string) => void;
  onOpenMeeting: (meetingId: string) => void;
  onOpenCitation: (meetingId: string, startMs: number | null) => void;
}) {
  const [titleDraft, setTitleDraft] = useState(item.title);
  const [ownerDraft, setOwnerDraft] = useState(item.ownerName ?? "");

  useEffect(() => {
    setTitleDraft(item.title);
  }, [item.title]);

  useEffect(() => {
    setOwnerDraft(item.ownerName ?? "");
  }, [item.ownerName]);

  const isDone = item.status === "done";
  const isOverdue = !isDone && item.dueDate !== null && item.dueDate < todayIso;
  const isDueToday = !isDone && item.dueDate === todayIso;

  const commitTitle = () => {
    const trimmed = titleDraft.trim();
    if (!trimmed) {
      setTitleDraft(item.title);
      return;
    }
    if (trimmed !== item.title) onUpdate(item.id, { title: trimmed });
  };

  const commitOwner = () => {
    const trimmed = ownerDraft.trim();
    const prev = item.ownerName ?? "";
    if (trimmed !== prev) onUpdate(item.id, { ownerName: trimmed || null });
  };

  return (
    <div
      className="group rounded-xl border px-4 py-3 transition-colors"
      style={{
        backgroundColor: "var(--bg-surface)",
        borderColor: isOverdue ? "var(--recording)" : "var(--border-hairline)",
      }}
    >
      <div className="flex items-start gap-3">
        <button
          type="button"
          onClick={() => onToggleStatus(item)}
          aria-label={isDone ? `Mark "${item.title}" open` : `Mark "${item.title}" done`}
          className="mt-0.5 shrink-0 cursor-pointer transition-opacity hover:opacity-80"
          style={{ color: isDone ? "var(--accent)" : "var(--ink-muted)" }}
        >
          {isDone ? <CheckCircle2 className="w-4.5 h-4.5" /> : <Circle className="w-4.5 h-4.5" />}
        </button>

        <div className="flex-1 min-w-0 space-y-2">
          <input
            type="text"
            value={titleDraft}
            onChange={(e) => setTitleDraft(e.target.value)}
            onBlur={commitTitle}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                e.currentTarget.blur();
              } else if (e.key === "Escape") {
                setTitleDraft(item.title);
                e.currentTarget.blur();
              }
            }}
            aria-label={`Edit task ${item.title}`}
            className={`w-full bg-transparent border-none outline-none text-[14px] font-medium p-0 ${
              isDone ? "line-through opacity-60" : ""
            }`}
            style={{ color: "var(--ink-primary)" }}
          />

          <div className="flex flex-wrap items-center gap-2 text-[12px]">
            <button
              type="button"
              onClick={() => onOpenMeeting(item.meetingId)}
              className="px-2 py-0.5 rounded-full border cursor-pointer transition-colors truncate max-w-[240px]"
              style={{
                backgroundColor: "var(--bg-canvas)",
                borderColor: "var(--border-hairline)",
                color: "var(--ink-secondary)",
              }}
              title={`Open meeting "${item.meetingTitle}"`}
            >
              {item.meetingTitle}
            </button>

            {item.evidenceStartMs != null && (
              <button
                type="button"
                onClick={() => onOpenCitation(item.meetingId, item.evidenceStartMs)}
                className="font-mono-time inline-flex items-center gap-1 px-1.5 py-0.5 rounded border cursor-pointer transition-colors"
                style={{
                  backgroundColor: "var(--accent-subtle)",
                  borderColor: "transparent",
                  color: "var(--accent)",
                }}
                title="Jump to transcript moment"
              >
                <Clock className="w-3 h-3" />[{formatTimestamp(item.evidenceStartMs)}]
              </button>
            )}

            <label
              className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full border"
              style={{
                backgroundColor: "var(--bg-canvas)",
                borderColor: "var(--border-hairline)",
                color: "var(--ink-secondary)",
              }}
            >
              <User className="w-3 h-3 shrink-0" style={{ color: "var(--ink-muted)" }} />
              <input
                type="text"
                value={ownerDraft}
                onChange={(e) => setOwnerDraft(e.target.value)}
                onBlur={commitOwner}
                onKeyDown={(e) => {
                  if (e.key === "Enter") e.currentTarget.blur();
                }}
                placeholder="Unassigned"
                aria-label="Owner"
                className="w-[96px] bg-transparent border-none outline-none text-[12px] p-0"
                style={{ color: "var(--ink-secondary)" }}
              />
            </label>

            <label
              className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full border"
              style={{
                backgroundColor: isOverdue
                  ? "rgba(196, 62, 53, 0.08)"
                  : isDueToday
                    ? "var(--warning-subtle)"
                    : "var(--bg-canvas)",
                borderColor: isOverdue
                  ? "var(--recording)"
                  : isDueToday
                    ? "var(--warning)"
                    : "var(--border-hairline)",
                color: isOverdue
                  ? "var(--recording)"
                  : isDueToday
                    ? "var(--warning)"
                    : "var(--ink-secondary)",
              }}
            >
              <Calendar className="w-3 h-3 shrink-0" />
              <input
                type="date"
                value={item.dueDate ?? ""}
                onChange={(e) => onUpdate(item.id, { dueDate: e.target.value || null })}
                aria-label="Due date"
                className="bg-transparent border-none outline-none text-[12px] p-0 cursor-pointer"
                style={{ color: "inherit" }}
              />
            </label>
          </div>
        </div>

        <button
          type="button"
          onClick={() => onDelete(item.id)}
          aria-label={`Delete "${item.title}"`}
          className="opacity-0 group-hover:opacity-100 focus:opacity-100 p-1.5 rounded-lg cursor-pointer transition-opacity shrink-0"
          style={{ color: "var(--ink-muted)" }}
        >
          <Trash2 className="w-3.5 h-3.5" />
        </button>
      </div>
    </div>
  );
}

export const ActionItemsWorkspace: React.FC<ActionItemsWorkspaceProps> = ({
  meetings,
  isSidebarOpen,
  onOpenSidebar,
  onOpenMeeting,
  onOpenCitation,
  onActionItemsChanged,
  pushToast,
}) => {
  const [items, setItems] = useState<ActionItemWithMeeting[]>([]);
  const [loading, setLoading] = useState(true);
  const [filter, setFilter] = useState<InboxFilter>("open");
  const [ownerFilter, setOwnerFilter] = useState<string>("all");
  const [meetingFilter, setMeetingFilter] = useState<string>("all");
  const [search, setSearch] = useState("");

  const [newTitle, setNewTitle] = useState("");
  const [newMeetingId, setNewMeetingId] = useState<string>(meetings[0]?.id ?? "");
  const [newOwner, setNewOwner] = useState("");
  const [newDueDate, setNewDueDate] = useState("");
  const [isAdding, setIsAdding] = useState(false);

  const todayIso = useMemo(() => getTodayIso(), []);

  useEffect(() => {
    if (!newMeetingId && meetings.length > 0) {
      setNewMeetingId(meetings[0].id);
    }
  }, [meetings, newMeetingId]);

  const loadInbox = useCallback(async () => {
    try {
      const list = await api.listActionItemsInbox();
      setItems(list.filter((item) => item.status !== "dropped"));
    } catch (e) {
      pushToast("error", String(e));
    } finally {
      setLoading(false);
    }
  }, [pushToast]);

  useEffect(() => {
    void loadInbox();
  }, [loadInbox]);

  const counts = useMemo(() => {
    let open = 0;
    let overdue = 0;
    let dueToday = 0;
    let done = 0;
    for (const item of items) {
      if (item.status === "done") {
        done += 1;
      } else {
        open += 1;
        if (item.dueDate && item.dueDate < todayIso) overdue += 1;
        else if (item.dueDate === todayIso) dueToday += 1;
      }
    }
    return { open, overdue, dueToday, done };
  }, [items, todayIso]);

  const ownerOptions = useMemo(() => {
    const set = new Set<string>();
    for (const item of items) {
      if (item.ownerName?.trim()) set.add(item.ownerName.trim());
    }
    return Array.from(set).sort((a, b) => a.localeCompare(b));
  }, [items]);

  const meetingOptions = useMemo(() => {
    const map = new Map<string, string>();
    for (const m of meetings) map.set(m.id, m.title);
    for (const item of items) {
      if (!map.has(item.meetingId)) map.set(item.meetingId, item.meetingTitle);
    }
    return Array.from(map.entries()).map(([id, title]) => ({ id, title }));
  }, [meetings, items]);

  const visibleItems = useMemo(() => {
    const needle = search.trim().toLowerCase();
    return items.filter((item) => {
      if (filter === "open" && item.status !== "open") return false;
      if (filter === "done" && item.status !== "done") return false;
      if (
        filter === "overdue" &&
        !(item.status === "open" && item.dueDate !== null && item.dueDate < todayIso)
      ) {
        return false;
      }
      if (filter === "today" && !(item.status === "open" && item.dueDate === todayIso)) {
        return false;
      }
      if (ownerFilter === "__unassigned__" && item.ownerName?.trim()) return false;
      if (
        ownerFilter !== "all" &&
        ownerFilter !== "__unassigned__" &&
        (item.ownerName?.trim() ?? "") !== ownerFilter
      ) {
        return false;
      }
      if (meetingFilter !== "all" && item.meetingId !== meetingFilter) return false;
      if (needle) {
        const hay = `${item.title} ${item.ownerName ?? ""} ${item.meetingTitle}`.toLowerCase();
        if (!hay.includes(needle)) return false;
      }
      return true;
    });
  }, [items, filter, ownerFilter, meetingFilter, search, todayIso]);

  const handleAdd = async (e: React.FormEvent) => {
    e.preventDefault();
    const trimmed = newTitle.trim();
    if (!trimmed || !newMeetingId) return;
    setIsAdding(true);
    try {
      await api.addActionItem({
        meetingId: newMeetingId,
        title: trimmed,
        ownerName: newOwner.trim() || null,
        dueDate: newDueDate || null,
      });
      setNewTitle("");
      setNewOwner("");
      setNewDueDate("");
      await loadInbox();
      onActionItemsChanged();
    } catch (err) {
      pushToast("error", String(err));
    } finally {
      setIsAdding(false);
    }
  };

  const handleToggleStatus = async (item: ActionItemWithMeeting) => {
    const nextStatus = item.status === "done" ? "open" : "done";
    try {
      await api.updateActionItem(item.id, { status: nextStatus });
      await loadInbox();
      onActionItemsChanged();
    } catch (err) {
      pushToast("error", String(err));
    }
  };

  const handleUpdate = async (
    id: string,
    patch: { title?: string; ownerName?: string | null; dueDate?: string | null }
  ) => {
    try {
      await api.updateActionItem(id, patch);
      await loadInbox();
      onActionItemsChanged();
    } catch (err) {
      pushToast("error", String(err));
    }
  };

  const handleDelete = async (id: string) => {
    try {
      await api.deleteActionItem(id);
      await loadInbox();
      onActionItemsChanged();
    } catch (err) {
      pushToast("error", String(err));
    }
  };

  const pills: Array<{ id: InboxFilter; label: string; count: number }> = [
    { id: "open", label: "Open", count: counts.open },
    { id: "overdue", label: "Overdue", count: counts.overdue },
    { id: "today", label: "Due today", count: counts.dueToday },
    { id: "done", label: "Done", count: counts.done },
    { id: "all", label: "All", count: items.length },
  ];

  return (
    <main className="flex-1 h-full flex flex-col min-w-0 overflow-hidden">
      <div
        className="px-5 py-3 border-b flex items-center gap-3 shrink-0"
        style={{
          backgroundColor: "var(--bg-canvas)",
          borderColor: "var(--border-hairline)",
        }}
      >
        {!isSidebarOpen && (
          <button
            type="button"
            onClick={onOpenSidebar}
            aria-label="Open sidebar"
            className="p-1.5 rounded-lg cursor-pointer"
            style={{ color: "var(--ink-secondary)" }}
          >
            <PanelLeftOpen className="w-4 h-4" />
          </button>
        )}
        <span className="text-[13px] font-medium" style={{ color: "var(--ink-secondary)" }}>
          Cross-Meeting Tasks
        </span>
      </div>

      <div className="flex-1 overflow-y-auto px-5 sm:px-8 py-6 pb-28">
        <div className="max-w-[820px] mx-auto space-y-6">
          <header className="flex flex-wrap items-end justify-between gap-4">
            <div>
              <h1
                className="font-serif-display text-[32px] font-medium tracking-tight leading-tight m-0"
                style={{ color: "var(--ink-primary)" }}
              >
                Action Items
              </h1>
              <p className="text-[13.5px] m-0 mt-1" style={{ color: "var(--ink-secondary)" }}>
                {counts.open} open
                {counts.overdue > 0 ? ` · ${counts.overdue} overdue` : ""}
                {counts.dueToday > 0 ? ` · ${counts.dueToday} due today` : ""}
                {` · ${counts.done} completed`}
              </p>
            </div>
          </header>

          <form
            onSubmit={(e) => void handleAdd(e)}
            className="p-3.5 rounded-xl border space-y-2.5"
            style={{
              backgroundColor: "var(--bg-sidebar)",
              borderColor: "var(--border-hairline)",
            }}
          >
            <div className="flex flex-wrap gap-2">
              <input
                type="text"
                value={newTitle}
                onChange={(e) => setNewTitle(e.target.value)}
                placeholder={
                  meetings.length === 0
                    ? "Create a meeting first to attach action items"
                    : "Add a follow-up task..."
                }
                disabled={meetings.length === 0 || isAdding}
                className="flex-1 min-w-[200px] px-3 py-1.5 rounded-lg border text-[13.5px] outline-none"
                style={{
                  backgroundColor: "var(--bg-surface)",
                  borderColor: "var(--border-hairline)",
                  color: "var(--ink-primary)",
                }}
              />
              <button
                type="submit"
                disabled={meetings.length === 0 || !newTitle.trim() || !newMeetingId || isAdding}
                className="inline-flex items-center gap-1.5 px-3.5 py-1.5 rounded-lg text-[13px] font-medium cursor-pointer disabled:opacity-50 disabled:cursor-not-allowed shrink-0"
                style={{
                  backgroundColor: "var(--accent)",
                  color: "var(--accent-ink)",
                }}
              >
                <Plus className="w-3.5 h-3.5" />
                Add task
              </button>
            </div>

            {meetings.length > 0 && (
              <div className="flex flex-wrap gap-2 text-[12.5px]">
                <select
                  value={newMeetingId}
                  onChange={(e) => setNewMeetingId(e.target.value)}
                  aria-label="Meeting for new task"
                  className="px-2.5 py-1 rounded-lg border outline-none max-w-[240px]"
                  style={{
                    backgroundColor: "var(--bg-surface)",
                    borderColor: "var(--border-hairline)",
                    color: "var(--ink-secondary)",
                  }}
                >
                  {meetings.map((m) => (
                    <option key={m.id} value={m.id}>
                      {m.title}
                    </option>
                  ))}
                </select>
                <input
                  type="text"
                  value={newOwner}
                  onChange={(e) => setNewOwner(e.target.value)}
                  placeholder="Owner (optional)"
                  aria-label="Owner for new task"
                  className="px-2.5 py-1 rounded-lg border outline-none w-[150px]"
                  style={{
                    backgroundColor: "var(--bg-surface)",
                    borderColor: "var(--border-hairline)",
                    color: "var(--ink-secondary)",
                  }}
                />
                <input
                  type="date"
                  value={newDueDate}
                  onChange={(e) => setNewDueDate(e.target.value)}
                  aria-label="Due date for new task"
                  className="px-2.5 py-1 rounded-lg border outline-none"
                  style={{
                    backgroundColor: "var(--bg-surface)",
                    borderColor: "var(--border-hairline)",
                    color: "var(--ink-secondary)",
                  }}
                />
              </div>
            )}
          </form>

          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="flex flex-wrap items-center gap-1.5">
              {pills.map((pill) => {
                const active = filter === pill.id;
                return (
                  <button
                    key={pill.id}
                    type="button"
                    onClick={() => setFilter(pill.id)}
                    className="px-2.5 py-1 rounded-full text-[12.5px] font-medium border cursor-pointer transition-colors"
                    style={{
                      backgroundColor: active ? "var(--bg-active)" : "transparent",
                      borderColor: active ? "var(--accent)" : "var(--border-hairline)",
                      color: active ? "var(--accent)" : "var(--ink-secondary)",
                    }}
                  >
                    {pill.label}{" "}
                    <span className="font-mono-time text-[11px] opacity-80">{pill.count}</span>
                  </button>
                );
              })}
            </div>

            <div className="flex flex-wrap items-center gap-2">
              <div
                className="flex items-center gap-1.5 px-2.5 py-1 rounded-lg border"
                style={{
                  backgroundColor: "var(--bg-surface)",
                  borderColor: "var(--border-hairline)",
                }}
              >
                <Search className="w-3.5 h-3.5" style={{ color: "var(--ink-muted)" }} />
                <input
                  type="search"
                  value={search}
                  onChange={(e) => setSearch(e.target.value)}
                  placeholder="Filter tasks..."
                  className="w-[140px] bg-transparent border-none outline-none text-[12.5px]"
                />
              </div>

              <select
                value={ownerFilter}
                onChange={(e) => setOwnerFilter(e.target.value)}
                aria-label="Filter by owner"
                className="px-2.5 py-1 rounded-lg border text-[12.5px] outline-none"
                style={{
                  backgroundColor: "var(--bg-surface)",
                  borderColor: "var(--border-hairline)",
                  color: "var(--ink-secondary)",
                }}
              >
                <option value="all">All owners</option>
                <option value="__unassigned__">Unassigned</option>
                {ownerOptions.map((owner) => (
                  <option key={owner} value={owner}>
                    {owner}
                  </option>
                ))}
              </select>

              <select
                value={meetingFilter}
                onChange={(e) => setMeetingFilter(e.target.value)}
                aria-label="Filter by meeting"
                className="px-2.5 py-1 rounded-lg border text-[12.5px] outline-none max-w-[180px]"
                style={{
                  backgroundColor: "var(--bg-surface)",
                  borderColor: "var(--border-hairline)",
                  color: "var(--ink-secondary)",
                }}
              >
                <option value="all">All meetings</option>
                {meetingOptions.map((m) => (
                  <option key={m.id} value={m.id}>
                    {m.title}
                  </option>
                ))}
              </select>
            </div>
          </div>

          {loading ? (
            <div className="py-12 text-center text-[13.5px]" style={{ color: "var(--ink-muted)" }}>
              Loading action items...
            </div>
          ) : visibleItems.length === 0 ? (
            <div
              className="py-12 rounded-xl border border-dashed text-center text-[13.5px]"
              style={{
                borderColor: "var(--border-hairline)",
                color: "var(--ink-muted)",
              }}
            >
              No action items match the current view.
            </div>
          ) : (
            <div className="space-y-2">
              {visibleItems.map((item) => (
                <ActionItemInboxRow
                  key={item.id}
                  item={item}
                  todayIso={todayIso}
                  onToggleStatus={(it) => void handleToggleStatus(it)}
                  onUpdate={(id, patch) => void handleUpdate(id, patch)}
                  onDelete={(id) => void handleDelete(id)}
                  onOpenMeeting={onOpenMeeting}
                  onOpenCitation={onOpenCitation}
                />
              ))}
            </div>
          )}
        </div>
      </div>
    </main>
  );
};
