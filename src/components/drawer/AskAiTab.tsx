import React, { useEffect, useRef, useState } from "react";
import { RotateCcw, Send, Sparkles, Square, Trash2, X } from "lucide-react";
import type { QaMessage } from "../../types";
import { MarkdownWithTimestamps } from "../MarkdownWithTimestamps";

const SUGGESTED_PROMPTS = [
  "List all action items and who owns each",
  "What key decisions were made?",
  "Draft a short follow-up email summarizing next steps",
];

function AskAiEmptyState({ onAsk }: { onAsk: (prompt: string) => void }) {
  return (
    <div className="space-y-3 py-4">
      <div className="flex items-center gap-2 text-[13px] font-medium">
        <Sparkles className="w-4 h-4" style={{ color: "var(--accent)" }} />
        Ask anything about this meeting
      </div>
      <p className="text-[12.5px] m-0" style={{ color: "var(--ink-secondary)" }}>
        Questions are grounded strictly in this meeting&apos;s notes and transcript.
      </p>
      <div className="space-y-1.5 pt-1">
        {SUGGESTED_PROMPTS.map((prompt) => (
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
}: {
  msg: QaMessage;
  onJumpToTimestamp: (seconds: number) => void;
}) {
  const isUser = msg.role === "user";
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
        <MarkdownWithTimestamps
          content={msg.content}
          onTimestampClick={onJumpToTimestamp}
          className="folio-markdown text-[13.5px]"
        />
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
  onChangeQuestion,
  onSubmit,
  onClearQa,
  onCancelAskAi,
}: {
  question: string;
  canClear: boolean;
  isAskingAi: boolean;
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
        placeholder="Ask about this meeting..."
        disabled={isAskingAi}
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
}) => {
  const [question, setQuestion] = useState("");
  const qaEndRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    qaEndRef.current?.scrollIntoView({ behavior: "smooth" });
  }, [qaMessages.length, qaStreamingText]);

  const handleAskSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    const q = question.trim();
    if (!q || isAskingAi) return;
    setQuestion("");
    await onAskAi(q);
  };

  const showEmpty = qaMessages.length === 0 && !qaStreamingText && !qaError;

  return (
    <div className="flex-1 flex flex-col min-h-0">
      <div className="flex-1 overflow-y-auto px-3.5 py-3 space-y-3">
        {showEmpty ? (
          <AskAiEmptyState onAsk={(p) => void onAskAi(p)} />
        ) : (
          <>
            {qaMessages.map((msg) => (
              <AskAiMessageBubble
                key={msg.id}
                msg={msg}
                onJumpToTimestamp={onJumpToTimestamp}
              />
            ))}
            {qaStreamingText && (
              <div
                className="rounded-xl px-3 py-2.5 text-[13.5px] mr-2 border"
                style={{
                  backgroundColor: "var(--bg-canvas)",
                  borderColor: "var(--border-hairline)",
                }}
              >
                <MarkdownWithTimestamps
                  content={qaStreamingText}
                  onTimestampClick={onJumpToTimestamp}
                  className="folio-markdown text-[13.5px]"
                />
              </div>
            )}
            {qaError && (
              <AskAiErrorCard
                message={qaError.message}
                onRetry={onRetryAskAi}
                onDismiss={onDismissQaError}
              />
            )}
          </>
        )}
        <div ref={qaEndRef} />
      </div>

      <AskAiComposer
        question={question}
        canClear={qaMessages.length > 0 && !isAskingAi}
        isAskingAi={isAskingAi}
        onChangeQuestion={setQuestion}
        onSubmit={(e) => void handleAskSubmit(e)}
        onClearQa={() => void onClearQa()}
        onCancelAskAi={onCancelAskAi}
      />
    </div>
  );
};
