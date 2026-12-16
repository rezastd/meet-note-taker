import React, { useEffect, useState } from "react";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import {
  Check,
  Copy,
  Download,
  Edit3,
  Globe,
  Lock,
  PanelRightOpen,
  Sparkles,
  Unlock,
} from "lucide-react";
import type { MeetingDetail, Template } from "../types";
import { api } from "../lib/tauri";

interface MeetingWorkspaceProps {
  meeting: MeetingDetail;
  templates: Template[];
  isDrawerOpen: boolean;
  onOpenDrawer: () => void;
  onUpdateMeeting: (patch: {
    title?: string;
    manualNotes?: string;
    enhancedNotes?: string;
    localOnly?: boolean;
    language?: string;
    summaryLanguage?: string;
    templateId?: string;
  }) => Promise<void>;
  onEnhanceNotes: (templateId: string) => Promise<void>;
  isEnhancing: boolean;
  enhanceStreamText: string;
  liveNotesEnabled: boolean;
  liveNotesIntervalSecs: number;
  liveNotesStatusText: string | null;
  liveNotesStreamText: string;
  onToggleLiveNotes: () => Promise<void>;
  onCopyMarkdown: () => Promise<void>;
  onExportMarkdown: () => Promise<void>;
  audioRef: React.RefObject<HTMLAudioElement | null>;
}

const LANGUAGES = [
  { code: "auto", label: "Auto-detect" },
  { code: "en", label: "English" },
  { code: "vi", label: "Vietnamese" },
  { code: "es", label: "Spanish" },
  { code: "fr", label: "French" },
  { code: "de", label: "German" },
  { code: "ja", label: "Japanese" },
  { code: "ko", label: "Korean" },
  { code: "zh", label: "Chinese" },
];

