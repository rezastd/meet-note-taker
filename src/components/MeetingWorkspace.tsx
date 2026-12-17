import React, { useEffect, useRef, useState } from "react";
import {
  Check,
  Copy,
  Download,
  Edit3,
  Globe,
  Lock,
  PanelLeftOpen,
  PanelRightOpen,
  Plus,
  Sparkles,
  Square,
  Tag,
  Unlock,
  X,
} from "lucide-react";
import type { MeetingDetail, Template } from "../types";
import { api } from "../lib/tauri";
import { AUDIO_LANGUAGES, SUMMARY_LANGUAGES } from "../lib/languages";
import { AudioPlayerBar } from "./AudioPlayerBar";
import { MarkdownWithTimestamps } from "./MarkdownWithTimestamps";

export interface MeetingPatch {
  title?: string;
  manualNotes?: string;
  enhancedNotes?: string;
  localOnly?: boolean;
  language?: string;
  summaryLanguage?: string;
  templateId?: string;
  tags?: string[];
}

interface MeetingWorkspaceProps {
  meeting: MeetingDetail;
  templates: Template[];
  allTags: string[];
  isSidebarOpen: boolean;
  onOpenSidebar: () => void;
  isDrawerOpen: boolean;
  onOpenDrawer: () => void;
  onUpdateMeeting: (meetingId: string, patch: MeetingPatch) => Promise<void>;
  onEnhanceNotes: (templateId: string) => Promise<void>;
  onCancelEnhance: () => void;
  isEnhancing: boolean;
  enhanceStreamText: string;
  liveNotesEnabled: boolean;
  liveNotesIntervalSecs: number;
  liveNotesStatusText: string | null;
  liveNotesStreamText: string;
  onToggleLiveNotes: () => Promise<void>;
  onCopyMarkdown: () => Promise<void>;
  onExportMarkdown: () => Promise<void>;
  onExportAudio: () => Promise<void>;
  onJumpToTimestamp: (seconds: number) => void;
  audioRef: React.RefObject<HTMLAudioElement | null>;
  onPlaybackUpdate: (currentTimeMs: number, isPlaying: boolean) => void;
}

function formatDurationHuman(secs: number): string {
  if (!secs) return "0m";
  const m = Math.floor(secs / 60);
  const s = secs % 60;
  if (m >= 60) return `${Math.floor(m / 60)}h ${m % 60}m`;
  return m > 0 ? `${m}m ${s}s` : `${s}s`;
}

