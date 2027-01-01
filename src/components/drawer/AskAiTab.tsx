import React, { useEffect, useId, useRef, useState } from "react";
import { Filter, RotateCcw, Send, Sparkles, Square, Trash2, X } from "lucide-react";
import type { Folder, LibraryCitation, LibraryFilter, LibraryQaMessage, QaMessage } from "../../types";
import { MarkdownWithTimestamps } from "../MarkdownWithTimestamps";

const SUGGESTED_PROMPTS = [
  "List all action items and who owns each",
  "What key decisions were made?",
  "Draft a short follow-up email summarizing next steps",
];

const LIBRARY_SUGGESTED_PROMPTS = [
  "What did we decide about pricing?",
  "Summarize open action items across my meetings",
  "When is the launch date mentioned?",
];

function formatMs(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000));
  return `${Math.floor(total / 60)}:${String(total % 60).padStart(2, "0")}`;
}

function AskAiEmptyState({
  onAsk,
  library = false,
}: {
  onAsk: (prompt: string) => void;
  library?: boolean;
}) {
  const prompts = library ? LIBRARY_SUGGESTED_PROMPTS : SUGGESTED_PROMPTS;
  return (
    <div className="space-y-3 py-4">
      <div className="flex items-center gap-2 text-[13px] font-medium">
        <Sparkles className="w-4 h-4" style={{ color: "var(--accent)" }} />
        {library ? "Ask across all your meetings" : "Ask anything about this meeting"}
      </div>
      <p className="text-[12.5px] m-0" style={{ color: "var(--ink-secondary)" }}>
        {library
          ? "Answers are grounded in retrieved excerpts from your whole library, with citations."
          : "Questions are grounded strictly in this meeting's notes and transcript."}
      </p>
      <div className="space-y-1.5 pt-1">
        {prompts.map((prompt) => (
          <button
            key={prompt}
            type="button"
            onClick={() => onAsk(prompt)}
            className="w-full text-left text-[12.5px] px-3 py-2 rounded-lg border cursor-pointer transition-colors"
            style={{
              backgroundColor: "var(--bg-canvas)",
              borderColor: "var(--border-hairline)",
              color: "var(--ink-primary)",
            }}
          >
            {prompt}
          </button>
        ))}
      </div>
    </div>
  );
}

function AskAiMessageBubble({
  msg,
  onJumpToTimestamp,
  onOpenCitation,
}: {
  msg: QaMessage | LibraryQaMessage;
  onJumpToTimestamp: (seconds: number) => void;
  onOpenCitation?: (meetingId: string, startMs: number | null) => void;
}) {
  const isUser = msg.role === "user";
  const citations: LibraryCitation[] =
    "citations" in msg ? msg.citations : [];
  return (
    <div
      className={`rounded-xl px-3 py-2.5 text-[13.5px] min-w-0 break-words ${
        isUser ? "ml-6" : "mr-2 border"
      }`}
      style={{
        backgroundColor: isUser ? "var(--bg-active)" : "var(--bg-canvas)",
        borderColor: "var(--border-hairline)",
      }}
    >
      {isUser ? (
        <span>{msg.content}</span>
      ) : (
        <>
          <MarkdownWithTimestamps
            content={msg.content}
            onTimestampClick={onJumpToTimestamp}
            className="folio-markdown text-[13.5px]"
          />
          {citations.length > 0 && onOpenCitation && (
            <div className="flex flex-wrap gap-1.5 pt-2">
              {citations.map((c, i) => (
                <button
                  key={`${c.meetingId}-${c.startMs ?? "n"}-${i}`}
                  type="button"
                  onClick={() => onOpenCitation(c.meetingId, c.startMs)}
                  className="text-[11px] px-2 py-0.5 rounded-full border cursor-pointer transition-colors"
                  style={{
                    backgroundColor: "var(--bg-surface)",
                    borderColor: "var(--border-strong)",
                    color: "var(--accent)",
                  }}
                  title={`Open “${c.meetingTitle}”`}
                >
                  {c.meetingTitle}
                  {c.startMs != null ? ` · ${formatMs(c.startMs)}` : ""}
                </button>
              ))}
            </div>
          )}
        </>
      )}
    </div>
  );
}

