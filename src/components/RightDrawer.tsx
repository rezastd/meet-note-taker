import React, { useEffect, useRef, useState } from "react";
import {
  Check,
  Edit2,
  GitMerge,
  MessageSquare,
  PanelRightClose,
  RefreshCw,
  RotateCcw,
  Search,
  Send,
  Sparkles,
  Square,
  Trash2,
  Users,
  X,
} from "lucide-react";
import type { MeetingDetail, Speaker } from "../types";
import { MarkdownWithTimestamps } from "./MarkdownWithTimestamps";

interface RightDrawerProps {
  meeting: MeetingDetail;
  isOpen: boolean;
  onClose: () => void;
  onRenameSpeaker: (speakerKey: string, newName: string) => Promise<void>;
  onAddSpeaker: (displayName: string) => Promise<Speaker | null>;
  onMergeSpeakers: (fromSpeakerKey: string, intoSpeakerKey: string) => Promise<void>;
  onUpdateSegment: (
    segmentId: string,
    patch: { text?: string; speakerKey?: string }
  ) => Promise<void>;
  onRetranscribe: () => Promise<void>;
  onSeekAudio: (seconds: number) => void;
  onJumpToTimestamp: (seconds: number) => void;
  jumpRequest: { ms: number; seq: number } | null;
  onAskAi: (question: string) => Promise<void>;
  onCancelAskAi: () => void;
  onClearQa: () => Promise<void>;
  qaStreamingText: string;
  isAskingAi: boolean;
  qaError: { question: string; message: string } | null;
  onRetryAskAi: () => void;
  onDismissQaError: () => void;
  transcriptionProgress: string | null;
  playbackTimeMs: number | null;
  isAudioPlaying: boolean;
}