const SUMMARY_LANGUAGES = [
  { code: "same", label: "Match transcript" },
  { code: "English", label: "English" },
  { code: "Vietnamese", label: "Vietnamese" },
  { code: "Spanish", label: "Spanish" },
  { code: "French", label: "French" },
  { code: "German", label: "German" },
  { code: "Japanese", label: "Japanese" },
  { code: "Korean", label: "Korean" },
  { code: "Chinese", label: "Chinese" },
];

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
  isDrawerOpen,
  onOpenDrawer,
  onUpdateMeeting,
  onEnhanceNotes,
  isEnhancing,
  enhanceStreamText,
  liveNotesEnabled,
  liveNotesIntervalSecs,
  liveNotesStatusText,
  liveNotesStreamText,
  onToggleLiveNotes,
  onCopyMarkdown,
  onExportMarkdown,
  audioRef,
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

  useEffect(() => {
    setTitle(meeting.title);
    setManualNotes(meeting.manualNotes);
    setEnhancedNotes(meeting.enhancedNotes);
    setEditingEnhanced(false);
    setViewMode(
      meeting.status === "recording"
        ? "manual"
        : meeting.enhancedNotes.trim()
        ? "enhanced"
        : "manual"
    );
  }, [meeting.id]);

  // Keep enhanced notes synced when AI finishes
  useEffect(() => {
    setEnhancedNotes(meeting.enhancedNotes);
    if (meeting.enhancedNotes.trim() && viewMode === "manual" && meeting.status !== "recording") {
      setViewMode("enhanced");
    }
  }, [meeting.enhancedNotes]);

  // Debounced autosave for manual notes & title
  useEffect(() => {
    if (manualNotes === meeting.manualNotes) return;
    const t = setTimeout(() => {
      onUpdateMeeting({ manualNotes });
    }, 500);
    return () => clearTimeout(t);
  }, [manualNotes]);

  useEffect(() => {
    if (title === meeting.title) return;
    const t = setTimeout(() => {
      if (title.trim()) onUpdateMeeting({ title: title.trim() });
    }, 500);
    return () => clearTimeout(t);
  }, [title]);

  useEffect(() => {
    let cancelled = false;
    if (!meeting.audioPath || meeting.status === "recording") {
      setAudioSrc(null);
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

  return (
    <main className="flex-1 h-full flex flex-col min-w-0 overflow-hidden">
      {/* Top toolbar */}
      <header
        className="px-6 py-3 border-b flex items-center justify-between gap-4 shrink-0"
        style={{ borderColor: "var(--border-hairline)" }}
      >
        <div className="flex items-center gap-3 min-w-0">
          {/* Mode segmented control */}
          <div
            className="inline-flex items-center p-0.5 rounded-lg border"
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
                className="px-3 py-1 rounded-md text-[13px] font-medium cursor-pointer transition-colors"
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
            onClick={() => onUpdateMeeting({ localOnly: !meeting.localOnly })}
            title={
              meeting.localOnly
                ? "This meeting is locked to local models only"
                : "Click to lock this meeting to local-only processing"
            }
            className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-full text-[12px] border cursor-pointer transition-colors"
            style={{
              backgroundColor: meeting.localOnly ? "var(--accent-subtle)" : "transparent",
              borderColor: meeting.localOnly ? "var(--accent)" : "var(--border-hairline)",
              color: meeting.localOnly ? "var(--accent)" : "var(--ink-secondary)",
            }}
          >
            {meeting.localOnly ? <Lock className="w-3 h-3" /> : <Unlock className="w-3 h-3" />}
            {meeting.localOnly ? "Local only" : "Hybrid allowed"}
          </button>

          {meeting.status === "recording" && (
            <button
              type="button"
              onClick={onToggleLiveNotes}
              title="Toggle near-realtime automatic note updates while recording"
              className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-full text-[12px] border cursor-pointer transition-colors"
              style={{
                backgroundColor: liveNotesEnabled ? "var(--accent-subtle)" : "transparent",
                borderColor: liveNotesEnabled ? "var(--accent)" : "var(--border-hairline)",
                color: liveNotesEnabled ? "var(--accent)" : "var(--ink-secondary)",
              }}
            >
              <Sparkles className="w-3 h-3" />
              {liveNotesStatusText
                ? liveNotesStatusText
                : liveNotesEnabled
                ? `Auto-notes (${liveNotesIntervalSecs}s)`
                : "Auto-notes off"}
            </button>
          )}
        </div>

        <div className="flex items-center gap-2 shrink-0">
          <select
            value={meeting.templateId}
            onChange={(e) => onUpdateMeeting({ templateId: e.target.value })}
            aria-label="Note template"
            className="px-2.5 py-1.5 rounded-lg border text-[13px] cursor-pointer outline-none"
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

          <button
            type="button"
            onClick={() => {
              setViewMode("enhanced");
              onEnhanceNotes(meeting.templateId);
            }}
            disabled={isEnhancing}
            className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-[13px] font-medium cursor-pointer disabled:opacity-60 transition-opacity"
            style={{
              backgroundColor: "var(--accent)",
              color: "var(--accent-ink)",
            }}
          >
            <Sparkles className={`w-3.5 h-3.5 ${isEnhancing ? "animate-spin" : ""}`} />
            {isEnhancing ? "Enhancing..." : "Enhance notes"}
          </button>

          <button
            type="button"
            onClick={handleCopy}
            title="Copy Markdown"
            className="p-1.5 rounded-lg border cursor-pointer"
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
            className="p-1.5 rounded-lg border cursor-pointer"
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
              className="inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg border text-[13px] cursor-pointer"
              style={{
                borderColor: "var(--border-hairline)",
                color: "var(--ink-primary)",
              }}
            >
              <PanelRightOpen className="w-4 h-4" />
              Transcript
            </button>
          )}
        </div>
      </header>

      {/* Scrollable Document Area */}
      <div className="flex-1 overflow-y-auto px-8 py-7 pb-28">
        <div
          className={`mx-auto ${viewMode === "split" ? "max-w-[1040px]" : "max-w-[68ch]"}`}
        >
          {/* Editorial Title */}
          <input
            type="text"
            value={title}
            onChange={(e) => setTitle(e.target.value)}
            placeholder="Untitled meeting"
            className="w-full bg-transparent border-none outline-none font-serif-display text-[32px] font-medium tracking-tight leading-tight mb-2"
            style={{ color: "var(--ink-primary)" }}
          />

          {/* Metadata strip */}
          <div
            className="flex flex-wrap items-center gap-4 text-[13px] pb-5 mb-6 border-b"
            style={{
              color: "var(--ink-secondary)",
              borderColor: "var(--border-hairline)",
            }}
          >
            <span>
              {new Date(meeting.createdAt).toLocaleDateString(undefined, {
                weekday: "short",
                month: "short",
                day: "numeric",
                year: "numeric",
              })}
            </span>
            <span>Duration {formatDurationHuman(meeting.durationSecs)}</span>

            <label className="inline-flex items-center gap-1.5">
              <Globe className="w-3.5 h-3.5" />
              <span className="sr-only">Transcript language</span>
              <select
                value={meeting.language}
                onChange={(e) => onUpdateMeeting({ language: e.target.value })}
                className="bg-transparent border-none outline-none cursor-pointer text-[13px]"
                style={{ color: "var(--ink-secondary)" }}
                title="Spoken language"
              >
                {LANGUAGES.map((l) => (
                  <option key={l.code} value={l.code}>
                    Audio: {l.label}
                  </option>
                ))}
              </select>
            </label>

            <label className="inline-flex items-center gap-1.5">
              <select
                value={meeting.summaryLanguage}
                onChange={(e) => onUpdateMeeting({ summaryLanguage: e.target.value })}
                className="bg-transparent border-none outline-none cursor-pointer text-[13px]"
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

          {/* Audio Playback Bar */}
          {audioSrc && (
            <div
              className="mb-6 px-3.5 py-2 rounded-xl border flex items-center gap-3"
              style={{
                backgroundColor: "var(--bg-sidebar)",
                borderColor: "var(--border-hairline)",
              }}
            >
              <audio
                key={audioSrc}
                ref={audioRef}
                controls
                preload="metadata"
                src={audioSrc}
                className="w-full h-8"
              />
            </div>
          )}

          {/* Note Content Views */}
          {viewMode === "manual" && (
            <div>
              <textarea
                value={manualNotes}
                onChange={(e) => setManualNotes(e.target.value)}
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
                  <div className="pt-2 flex items-center justify-center gap-2">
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
                  <div className="flex justify-end mb-2">
                    <button
                      type="button"
                      onClick={() => {
                        if (editingEnhanced) {
                          onUpdateMeeting({ enhancedNotes });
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
                  {editingEnhanced ? (
                    <textarea
                      value={enhancedNotes}
                      onChange={(e) => setEnhancedNotes(e.target.value)}
                      rows={20}
                      className="w-full p-4 rounded-xl border outline-none text-[14.5px] leading-relaxed font-mono-time"
                      style={{
                        backgroundColor: "var(--bg-surface)",
                        borderColor: "var(--border-hairline)",
                      }}
                    />
                  ) : (
                    <div className="folio-markdown">
                      <ReactMarkdown remarkPlugins={[remarkGfm]}>
                        {renderedEnhanced}
                      </ReactMarkdown>
                    </div>
                  )}
                </div>
              )}
            </div>
          )}

          {viewMode === "split" && (
            <div className="grid grid-cols-1 md:grid-cols-2 gap-8">
              <div>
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
                  onChange={(e) => setManualNotes(e.target.value)}
                  placeholder="Jot down rough thoughts..."
                  rows={20}
                  className="w-full bg-transparent border-none outline-none resize-none text-[14.5px] leading-relaxed"
                />
              </div>
              <div>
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
                  <div className="folio-markdown text-[14.5px]">
                    <ReactMarkdown remarkPlugins={[remarkGfm]}>
                      {renderedEnhanced}
                    </ReactMarkdown>
                  </div>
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