export const MeetingWorkspace: React.FC<MeetingWorkspaceProps> = ({
  meeting,
  templates,
  allTags,
  isSidebarOpen,
  onOpenSidebar,
  isDrawerOpen,
  onOpenDrawer,
  onUpdateMeeting,
  onEnhanceNotes,
  onCancelEnhance,
  isEnhancing,
  enhanceStreamText,
  liveNotesEnabled,
  liveNotesIntervalSecs,
  liveNotesStatusText,
  liveNotesStreamText,
  onToggleLiveNotes,
  onCopyMarkdown,
  onExportMarkdown,
  onExportAudio,
  onJumpToTimestamp,
  audioRef,
  onPlaybackUpdate,
}) => {
  const [title, setTitle] = useState(meeting.title);
  const [manualNotes, setManualNotes] = useState(meeting.manualNotes);
  const [enhancedNotes, setEnhancedNotes] = useState(meeting.enhancedNotes);
  const [viewMode, setViewMode] = useState<"enhanced" | "manual" | "split">(
    meeting.enhancedNotes.trim() ? "enhanced" : "manual"
  );
  const [editingEnhanced, setEditingEnhanced] = useState(false);
  const [copied, setCopied] = useState(false);
  const [audioSrc, setAudioSrc] = useState<string | null>(null);
  const [isAddingTag, setIsAddingTag] = useState(false);
  const [tagDraft, setTagDraft] = useState("");

  const currentIdRef = useRef<string>(meeting.id);
  const titleDraftRef = useRef<string>(meeting.title);
  const manualDraftRef = useRef<string>(meeting.manualNotes);
  const enhancedDraftRef = useRef<string>(meeting.enhancedNotes);
  const editingEnhancedRef = useRef<boolean>(false);
  const dirtyRef = useRef<{ title: boolean; manual: boolean; enhanced: boolean }>({
    title: false,
    manual: false,
    enhanced: false,
  });
  const titleTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const manualTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const onUpdateRef = useRef(onUpdateMeeting);
  onUpdateRef.current = onUpdateMeeting;

  const flushDirtyForId = (targetId: string) => {
    if (titleTimerRef.current) {
      clearTimeout(titleTimerRef.current);
      titleTimerRef.current = null;
    }
    if (manualTimerRef.current) {
      clearTimeout(manualTimerRef.current);
      manualTimerRef.current = null;
    }
    const patch: MeetingPatch = {};
    if (dirtyRef.current.title && titleDraftRef.current.trim()) {
      patch.title = titleDraftRef.current.trim();
    }
    if (dirtyRef.current.manual) {
      patch.manualNotes = manualDraftRef.current;
    }
    if (dirtyRef.current.enhanced) {
      patch.enhancedNotes = enhancedDraftRef.current;
    }
    dirtyRef.current = { title: false, manual: false, enhanced: false };
    if (Object.keys(patch).length > 0) {
      void onUpdateRef.current(targetId, patch);
    }
  };

  // Switch meeting safely: flush any pending dirty drafts for the previous meeting first
  useEffect(() => {
    const prevId = currentIdRef.current;
    if (prevId && prevId !== meeting.id) {
      flushDirtyForId(prevId);
    }
    currentIdRef.current = meeting.id;
    titleDraftRef.current = meeting.title;
    manualDraftRef.current = meeting.manualNotes;
    enhancedDraftRef.current = meeting.enhancedNotes;
    editingEnhancedRef.current = false;
    dirtyRef.current = { title: false, manual: false, enhanced: false };

    setTitle(meeting.title);
    setManualNotes(meeting.manualNotes);
    setEnhancedNotes(meeting.enhancedNotes);
    setEditingEnhanced(false);
    setIsAddingTag(false);
    setTagDraft("");
    setViewMode(
      meeting.status === "recording"
        ? "manual"
        : meeting.enhancedNotes.trim()
        ? "enhanced"
        : "manual"
    );
  }, [meeting.id]);

  // Flush pending edits on unmount
  useEffect(() => {
    return () => {
      flushDirtyForId(currentIdRef.current);
    };
  }, []);

  // Sync external updates (e.g. auto-title, auto-enhance, live notes) only when not dirty/editing
  useEffect(() => {
    if (!dirtyRef.current.title) {
      setTitle(meeting.title);
      titleDraftRef.current = meeting.title;
    }
  }, [meeting.title]);

  useEffect(() => {
    if (!dirtyRef.current.manual) {
      setManualNotes(meeting.manualNotes);
      manualDraftRef.current = meeting.manualNotes;
    }
  }, [meeting.manualNotes]);

  useEffect(() => {
    if (!editingEnhancedRef.current && !dirtyRef.current.enhanced) {
      setEnhancedNotes(meeting.enhancedNotes);
      enhancedDraftRef.current = meeting.enhancedNotes;
    }
  }, [meeting.enhancedNotes]);

  useEffect(() => {
    let cancelled = false;
    if (!meeting.audioPath || meeting.status === "recording") {
      setAudioSrc(null);
      onPlaybackUpdate(0, false);
      return;
    }
    api
      .getAudioUrl(meeting.id)
      .then((url) => {
        if (!cancelled) setAudioSrc(url);
      })
      .catch(() => {
        if (!cancelled) setAudioSrc(null);
      });
    return () => {
      cancelled = true;
    };
  }, [meeting.id, meeting.audioPath, meeting.status, meeting.durationSecs]);

  const handleTitleChange = (val: string) => {
    setTitle(val);
    titleDraftRef.current = val;
    dirtyRef.current.title = true;
    if (titleTimerRef.current) clearTimeout(titleTimerRef.current);
    const targetId = meeting.id;
    titleTimerRef.current = setTimeout(() => {
      titleTimerRef.current = null;
      if (dirtyRef.current.title && val.trim()) {
        dirtyRef.current.title = false;
        void onUpdateRef.current(targetId, { title: val.trim() });
      }
    }, 500);
  };

  const handleManualNotesChange = (val: string) => {
    setManualNotes(val);
    manualDraftRef.current = val;
    dirtyRef.current.manual = true;
    if (manualTimerRef.current) clearTimeout(manualTimerRef.current);
    const targetId = meeting.id;
    manualTimerRef.current = setTimeout(() => {
      manualTimerRef.current = null;
      if (dirtyRef.current.manual) {
        dirtyRef.current.manual = false;
        void onUpdateRef.current(targetId, { manualNotes: val });
      }
    }, 500);
  };

  const handleEnhancedNotesChange = (val: string) => {
    setEnhancedNotes(val);
    enhancedDraftRef.current = val;
    dirtyRef.current.enhanced = true;
  };

  const renderedEnhanced = isEnhancing
    ? enhanceStreamText
    : liveNotesStreamText
    ? liveNotesStreamText
    : enhancedNotes;

  const handleCopy = async () => {
    await onCopyMarkdown();
    setCopied(true);
    setTimeout(() => setCopied(false), 1800);
  };

  const normalizeTag = (raw: string) =>
    raw
      .trim()
      .replace(/^#+/, "")
      .replace(/\s+/g, " ")
      .toLowerCase()
      .slice(0, 32)
      .trim();

  const handleAddTag = (raw: string) => {
    const clean = normalizeTag(raw);
    if (!clean) {
      setTagDraft("");
      return;
    }
    if (!meeting.tags.includes(clean)) {
      void onUpdateMeeting(meeting.id, { tags: [...meeting.tags, clean] });
    }
    setTagDraft("");
  };

  const handleRemoveTag = (tag: string) => {
    void onUpdateMeeting(meeting.id, {
      tags: meeting.tags.filter((t) => t !== tag),
    });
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
    <main className="@container/workspace flex-1 h-full flex flex-col min-w-0 overflow-hidden">
      {/* Top toolbar */}
      <header
        className="px-4 @[780px]/workspace:px-6 py-2.5 border-b flex flex-wrap items-center justify-between gap-x-3 gap-y-2 shrink-0"
        style={{ borderColor: "var(--border-hairline)" }}
      >
        <div className="flex flex-wrap items-center gap-2 min-w-0">
          {!isSidebarOpen && (
            <button
              type="button"
              onClick={onOpenSidebar}
              title="Open sidebar"
              aria-label="Open sidebar"
              className="p-1.5 rounded-lg border cursor-pointer shrink-0"
              style={{
                borderColor: "var(--border-hairline)",
                color: "var(--ink-secondary)",
              }}
            >
              <PanelLeftOpen className="w-4 h-4" />
            </button>
          )}

          {/* Mode segmented control */}
          <div
            className="inline-flex items-center p-0.5 rounded-lg border shrink-0"
            style={{
              backgroundColor: "var(--bg-sidebar)",
              borderColor: "var(--border-hairline)",
            }}
          >
            {(
              [
                { id: "enhanced", label: "Enhanced" },
                { id: "manual", label: "My notes" },
                { id: "split", label: "Split" },
              ] as const
            ).map((m) => (
              <button
                key={m.id}
                type="button"
                onClick={() => setViewMode(m.id)}
                className="px-2.5 @[640px]/workspace:px-3 py-1 rounded-md text-[13px] font-medium cursor-pointer transition-colors whitespace-nowrap shrink-0"
                style={{
                  backgroundColor: viewMode === m.id ? "var(--bg-surface)" : "transparent",
                  color: viewMode === m.id ? "var(--ink-primary)" : "var(--ink-secondary)",
                }}
              >
                {m.label}
              </button>
            ))}
          </div>

          <button
            type="button"
            onClick={() => onUpdateMeeting(meeting.id, { localOnly: !meeting.localOnly })}
            title={
              meeting.localOnly
                ? "This meeting is locked to local models only"
                : "Click to lock this meeting to local-only processing"
            }
            aria-label={meeting.localOnly ? "Local only" : "Hybrid allowed"}
            className="inline-flex items-center gap-1.5 px-2 @[820px]/workspace:px-2.5 py-1 rounded-full text-[12px] border cursor-pointer transition-colors whitespace-nowrap shrink-0"
            style={{
              backgroundColor: meeting.localOnly ? "var(--accent-subtle)" : "transparent",
              borderColor: meeting.localOnly ? "var(--accent)" : "var(--border-hairline)",
              color: meeting.localOnly ? "var(--accent)" : "var(--ink-secondary)",
            }}
          >
            {meeting.localOnly ? <Lock className="w-3 h-3 shrink-0" /> : <Unlock className="w-3 h-3 shrink-0" />}
            <span className="hidden @[820px]/workspace:inline">
              {meeting.localOnly ? "Local only" : "Hybrid allowed"}
            </span>
          </button>

          {meeting.status === "recording" && (
            <button
              type="button"
              onClick={onToggleLiveNotes}
              title="Toggle near-realtime automatic note updates while recording"
              className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-full text-[12px] border cursor-pointer transition-colors whitespace-nowrap shrink-0 max-w-[190px]"
              style={{
                backgroundColor: liveNotesEnabled ? "var(--accent-subtle)" : "transparent",
                borderColor: liveNotesEnabled ? "var(--accent)" : "var(--border-hairline)",
                color: liveNotesEnabled ? "var(--accent)" : "var(--ink-secondary)",
              }}
            >
              <Sparkles className="w-3 h-3 shrink-0" />
              <span className="truncate">
                {liveNotesStatusText
                  ? liveNotesStatusText
                  : liveNotesEnabled
                  ? `Auto-notes (${liveNotesIntervalSecs}s)`
                  : "Auto-notes off"}
              </span>
            </button>
          )}
        </div>

        <div className="flex flex-wrap @[520px]/workspace:flex-nowrap items-center gap-2 min-w-0 max-w-full">
          <select
            value={meeting.templateId}
            onChange={(e) => onUpdateMeeting(meeting.id, { templateId: e.target.value })}
            aria-label="Note template"
            className="min-w-0 max-w-[165px] @[820px]/workspace:max-w-[210px] truncate px-2.5 py-1.5 rounded-lg border text-[13px] cursor-pointer outline-none"
            style={{
              backgroundColor: "var(--bg-surface)",
              borderColor: "var(--border-hairline)",
            }}
          >
            {templates.map((t) => (
              <option key={t.id} value={t.id}>
                {t.name}
              </option>
            ))}
          </select>

          {isEnhancing ? (
            <button
              type="button"
              onClick={onCancelEnhance}
              className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-[13px] font-medium cursor-pointer border transition-opacity hover:opacity-90 whitespace-nowrap shrink-0"
              style={{
                backgroundColor: "var(--recording-subtle)",
                borderColor: "var(--recording)",
                color: "var(--recording)",
              }}
            >
              <Square className="w-3 h-3 fill-current shrink-0" />
              Stop generating
            </button>
          ) : (
            <button
              type="button"
              onClick={() => {
                setViewMode("enhanced");
                onEnhanceNotes(meeting.templateId);
              }}
              className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-[13px] font-medium cursor-pointer transition-opacity hover:opacity-90 whitespace-nowrap shrink-0"
              style={{
                backgroundColor: "var(--accent)",
                color: "var(--accent-ink)",
              }}
            >
              <Sparkles className="w-3.5 h-3.5 shrink-0" />
              Enhance notes
            </button>
          )}

          <button
            type="button"
            onClick={handleCopy}
            title="Copy Markdown"
            className="p-1.5 rounded-lg border cursor-pointer shrink-0"
            style={{
              borderColor: "var(--border-hairline)",
              color: "var(--ink-secondary)",
            }}
          >
            {copied ? <Check className="w-4 h-4" /> : <Copy className="w-4 h-4" />}
          </button>

          <button
            type="button"
            onClick={onExportMarkdown}
            title="Export Markdown file"
            className="p-1.5 rounded-lg border cursor-pointer shrink-0"
            style={{
              borderColor: "var(--border-hairline)",
              color: "var(--ink-secondary)",
            }}
          >
            <Download className="w-4 h-4" />
          </button>

          {!isDrawerOpen && (
            <button
              type="button"
              onClick={onOpenDrawer}
              title="Open transcript & Ask AI"
              className="inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg border text-[13px] cursor-pointer whitespace-nowrap shrink-0"
              style={{
                borderColor: "var(--border-hairline)",
                color: "var(--ink-primary)",
              }}
            >
              <PanelRightOpen className="w-4 h-4 shrink-0" />
              <span className="hidden @[560px]/workspace:inline">Transcript</span>
            </button>
          )}
        </div>
      </header>

      {/* Scrollable Document Area */}
      <div className="flex-1 overflow-y-auto px-4 @[560px]/workspace:px-6 @[760px]/workspace:px-8 py-5 @[760px]/workspace:py-7 pb-28">
        <div
          className={`mx-auto ${viewMode === "split" ? "max-w-[1040px]" : "max-w-[68ch]"}`}
        >
          {/* Editorial Title */}
          <input
            type="text"
            value={title}
            onChange={(e) => handleTitleChange(e.target.value)}
            placeholder="Untitled meeting"
            className="w-full bg-transparent border-none outline-none font-serif-display text-[24px] @[560px]/workspace:text-[32px] font-medium tracking-tight leading-tight mb-2"
            style={{ color: "var(--ink-primary)" }}
          />

          {/* Metadata strip */}
          <div
            className="pb-4 mb-6 border-b space-y-2.5"
            style={{
              color: "var(--ink-secondary)",
              borderColor: "var(--border-hairline)",
            }}
          >
            <div className="flex flex-wrap items-center gap-x-4 gap-y-1.5 text-[13px]">
              <span>
                {new Date(meeting.createdAt).toLocaleDateString(undefined, {
                  weekday: "short",
                  month: "short",
                  day: "numeric",
                  year: "numeric",
                })}
              </span>
              <span>Duration {formatDurationHuman(meeting.durationSecs)}</span>

              <label className="inline-flex items-center gap-1.5 max-w-full">
                <Globe className="w-3.5 h-3.5 shrink-0" />
                <span className="sr-only">Transcript language</span>
                <select
                  value={meeting.language}
                  onChange={(e) => onUpdateMeeting(meeting.id, { language: e.target.value })}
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
                    onUpdateMeeting(meeting.id, { summaryLanguage: e.target.value })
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

            {/* Tags row */}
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
                    onClick={() => handleRemoveTag(tag)}
                    aria-label={`Remove tag ${tag}`}
                    className="p-0.5 rounded-full opacity-60 hover:opacity-100 cursor-pointer"
                    style={{ color: "var(--ink-secondary)" }}
                  >
                    <X className="w-2.5 h-2.5" />
                  </button>
                </span>
              ))}

              {isAddingTag ? (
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
                          handleAddTag(val.slice(0, -1));
                        } else {
                          setTagDraft(val);
                        }
                      }}
                      onKeyDown={(e) => {
                        if (e.key === "Enter") {
                          e.preventDefault();
                          handleAddTag(tagDraft);
                        } else if (e.key === "Escape") {
                          setIsAddingTag(false);
                          setTagDraft("");
                        }
                      }}
                      placeholder="Add tag..."
                      className="w-28 bg-transparent border-none outline-none text-[12px]"
                      style={{ color: "var(--ink-primary)" }}
                    />
                    <button
                      type="button"
                      onClick={() => {
                        if (tagDraft.trim()) handleAddTag(tagDraft);
                        setIsAddingTag(false);
                      }}
                      aria-label="Done adding tags"
                      className="p-0.5 cursor-pointer"
                      style={{ color: "var(--ink-muted)" }}
                    >
                      <Check className="w-3 h-3" />
                    </button>
                  </div>
                  {tagSuggestions.map((sug) => (
                    <button
                      key={sug}
                      type="button"
                      onClick={() => handleAddTag(sug)}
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
          </div>

          {/* Audio Playback Bar */}
          {audioSrc && (
            <AudioPlayerBar
              audioRef={audioRef}
              audioSrc={audioSrc}
              fallbackDurationSecs={meeting.durationSecs}
              onPlaybackUpdate={onPlaybackUpdate}
              onExportAudio={onExportAudio}
            />
          )}

          {/* Note Content Views */}
          {viewMode === "manual" && (
            <div>
              <textarea
                value={manualNotes}
                onChange={(e) => handleManualNotesChange(e.target.value)}
                placeholder="Jot down rough thoughts, names, or key bullets during the meeting...&#10;&#10;When the call wraps up, click Enhance notes to weave your notes together with the diarized transcript."
                rows={18}
                className="w-full bg-transparent border-none outline-none resize-none text-[15.5px] leading-[1.75]"
                style={{ color: "var(--ink-primary)" }}
              />
            </div>
          )}

          {viewMode === "enhanced" && (
            <div>
              {!renderedEnhanced.trim() && !isEnhancing ? (
                <div
                  className="py-10 px-6 rounded-xl border text-center space-y-3"
                  style={{
                    backgroundColor: "var(--bg-sidebar)",
                    borderColor: "var(--border-hairline)",
                  }}
                >
                  <p className="text-[15px] font-medium m-0">No enhanced notes yet</p>
                  <p
                    className="text-[13.5px] max-w-md mx-auto m-0"
                    style={{ color: "var(--ink-secondary)" }}
                  >
                    Jot rough bullets in <strong>My notes</strong> while talking, or click{" "}
                    <strong>Enhance notes</strong> once you have a transcript to generate structured notes.
                  </p>
                  <div className="pt-2 flex flex-wrap items-center justify-center gap-2">
                    <button
                      type="button"
                      onClick={() => setViewMode("manual")}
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
                      onClick={() => onEnhanceNotes(meeting.templateId)}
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
              ) : (
                <div>
                  {!isEnhancing && (
                    <div className="flex justify-end mb-2">
                      <button
                        type="button"
                        onClick={() => {
                          if (editingEnhanced) {
                            editingEnhancedRef.current = false;
                            dirtyRef.current.enhanced = false;
                            void onUpdateMeeting(meeting.id, { enhancedNotes });
                          } else {
                            editingEnhancedRef.current = true;
                          }
                          setEditingEnhanced(!editingEnhanced);
                        }}
                        className="inline-flex items-center gap-1.5 text-[12.5px] px-2.5 py-1 rounded-md border cursor-pointer"
                        style={{
                          borderColor: "var(--border-hairline)",
                          color: "var(--ink-secondary)",
                        }}
                      >
                        <Edit3 className="w-3.5 h-3.5" />
                        {editingEnhanced ? "Done editing" : "Edit Markdown"}
                      </button>
                    </div>
                  )}
                  {editingEnhanced && !isEnhancing ? (
                    <textarea
                      value={enhancedNotes}
                      onChange={(e) => handleEnhancedNotesChange(e.target.value)}
                      rows={20}
                      className="w-full p-4 rounded-xl border outline-none text-[14.5px] leading-relaxed font-mono-time"
                      style={{
                        backgroundColor: "var(--bg-surface)",
                        borderColor: "var(--border-hairline)",
                      }}
                    />
                  ) : (
                    <MarkdownWithTimestamps
                      content={renderedEnhanced}
                      onTimestampClick={onJumpToTimestamp}
                      className="folio-markdown"
                    />
                  )}
                </div>
              )}
            </div>
          )}

          {viewMode === "split" && (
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
                <textarea
                  value={manualNotes}
                  onChange={(e) => handleManualNotesChange(e.target.value)}
                  placeholder="Jot down rough thoughts..."
                  rows={20}
                  className="w-full bg-transparent border-none outline-none resize-none text-[14.5px] leading-relaxed"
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
          )}
        </div>
      </div>
    </main>
  );
};