function formatMs(ms: number): string {
  const totalSecs = Math.max(0, Math.floor(ms / 1000));
  const m = Math.floor(totalSecs / 60);
  const s = totalSecs % 60;
  return `${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
}

function renderHighlightedText(text: string, needle: string): React.ReactNode {
  const q = needle.trim();
  if (!q) return text;
  const lowerText = text.toLowerCase();
  const lowerQ = q.toLowerCase();
  const nodes: React.ReactNode[] = [];
  let cursor = 0;
  let idx = lowerText.indexOf(lowerQ, cursor);
  let key = 0;
  while (idx !== -1) {
    if (idx > cursor) {
      nodes.push(text.slice(cursor, idx));
    }
    nodes.push(
      <mark key={key++} className="folio-transcript-mark">
        {text.slice(idx, idx + q.length)}
      </mark>
    );
    cursor = idx + q.length;
    idx = lowerText.indexOf(lowerQ, cursor);
  }
  if (cursor < text.length) {
    nodes.push(text.slice(cursor));
  }
  return nodes.length > 0 ? nodes : text;
}

export const RightDrawer: React.FC<RightDrawerProps> = ({
  meeting,
  isOpen,
  onClose,
  onRenameSpeaker,
  onAddSpeaker,
  onMergeSpeakers,
  onUpdateSegment,
  onRetranscribe,
  onSeekAudio,
  onJumpToTimestamp,
  jumpRequest,
  onAskAi,
  onCancelAskAi,
  onClearQa,
  qaStreamingText,
  isAskingAi,
  qaError,
  onRetryAskAi,
  onDismissQaError,
  transcriptionProgress,
  playbackTimeMs,
  isAudioPlaying,
}) => {
  const [tab, setTab] = useState<"transcript" | "ask">("transcript");
  const [selectedSpeaker, setSelectedSpeaker] = useState<string | null>(null);
  const [transcriptSearch, setTranscriptSearch] = useState("");
  const [editingSpeaker, setEditingSpeaker] = useState<Speaker | null>(null);
  const [speakerDraft, setSpeakerDraft] = useState("");
  const [mergeTargetKey, setMergeTargetKey] = useState("");
  const [editingSegmentId, setEditingSegmentId] = useState<string | null>(null);
  const [segDraftText, setSegDraftText] = useState("");
  const [segDraftSpeakerKey, setSegDraftSpeakerKey] = useState("");
  const [isAddingSegSpeaker, setIsAddingSegSpeaker] = useState(false);
  const [newSegSpeakerName, setNewSegSpeakerName] = useState("");
  const [savingSegment, setSavingSegment] = useState(false);
  const [highlightedSegmentId, setHighlightedSegmentId] = useState<string | null>(null);
  const [question, setQuestion] = useState("");
  const transcriptEndRef = useRef<HTMLDivElement | null>(null);
  const qaEndRef = useRef<HTMLDivElement | null>(null);
  const segmentRefs = useRef<Map<string, HTMLDivElement>>(new Map());

  useEffect(() => {
    setSelectedSpeaker(null);
    setTranscriptSearch("");
    setEditingSpeaker(null);
    setEditingSegmentId(null);
    setIsAddingSegSpeaker(false);
    setNewSegSpeakerName("");
    setHighlightedSegmentId(null);
  }, [meeting.id]);

  useEffect(() => {
    if (!editingSpeaker) {
      setMergeTargetKey("");
      return;
    }
    const firstOther = meeting.speakers.find(
      (s) => s.speakerKey !== editingSpeaker.speakerKey
    );
    setMergeTargetKey(firstOther?.speakerKey ?? "");
  }, [editingSpeaker, meeting.speakers]);

  useEffect(() => {
    if (!jumpRequest) return;
    setTab("transcript");
    if (meeting.segments.length === 0) return;

    const exact = meeting.segments.find(
      (s) => jumpRequest.ms >= s.startMs && jumpRequest.ms <= s.endMs
    );
    const target =
      exact ??
      meeting.segments.reduce((best, cur) =>
        Math.abs(cur.startMs - jumpRequest.ms) < Math.abs(best.startMs - jumpRequest.ms)
          ? cur
          : best
      );

    if (selectedSpeaker && selectedSpeaker !== target.speakerKey) {
      setSelectedSpeaker(null);
    }
    const q = transcriptSearch.trim().toLowerCase();
    if (q) {
      const spName =
        meeting.speakers.find((s) => s.speakerKey === target.speakerKey)?.displayName ??
        target.speakerKey;
      if (
        !target.text.toLowerCase().includes(q) &&
        !spName.toLowerCase().includes(q)
      ) {
        setTranscriptSearch("");
      }
    }

    setHighlightedSegmentId(target.id);
    const raf = requestAnimationFrame(() => {
      requestAnimationFrame(() => {
        segmentRefs.current.get(target.id)?.scrollIntoView({
          behavior: "smooth",
          block: "center",
        });
      });
    });
    const timer = setTimeout(() => {
      setHighlightedSegmentId((cur) => (cur === target.id ? null : cur));
    }, 2200);
    return () => {
      cancelAnimationFrame(raf);
      clearTimeout(timer);
    };
  }, [jumpRequest?.seq]);

  useEffect(() => {
    if (meeting.status === "recording" && tab === "transcript") {
      transcriptEndRef.current?.scrollIntoView({ behavior: "smooth" });
    }
  }, [meeting.segments.length, meeting.status, tab]);

  useEffect(() => {
    if (tab === "ask") {
      qaEndRef.current?.scrollIntoView({ behavior: "smooth" });
    }
  }, [meeting.qaMessages.length, qaStreamingText, tab]);

  const speakerMap = new Map(meeting.speakers.map((s) => [s.speakerKey, s]));
  const searchNeedle = transcriptSearch.trim().toLowerCase();
  const filteredSegments = meeting.segments.filter((seg) => {
    if (selectedSpeaker && seg.speakerKey !== selectedSpeaker) return false;
    if (!searchNeedle) return true;
    const spName = speakerMap.get(seg.speakerKey)?.displayName || seg.speakerKey;
    return (
      seg.text.toLowerCase().includes(searchNeedle) ||
      spName.toLowerCase().includes(searchNeedle)
    );
  });

  let activeSegmentId: string | null = null;
  if (playbackTimeMs !== null && (isAudioPlaying || playbackTimeMs > 0)) {
    const exact = filteredSegments.find(
      (s) => playbackTimeMs >= s.startMs && playbackTimeMs <= s.endMs
    );
    if (exact) {
      activeSegmentId = exact.id;
    } else if (isAudioPlaying) {
      for (let i = filteredSegments.length - 1; i >= 0; i--) {
        const s = filteredSegments[i];
        if (s.startMs <= playbackTimeMs && playbackTimeMs - s.endMs <= 2500) {
          activeSegmentId = s.id;
          break;
        }
      }
    }
  }

  useEffect(() => {
    if (isAudioPlaying && activeSegmentId && tab === "transcript") {
      segmentRefs.current.get(activeSegmentId)?.scrollIntoView({
        behavior: "smooth",
        block: "nearest",
      });
    }
  }, [activeSegmentId, isAudioPlaying, tab]);

  if (!isOpen) return null;

  const handleSaveSpeaker = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!editingSpeaker || !speakerDraft.trim()) return;
    await onRenameSpeaker(editingSpeaker.speakerKey, speakerDraft.trim());
    setEditingSpeaker(null);
  };

  const mergeTargets = editingSpeaker
    ? meeting.speakers.filter((s) => s.speakerKey !== editingSpeaker.speakerKey)
    : [];
  const effectiveMergeTarget = mergeTargets.some((s) => s.speakerKey === mergeTargetKey)
    ? mergeTargetKey
    : mergeTargets[0]?.speakerKey ?? "";

  const handleMergeSpeaker = async () => {
    if (!editingSpeaker || !effectiveMergeTarget) return;
    const fromKey = editingSpeaker.speakerKey;
    await onMergeSpeakers(fromKey, effectiveMergeTarget);
    if (selectedSpeaker === fromKey) {
      setSelectedSpeaker(null);
    }
    setEditingSpeaker(null);
  };

  const handleAddInlineSpeaker = async () => {
    const trimmed = newSegSpeakerName.trim();
    if (!trimmed) return;
    const created = await onAddSpeaker(trimmed);
    if (created) {
      setSegDraftSpeakerKey(created.speakerKey);
      setIsAddingSegSpeaker(false);
      setNewSegSpeakerName("");
    }
  };

  const handleSaveSegment = async (segmentId: string) => {
    const trimmed = segDraftText.trim();
    if (!trimmed || savingSegment) return;
    setSavingSegment(true);
    try {
      await onUpdateSegment(segmentId, {
        text: trimmed,
        speakerKey: segDraftSpeakerKey,
      });
      setEditingSegmentId(null);
      setIsAddingSegSpeaker(false);
      setNewSegSpeakerName("");
    } finally {
      setSavingSegment(false);
    }
  };

  const handleAskSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    const q = question.trim();
    if (!q || isAskingAi) return;
    setQuestion("");
    await onAskAi(q);
  };

  return (
    <aside
      className="w-[292px] lg:w-[308px] xl:w-[336px] 2xl:w-[380px] shrink-0 h-full flex flex-col border-l max-[899px]:fixed max-[899px]:inset-y-0 max-[899px]:right-0 max-[899px]:z-40 max-[899px]:shadow-2xl max-[899px]:max-w-[85vw]"
      style={{
        backgroundColor: "var(--bg-sidebar)",
        borderColor: "var(--border-hairline)",
      }}
    >
      {/* Tabs header */}
      <div
        className="px-3.5 py-2.5 border-b flex items-center justify-between gap-2"
        style={{ borderColor: "var(--border-hairline)" }}
      >
        <div
          className="flex items-center p-0.5 rounded-lg border min-w-0"
          style={{
            backgroundColor: "var(--bg-canvas)",
            borderColor: "var(--border-hairline)",
          }}
        >
          <button
            type="button"
            onClick={() => setTab("transcript")}
            className="flex items-center gap-1.5 px-2.5 py-1 rounded-md text-[12.5px] font-medium whitespace-nowrap cursor-pointer transition-colors"
            style={{
              backgroundColor: tab === "transcript" ? "var(--bg-active)" : "transparent",
              color: tab === "transcript" ? "var(--accent)" : "var(--ink-secondary)",
            }}
          >
            <Users className="w-3.5 h-3.5 shrink-0" />
            Transcript
          </button>
          <button
            type="button"
            onClick={() => setTab("ask")}
            className="flex items-center gap-1.5 px-2.5 py-1 rounded-md text-[12.5px] font-medium whitespace-nowrap cursor-pointer transition-colors"
            style={{
              backgroundColor: tab === "ask" ? "var(--bg-active)" : "transparent",
              color: tab === "ask" ? "var(--accent)" : "var(--ink-secondary)",
            }}
          >
            <MessageSquare className="w-3.5 h-3.5 shrink-0" />
            Ask AI
          </button>
        </div>

        <button
          type="button"
          onClick={onClose}
          title="Close panel"
          className="p-1.5 rounded-md cursor-pointer shrink-0"
          style={{ color: "var(--ink-secondary)" }}
        >
          <PanelRightClose className="w-4 h-4" />
        </button>
      </div>

      {tab === "transcript" ? (
        <div className="flex-1 flex flex-col min-h-0">
          {/* Speaker bar & re-transcribe control */}
          <div
            className="px-3.5 py-2.5 border-b space-y-2"
            style={{ borderColor: "var(--border-hairline)" }}
          >
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span className="text-[12px]" style={{ color: "var(--ink-secondary)" }}>
                {meeting.segments.length} segments
                {meeting.speakers.length > 0 ? `, ${meeting.speakers.length} speakers` : ""}
              </span>
              {meeting.audioPath && meeting.status !== "recording" && (
                <button
                  type="button"
                  onClick={onRetranscribe}
                  disabled={meeting.status === "transcribing"}
                  className="inline-flex items-center gap-1 text-[12px] px-2 py-1 rounded-md border whitespace-nowrap shrink-0 cursor-pointer disabled:opacity-50"
                  style={{
                    borderColor: "var(--border-hairline)",
                    backgroundColor: "var(--bg-canvas)",
                    color: "var(--ink-primary)",
                  }}
                >
                  <RefreshCw
                    className={`w-3 h-3 ${meeting.status === "transcribing" ? "animate-spin" : ""}`}
                  />
                  {meeting.status === "transcribing" ? "Processing..." : "Re-transcribe"}
                </button>
              )}
            </div>

            {meeting.segments.length > 0 && (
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
                  value={transcriptSearch}
                  onChange={(e) => setTranscriptSearch(e.target.value)}
                  placeholder="Search transcript..."
                  aria-label="Search transcript"
                  className="flex-1 min-w-0 bg-transparent border-none outline-none text-[12.5px] placeholder:opacity-60"
                />
                {searchNeedle && (
                  <>
                    <span
                      className="font-mono-time text-[11px] shrink-0"
                      style={{ color: "var(--ink-muted)" }}
                    >
                      {filteredSegments.length}
                    </span>
                    <button
                      type="button"
                      onClick={() => setTranscriptSearch("")}
                      aria-label="Clear transcript search"
                      className="p-0.5 cursor-pointer shrink-0"
                      style={{ color: "var(--ink-muted)" }}
                    >
                      <X className="w-3 h-3" />
                    </button>
                  </>
                )}
              </div>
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
              <div className="flex flex-wrap items-center gap-1.5">
                {meeting.speakers.map((sp) => {
                  const active = selectedSpeaker === sp.speakerKey;
                  return (
                    <div
                      key={sp.id}
                      className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[12px] border"
                      style={{
                        backgroundColor: active ? "var(--bg-active)" : "var(--bg-canvas)",
                        borderColor: active ? "var(--accent)" : "var(--border-hairline)",
                      }}
                    >
                      <button
                        type="button"
                        onClick={() =>
                          setSelectedSpeaker(active ? null : sp.speakerKey)
                        }
                        className="inline-flex items-center gap-1.5 cursor-pointer"
                      >
                        <span
                          className="w-2 h-2 rounded-full"
                          style={{ backgroundColor: sp.color }}
                        />
                        <span>{sp.displayName}</span>
                      </button>
                      <button
                        type="button"
                        title={`Rename ${sp.displayName}`}
                        onClick={() => {
                          setEditingSpeaker(sp);
                          setSpeakerDraft(sp.displayName);
                        }}
                        className="p-0.5 opacity-60 hover:opacity-100 cursor-pointer"
                      >
                        <Edit2 className="w-2.5 h-2.5" />
                      </button>
                    </div>
                  );
                })}
              </div>
            )}

            {editingSpeaker && (
              <div className="space-y-1.5 pt-1">
                <form onSubmit={handleSaveSpeaker} className="flex items-center gap-1.5">
                  <input
                    type="text"
                    autoFocus
                    value={speakerDraft}
                    onChange={(e) => setSpeakerDraft(e.target.value)}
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
                    onClick={() => setEditingSpeaker(null)}
                    title="Cancel"
                    className="p-1.5 rounded-md cursor-pointer"
                    style={{ color: "var(--ink-muted)" }}
                  >
                    <X className="w-3.5 h-3.5" />
                  </button>
                </form>

                {mergeTargets.length > 0 && (
                  <div className="flex items-center gap-1.5 text-[11.5px]">
                    <span className="shrink-0" style={{ color: "var(--ink-muted)" }}>
                      Merge into
                    </span>
                    <select
                      value={effectiveMergeTarget}
                      onChange={(e) => setMergeTargetKey(e.target.value)}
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
                      onClick={handleMergeSpeaker}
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
            )}
          </div>

          {/* Segments feed */}
          <div className="flex-1 overflow-y-auto px-3.5 py-3 space-y-3.5 pb-20">
            {filteredSegments.length === 0 ? (
              <div
                className="text-center py-12 text-[13px]"
                style={{ color: "var(--ink-muted)" }}
              >
                {meeting.status === "recording"
                  ? "Listening... Live transcript lines will appear after each phrase."
                  : searchNeedle || selectedSpeaker
                  ? "No transcript lines match your filter."
                  : "No transcript yet. Record a meeting or import an audio/video file."}
              </div>
            ) : (
              filteredSegments.map((seg) => {
                const sp = speakerMap.get(seg.speakerKey);
                const displayName = sp?.displayName || seg.speakerKey;
                const color = sp?.color || "var(--accent)";
                const isActiveSeg = seg.id === activeSegmentId || seg.id === highlightedSegmentId;
                const isEditingSeg = editingSegmentId === seg.id;
                return (
                  <div
                    key={seg.id}
                    ref={(el) => {
                      if (el) segmentRefs.current.set(seg.id, el);
                      else segmentRefs.current.delete(seg.id);
                    }}
                    className={`group rounded-lg transition-colors ${
                      isActiveSeg ? "px-2.5 py-2 -mx-2.5 border-l-2" : ""
                    }`}
                    style={
                      isActiveSeg
                        ? {
                            backgroundColor: "var(--bg-active)",
                            borderLeftColor: "var(--accent)",
                          }
                        : undefined
                    }
                  >
                    <div className="flex items-center justify-between gap-2 mb-0.5">
                      <button
                        type="button"
                        onClick={() => {
                          if (sp) {
                            setEditingSpeaker(sp);
                            setSpeakerDraft(sp.displayName);
                          }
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
                        {meeting.status !== "recording" && !isEditingSeg && (
                          <button
                            type="button"
                            onClick={() => {
                              setEditingSegmentId(seg.id);
                              setSegDraftText(seg.text);
                              setSegDraftSpeakerKey(seg.speakerKey);
                              setIsAddingSegSpeaker(false);
                              setNewSegSpeakerName("");
                            }}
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

                    {isEditingSeg ? (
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
                                setIsAddingSegSpeaker(true);
                              } else {
                                setIsAddingSegSpeaker(false);
                                setSegDraftSpeakerKey(e.target.value);
                              }
                            }}
                            aria-label="Segment speaker"
                            className="flex-1 min-w-0 px-2 py-1 rounded-md border text-[12px] outline-none"
                            style={{
                              backgroundColor: "var(--bg-surface)",
                              borderColor: "var(--border-hairline)",
                            }}
                          >
                            {meeting.speakers.map((s) => (
                              <option key={s.speakerKey} value={s.speakerKey}>
                                {s.displayName}
                              </option>
                            ))}
                            <option value="__new__">+ New speaker...</option>
                          </select>
                        </div>

                        {isAddingSegSpeaker && (
                          <div className="flex items-center gap-1.5">
                            <input
                              type="text"
                              autoFocus
                              value={newSegSpeakerName}
                              onChange={(e) => setNewSegSpeakerName(e.target.value)}
                              onKeyDown={(e) => {
                                if (e.key === "Enter") {
                                  e.preventDefault();
                                  void handleAddInlineSpeaker();
                                } else if (e.key === "Escape") {
                                  setIsAddingSegSpeaker(false);
                                  setNewSegSpeakerName("");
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
                              onClick={() => void handleAddInlineSpeaker()}
                              disabled={!newSegSpeakerName.trim()}
                              className="px-2 py-1 rounded-md text-[11.5px] font-medium cursor-pointer disabled:opacity-45"
                              style={{
                                backgroundColor: "var(--accent)",
                                color: "var(--accent-ink)",
                              }}
                            >
                              Add
                            </button>
                          </div>
                        )}

                        <textarea
                          value={segDraftText}
                          onChange={(e) => setSegDraftText(e.target.value)}
                          onKeyDown={(e) => {
                            if (e.key === "Escape") {
                              setEditingSegmentId(null);
                              setIsAddingSegSpeaker(false);
                            } else if ((e.metaKey || e.ctrlKey) && e.key === "Enter") {
                              e.preventDefault();
                              void handleSaveSegment(seg.id);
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
                            onClick={() => {
                              setEditingSegmentId(null);
                              setIsAddingSegSpeaker(false);
                              setNewSegSpeakerName("");
                            }}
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
                            onClick={() => void handleSaveSegment(seg.id)}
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
                    ) : (
                      <p
                        className="text-[13.5px] leading-relaxed m-0 break-words"
                        style={{ color: "var(--ink-primary)" }}
                      >
                        {renderHighlightedText(seg.text, searchNeedle)}
                      </p>
                    )}
                  </div>
                );
              })
            )}
            <div ref={transcriptEndRef} />
          </div>
        </div>
      ) : (
        <div className="flex-1 flex flex-col min-h-0">
          <div className="flex-1 overflow-y-auto px-3.5 py-3 space-y-3">
            {meeting.qaMessages.length === 0 && !qaStreamingText && !qaError ? (
              <div className="space-y-3 py-4">
                <div className="flex items-center gap-2 text-[13px] font-medium">
                  <Sparkles className="w-4 h-4" style={{ color: "var(--accent)" }} />
                  Ask anything about this meeting
                </div>
                <p className="text-[12.5px] m-0" style={{ color: "var(--ink-secondary)" }}>
                  Questions are grounded strictly in this meeting&apos;s notes and transcript.
                </p>
                <div className="space-y-1.5 pt-1">
                  {[
                    "List all action items and who owns each",
                    "What key decisions were made?",
                    "Draft a short follow-up email summarizing next steps",
                  ].map((prompt) => (
                    <button
                      key={prompt}
                      type="button"
                      onClick={() => onAskAi(prompt)}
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
            ) : (
              <>
                {meeting.qaMessages.map((msg) => (
                  <div
                    key={msg.id}
                    className={`rounded-xl px-3 py-2.5 text-[13.5px] min-w-0 break-words ${
                      msg.role === "user" ? "ml-6" : "mr-2 border"
                    }`}
                    style={{
                      backgroundColor:
                        msg.role === "user" ? "var(--bg-active)" : "var(--bg-canvas)",
                      borderColor: "var(--border-hairline)",
                    }}
                  >
                    {msg.role === "assistant" ? (
                      <MarkdownWithTimestamps
                        content={msg.content}
                        onTimestampClick={onJumpToTimestamp}
                        className="folio-markdown text-[13.5px]"
                      />
                    ) : (
                      <span>{msg.content}</span>
                    )}
                  </div>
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
                  <div
                    className="rounded-xl px-3 py-2.5 text-[12.5px] mr-2 border space-y-2"
                    style={{
                      backgroundColor: "var(--recording-subtle)",
                      borderColor: "var(--recording)",
                      color: "var(--ink-primary)",
                    }}
                  >
                    <div className="flex items-start justify-between gap-2">
                      <span style={{ color: "var(--recording)" }}>{qaError.message}</span>
                      <button
                        type="button"
                        onClick={onDismissQaError}
                        className="p-0.5 cursor-pointer shrink-0"
                        style={{ color: "var(--ink-muted)" }}
                      >
                        <X className="w-3.5 h-3.5" />
                      </button>
                    </div>
                    <button
                      type="button"
                      onClick={onRetryAskAi}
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
                )}
              </>
            )}
            <div ref={qaEndRef} />
          </div>

          <form
            onSubmit={handleAskSubmit}
            className="p-3 border-t flex items-center gap-2 pb-20"
            style={{ borderColor: "var(--border-hairline)" }}
          >
            {meeting.qaMessages.length > 0 && !isAskingAi && (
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
              onChange={(e) => setQuestion(e.target.value)}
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
        </div>
      )}
    </aside>
  );
};