function AskAiErrorCard({
  message,
  onRetry,
  onDismiss,
}: {
  message: string;
  onRetry: () => void;
  onDismiss: () => void;
}) {
  return (
    <div
      className="rounded-xl px-3 py-2.5 text-[12.5px] mr-2 border space-y-2"
      style={{
        backgroundColor: "var(--recording-subtle)",
        borderColor: "var(--recording)",
        color: "var(--ink-primary)",
      }}
    >
      <div className="flex items-start justify-between gap-2">
        <span style={{ color: "var(--recording)" }}>{message}</span>
        <button
          type="button"
          onClick={onDismiss}
          className="p-0.5 cursor-pointer shrink-0"
          style={{ color: "var(--ink-muted)" }}
        >
          <X className="w-3.5 h-3.5" />
        </button>
      </div>
      <button
        type="button"
        onClick={onRetry}
        className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-md border text-[12px] font-medium cursor-pointer"
        style={{
          backgroundColor: "var(--bg-surface)",
          borderColor: "var(--border-strong)",
          color: "var(--ink-primary)",
        }}
      >
        <RotateCcw className="w-3 h-3" />
        Retry question
      </button>
    </div>
  );
}

function AskAiComposer({
  question,
  canClear,
  isAskingAi,
  placeholder,
  onChangeQuestion,
  onSubmit,
  onClearQa,
  onCancelAskAi,
}: {
  question: string;
  canClear: boolean;
  isAskingAi: boolean;
  placeholder: string;
  onChangeQuestion: (val: string) => void;
  onSubmit: (e: React.FormEvent) => void;
  onClearQa: () => void;
  onCancelAskAi: () => void;
}) {
  return (
    <form
      onSubmit={onSubmit}
      className="p-3 border-t flex items-center gap-2 pb-20"
      style={{ borderColor: "var(--border-hairline)" }}
    >
      {canClear && (
        <button
          type="button"
          onClick={onClearQa}
          title="Clear conversation"
          className="p-2 rounded-lg cursor-pointer shrink-0"
          style={{ color: "var(--ink-muted)" }}
        >
          <Trash2 className="w-4 h-4" />
        </button>
      )}
      <input
        type="text"
        value={question}
        onChange={(e) => onChangeQuestion(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter" && (e.nativeEvent.isComposing || e.keyCode === 229)) {
            e.preventDefault();
          }
        }}
        placeholder={placeholder}
        disabled={isAskingAi}
        aria-label={placeholder}
        className="flex-1 min-w-0 px-3 py-2 rounded-lg border text-[13px] outline-none"
        style={{
          backgroundColor: "var(--bg-canvas)",
          borderColor: "var(--border-hairline)",
        }}
      />
      {isAskingAi ? (
        <button
          type="button"
          onClick={onCancelAskAi}
          title="Stop generating"
          className="p-2 rounded-lg border cursor-pointer shrink-0"
          style={{
            backgroundColor: "var(--recording-subtle)",
            borderColor: "var(--recording)",
            color: "var(--recording)",
          }}
        >
          <Square className="w-4 h-4 fill-current" />
        </button>
      ) : (
        <button
          type="submit"
          disabled={!question.trim()}
          className="p-2 rounded-lg cursor-pointer shrink-0 disabled:opacity-45"
          style={{
            backgroundColor: "var(--accent)",
            color: "var(--accent-ink)",
          }}
        >
          <Send className="w-4 h-4" />
        </button>
      )}
    </form>
  );
}

interface AskAiTabProps {
  qaMessages: QaMessage[];
  qaStreamingText: string;
  isAskingAi: boolean;
  qaError: { question: string; message: string } | null;
  onAskAi: (question: string) => Promise<void>;
  onCancelAskAi: () => void;
  onClearQa: () => Promise<void>;
  onRetryAskAi: () => void;
  onDismissQaError: () => void;
  onJumpToTimestamp: (seconds: number) => void;
  // Optional cross-meeting ("All meetings") mode; toggle hidden when absent.
  folders?: Folder[];
  allTags?: string[];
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
}

function normalizeLibraryFilter(draft: LibraryFilter): LibraryFilter | undefined {
  const out: LibraryFilter = {};
  if (draft.folderId?.trim()) out.folderId = draft.folderId.trim();
  if (draft.tag?.trim()) out.tag = draft.tag.trim();
  if (draft.fromDate?.trim()) out.fromDate = draft.fromDate.trim();
  if (draft.toDate?.trim()) out.toDate = draft.toDate.trim();
  return Object.keys(out).length > 0 ? out : undefined;
}

function LibraryScopeFilters({
  folders,
  allTags,
  value,
  onChange,
}: {
  folders: Folder[];
  allTags: string[];
  value: LibraryFilter;
  onChange: (next: LibraryFilter) => void;
}) {
  const [open, setOpen] = useState(false);
  const folderId = useId();
  const tagId = useId();
  const fromId = useId();
  const toId = useId();
  const panelId = useId();

  const activeCount = [value.folderId, value.tag, value.fromDate, value.toDate].filter(
    (v) => Boolean(v?.trim())
  ).length;

  return (
    <search role="search" aria-label="Scope library AI" className="px-3.5 pt-2 space-y-2">
      <div className="flex items-center gap-2">
        <button
          type="button"
          onClick={() => setOpen((v) => !v)}
          aria-expanded={open}
          aria-controls={panelId}
          className="inline-flex items-center gap-1.5 text-[11.5px] font-medium px-2 py-1 rounded-md border cursor-pointer"
          style={{
            backgroundColor: activeCount > 0 ? "var(--accent-subtle)" : "var(--bg-canvas)",
            borderColor: activeCount > 0 ? "var(--accent)" : "var(--border-hairline)",
            color: activeCount > 0 ? "var(--accent)" : "var(--ink-secondary)",
          }}
        >
          <Filter className="w-3 h-3" aria-hidden="true" />
          Filters{activeCount > 0 ? ` (${activeCount})` : ""}
        </button>
        {activeCount > 0 && (
          <button
            type="button"
            onClick={() => onChange({})}
            className="text-[11.5px] underline cursor-pointer"
            style={{ color: "var(--accent)" }}
          >
            Clear
          </button>
        )}
      </div>

      {open && (
        <div
          id={panelId}
          className="p-2.5 rounded-lg border grid grid-cols-2 gap-2 text-[11.5px]"
          style={{
            backgroundColor: "var(--bg-canvas)",
            borderColor: "var(--border-hairline)",
          }}
        >
          <div className="space-y-1">
            <label htmlFor={folderId} className="block" style={{ color: "var(--ink-muted)" }}>
              Folder
            </label>
            <select
              id={folderId}
              name="folderId"
              value={value.folderId ?? ""}
              onChange={(e) => onChange({ ...value, folderId: e.target.value || undefined })}
              className="w-full px-1.5 py-1 rounded-md border bg-transparent outline-none"
              style={{
                borderColor: "var(--border-hairline)",
                color: "var(--ink-primary)",
                backgroundColor: "var(--bg-surface)",
              }}
            >
              <option value="">All folders</option>
              <option value="__unfiled__">Unfiled</option>
              {folders.map((folder) => (
                <option key={folder.id} value={folder.id}>
                  {folder.name}
                </option>
              ))}
            </select>
          </div>

          <div className="space-y-1">
            <label htmlFor={tagId} className="block" style={{ color: "var(--ink-muted)" }}>
              Tag
            </label>
            <select
              id={tagId}
              name="tag"
              value={value.tag ?? ""}
              onChange={(e) => onChange({ ...value, tag: e.target.value || undefined })}
              className="w-full px-1.5 py-1 rounded-md border bg-transparent outline-none"
              style={{
                borderColor: "var(--border-hairline)",
                color: "var(--ink-primary)",
                backgroundColor: "var(--bg-surface)",
              }}
            >
              <option value="">All tags</option>
              {allTags.map((tag) => (
                <option key={tag} value={tag}>
                  #{tag}
                </option>
              ))}
            </select>
          </div>

          <div className="space-y-1">
            <label htmlFor={fromId} className="block" style={{ color: "var(--ink-muted)" }}>
              From
            </label>
            <input
              id={fromId}
              name="fromDate"
              type="date"
              value={value.fromDate ?? ""}
              onChange={(e) => onChange({ ...value, fromDate: e.target.value || undefined })}
              className="w-full px-1.5 py-1 rounded-md border outline-none"
              style={{
                borderColor: "var(--border-hairline)",
                color: "var(--ink-primary)",
                backgroundColor: "var(--bg-surface)",
              }}
            />
          </div>

          <div className="space-y-1">
            <label htmlFor={toId} className="block" style={{ color: "var(--ink-muted)" }}>
              To
            </label>
            <input
              id={toId}
              name="toDate"
              type="date"
              value={value.toDate ?? ""}
              onChange={(e) => onChange({ ...value, toDate: e.target.value || undefined })}
              className="w-full px-1.5 py-1 rounded-md border outline-none"
              style={{
                borderColor: "var(--border-hairline)",
                color: "var(--ink-primary)",
                backgroundColor: "var(--bg-surface)",
              }}
            />
          </div>
        </div>
      )}
    </search>
  );
}

export const AskAiTab: React.FC<AskAiTabProps> = ({
  qaMessages,
  qaStreamingText,
  isAskingAi,
  qaError,
  onAskAi,
  onCancelAskAi,
  onClearQa,
  onRetryAskAi,
  onDismissQaError,
  onJumpToTimestamp,
  folders = [],
  allTags = [],
  libraryMessages = [],
  libraryStreamingText = "",
  isAskingLibrary = false,
  libraryError = null,
  onAskLibraryAi,
  onCancelLibraryAskAi,
  onClearLibraryQa,
  onRetryLibraryAskAi,
  onDismissLibraryError,
  onOpenCitation,
}) => {
  const [question, setQuestion] = useState("");
  const [mode, setMode] = useState<"meeting" | "library">("meeting");
  const [libraryFilterDraft, setLibraryFilterDraft] = useState<LibraryFilter>({});
  const qaEndRef = useRef<HTMLDivElement | null>(null);

  const libraryActive = mode === "library" && Boolean(onAskLibraryAi);
  const activeLibraryFilter = normalizeLibraryFilter(libraryFilterDraft);
  const messages: Array<QaMessage | LibraryQaMessage> = libraryActive
    ? libraryMessages
    : qaMessages;
  const streamingText = libraryActive ? libraryStreamingText : qaStreamingText;
  const asking = libraryActive ? isAskingLibrary : isAskingAi;
  const error = libraryActive ? libraryError : qaError;
  const ask = (q: string) =>
    libraryActive && onAskLibraryAi
      ? onAskLibraryAi(q, activeLibraryFilter)
      : onAskAi(q);
  const cancel = libraryActive && onCancelLibraryAskAi ? onCancelLibraryAskAi : onCancelAskAi;
  const clear = libraryActive && onClearLibraryQa ? onClearLibraryQa : onClearQa;
  const retry =
    libraryActive && onRetryLibraryAskAi ? onRetryLibraryAskAi : onRetryAskAi;
  const dismiss =
    libraryActive && onDismissLibraryError ? onDismissLibraryError : onDismissQaError;

  useEffect(() => {
    qaEndRef.current?.scrollIntoView({ behavior: "smooth" });
  }, [messages.length, streamingText]);

  const handleAskSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    const q = question.trim();
    if (!q || asking) return;
    setQuestion("");
    await ask(q);
  };

  const showEmpty = messages.length === 0 && !streamingText && !error;

  return (
    <div className="flex-1 flex flex-col min-h-0">
      {onAskLibraryAi && (
        <div
          className="px-3.5 pt-2.5 flex items-center gap-1.5"
          role="group"
          aria-label="Ask scope"
        >
          {(
            [
              ["meeting", "This meeting"],
              ["library", "All meetings"],
            ] as const
          ).map(([value, label]) => (
            <button
              key={value}
              type="button"
              onClick={() => setMode(value)}
              aria-pressed={mode === value}
              className="text-[11.5px] font-medium px-2 py-1 rounded-full border cursor-pointer transition-colors"
              style={{
                backgroundColor: mode === value ? "var(--bg-active)" : "transparent",
                borderColor: mode === value ? "var(--accent)" : "var(--border-hairline)",
                color: mode === value ? "var(--accent)" : "var(--ink-secondary)",
              }}
            >
              {label}
            </button>
          ))}
        </div>
      )}
      {libraryActive && (
        <LibraryScopeFilters
          folders={folders}
          allTags={allTags}
          value={libraryFilterDraft}
          onChange={setLibraryFilterDraft}
        />
      )}
      <div className="flex-1 overflow-y-auto px-3.5 py-3 space-y-3">
        {showEmpty ? (
          <AskAiEmptyState library={libraryActive} onAsk={(p) => void ask(p)} />
        ) : (
          <>
            {messages.map((msg) => (
              <AskAiMessageBubble
                key={msg.id}
                msg={msg}
                onJumpToTimestamp={onJumpToTimestamp}
                onOpenCitation={libraryActive ? onOpenCitation : undefined}
              />
            ))}
            {streamingText && (
              <div
                className="rounded-xl px-3 py-2.5 text-[13.5px] mr-2 border"
                style={{
                  backgroundColor: "var(--bg-canvas)",
                  borderColor: "var(--border-hairline)",
                }}
              >
                <MarkdownWithTimestamps
                  content={streamingText}
                  onTimestampClick={onJumpToTimestamp}
                  className="folio-markdown text-[13.5px]"
                />
              </div>
            )}
            {error && (
              <AskAiErrorCard
                message={error.message}
                onRetry={retry}
                onDismiss={dismiss}
              />
            )}
          </>
        )}
        <div ref={qaEndRef} />
      </div>

      <AskAiComposer
        question={question}
        canClear={messages.length > 0 && !asking}
        isAskingAi={asking}
        placeholder={
          libraryActive ? "Ask across all meetings..." : "Ask about this meeting..."
        }
        onChangeQuestion={setQuestion}
        onSubmit={(e) => void handleAskSubmit(e)}
        onClearQa={() => void clear()}
        onCancelAskAi={cancel}
      />
    </div>
  );
};
