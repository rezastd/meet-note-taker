import React, { useEffect, useRef, useState } from "react";
import {
  Bookmark,
  ExternalLink,
  GripVertical,
  Mic,
  Pause,
  PenLine,
  Play,
  Send,
  Square,
  Volume2,
  X,
} from "lucide-react";
import { api, isTauriEnv, listenEvent } from "../lib";
import type { AudioLevelPayload } from "../types";

function formatClock(secs: number): string {
  const safe = Math.max(0, Math.floor(secs));
  const h = Math.floor(safe / 3600);
  const m = Math.floor((safe % 3600) / 60);
  const s = safe % 60;
  const pad = (n: number) => String(n).padStart(2, "0");
  return h > 0 ? `${pad(h)}:${pad(m)}:${pad(s)}` : `${pad(m)}:${pad(s)}`;
}

const MiniLevels: React.FC<{ mic: number; system: number; paused: boolean }> = ({
  mic,
  system,
  paused,
}) => {
  const renderBar = (level: number) => {
    const pct = paused ? 8 : Math.min(100, Math.max(10, Math.round(level * 140)));
    return (
      <span
        className="w-4 h-1.5 rounded-full overflow-hidden inline-block"
        style={{ backgroundColor: "var(--border-hairline)" }}
      >
        <span
          className="block h-full rounded-full transition-all duration-75"
          style={{
            width: `${pct}%`,
            backgroundColor: paused ? "var(--ink-muted)" : "var(--accent)",
          }}
        />
      </span>
    );
  };
  return (
    <div className="flex flex-col gap-1 shrink-0" aria-hidden="true">
      <div className="flex items-center gap-1">
        <Mic className="w-2.5 h-2.5" style={{ color: "var(--ink-muted)" }} />
        {renderBar(mic)}
      </div>
      <div className="flex items-center gap-1">
        <Volume2 className="w-2.5 h-2.5" style={{ color: "var(--ink-muted)" }} />
        {renderBar(system)}
      </div>
    </div>
  );
};

export const CallPillApp: React.FC = () => {
  const [elapsedSecs, setElapsedSecs] = useState(0);
  const [micLevel, setMicLevel] = useState(0);
  const [systemLevel, setSystemLevel] = useState(0);
  const [isPaused, setIsPaused] = useState(false);
  const [isStopping, setIsStopping] = useState(false);
  const [bookmarkFlash, setBookmarkFlash] = useState(false);
  const [jotOpen, setJotOpen] = useState(false);
  const [jotText, setJotText] = useState("");
  const [jotBusy, setJotBusy] = useState(false);
  const [statusNote, setStatusNote] = useState<string | null>(null);

  const jotInputRef = useRef<HTMLInputElement | null>(null);

  useEffect(() => {
    void api
      .getRecordingStatus()
      .then((st) => setIsPaused(st.isPaused))
      .catch(() => {});

    let cancelled = false;
    const unlisteners: Array<() => void> = [];
    const track = (p: Promise<() => void>) => {
      void p.then((u) => {
        if (cancelled) u();
        else unlisteners.push(u);
      });
    };

    track(
      listenEvent<AudioLevelPayload>("audio-level", (p) => {
        if (cancelled) return;
        setElapsedSecs(p.elapsedSecs);
        setMicLevel(p.micLevel);
        setSystemLevel(p.systemLevel);
        setIsPaused(p.isPaused);
      })
    );
    track(
      listenEvent<boolean>("recording-paused-changed", (paused) => {
        if (!cancelled) setIsPaused(paused);
      })
    );
    track(
      listenEvent<boolean>("recording-state-changed", (rec) => {
        if (!cancelled && !rec) {
          setIsStopping(false);
          setJotOpen(false);
          setJotText("");
        }
      })
    );

    return () => {
      cancelled = true;
      unlisteners.forEach((fn) => fn());
    };
  }, []);

  useEffect(() => {
    if (!jotOpen) return;
    const timer = window.setTimeout(() => jotInputRef.current?.focus(), 40);
    return () => window.clearTimeout(timer);
  }, [jotOpen]);

  const flashStatus = (msg: string) => {
    setStatusNote(msg);
    window.setTimeout(() => {
      setStatusNote((cur) => (cur === msg ? null : cur));
    }, 1500);
  };

  const handleTogglePause = async () => {
    if (isStopping) return;
    try {
      const next = isPaused ? await api.resumeRecording() : await api.pauseRecording();
      setIsPaused(next.isPaused);
    } catch {
      flashStatus("Error");
    }
  };

  const handleBookmark = async () => {
    if (isStopping) return;
    try {
      await api.addMeetingBookmark();
      setBookmarkFlash(true);
      flashStatus("Saved ★");
      window.setTimeout(() => setBookmarkFlash(false), 900);
    } catch {
      flashStatus("Error");
    }
  };

  const handleToggleJot = async () => {
    const next = !jotOpen;
    setJotOpen(next);
    try {
      await api.setCallPillExpanded(next);
    } catch {
      // Non-fatal in browser preview.
    }
  };

  const handleSubmitJot = async (e?: React.FormEvent) => {
    e?.preventDefault();
    const trimmed = jotText.trim();
    if (!trimmed || jotBusy) return;
    setJotBusy(true);
    try {
      await api.appendRecordingQuickNote(trimmed);
      setJotText("");
      flashStatus("Added note");
    } catch {
      flashStatus("Error");
    } finally {
      setJotBusy(false);
    }
  };

  const handleStop = async () => {
    if (isStopping) return;
    setIsStopping(true);
    try {
      await api.stopRecording(true);
      await api.showMainWindow();
    } catch {
      setIsStopping(false);
      flashStatus("Error");
    }
  };

  const handleDragStart = (e: React.MouseEvent) => {
    if (!isTauriEnv()) return;
    if ((e.target as HTMLElement).closest("button, input")) return;
    void import("@tauri-apps/api/window")
      .then(({ getCurrentWindow }) => getCurrentWindow().startDragging())
      .catch(() => {});
  };

  return (
    <div className="w-screen h-screen flex items-center justify-center p-1 select-none bg-transparent">
      <div
        className="w-full h-full flex flex-col justify-between rounded-2xl border backdrop-blur-md overflow-hidden"
        style={{
          backgroundColor: "var(--bg-elevated)",
          borderColor: isPaused ? "var(--warning)" : "var(--recording)",
          boxShadow: "var(--shadow-bar)",
        }}
      >
        <div
          data-tauri-drag-region
          onMouseDown={handleDragStart}
          className="h-[50px] px-2.5 flex items-center justify-between gap-2 shrink-0 cursor-grab active:cursor-grabbing"
        >
          <div className="flex items-center gap-1.5 min-w-0" data-tauri-drag-region>
            <GripVertical className="w-3.5 h-3.5 shrink-0" style={{ color: "var(--ink-muted)" }} />
            <span
              className={`w-2 h-2 rounded-full shrink-0 ${isPaused ? "" : "animate-pulse"}`}
              style={{ backgroundColor: isPaused ? "var(--warning)" : "var(--recording)" }}
            />
            <span className="font-mono-time text-[12.5px] font-medium shrink-0">
              {statusNote ?? formatClock(elapsedSecs)}
            </span>
            <MiniLevels mic={micLevel} system={systemLevel} paused={isPaused} />
          </div>

          <div className="flex items-center gap-1 shrink-0">
            <button
              type="button"
              onClick={() => void handleTogglePause()}
              disabled={isStopping}
              aria-label={isPaused ? "Resume recording" : "Pause recording"}
              title={isPaused ? "Resume recording" : "Pause recording"}
              className="w-7 h-7 rounded-full border inline-flex items-center justify-center cursor-pointer disabled:opacity-50"
              style={{
                backgroundColor: isPaused ? "var(--accent-subtle)" : "var(--bg-surface)",
                borderColor: isPaused ? "var(--accent)" : "var(--border-hairline)",
                color: isPaused ? "var(--accent)" : "var(--ink-primary)",
              }}
            >
              {isPaused ? <Play className="w-3.5 h-3.5 fill-current" /> : <Pause className="w-3.5 h-3.5" />}
            </button>

            <button
              type="button"
              onClick={() => void handleBookmark()}
              disabled={isStopping}
              aria-label="Bookmark key moment"
              title="Bookmark key moment"
              className="w-7 h-7 rounded-full border inline-flex items-center justify-center cursor-pointer disabled:opacity-50"
              style={{
                backgroundColor: bookmarkFlash ? "var(--warning-subtle)" : "var(--bg-surface)",
                borderColor: bookmarkFlash ? "var(--warning)" : "var(--border-hairline)",
                color: bookmarkFlash ? "var(--warning)" : "var(--accent)",
              }}
            >
              <Bookmark className={`w-3.5 h-3.5 ${bookmarkFlash ? "fill-current" : ""}`} />
            </button>

            <button
              type="button"
              onClick={() => void handleToggleJot()}
              aria-label="Quick jot note"
              aria-expanded={jotOpen}
              title="Quick jot note"
              className="w-7 h-7 rounded-full border inline-flex items-center justify-center cursor-pointer"
              style={{
                backgroundColor: jotOpen ? "var(--accent-subtle)" : "var(--bg-surface)",
                borderColor: jotOpen ? "var(--accent)" : "var(--border-hairline)",
                color: jotOpen ? "var(--accent)" : "var(--ink-secondary)",
              }}
            >
              {jotOpen ? <X className="w-3.5 h-3.5" /> : <PenLine className="w-3.5 h-3.5" />}
            </button>

            <button
              type="button"
              onClick={() => void api.showMainWindow()}
              aria-label="Open Folio window"
              title="Open Folio window"
              className="w-7 h-7 rounded-full border inline-flex items-center justify-center cursor-pointer"
              style={{
                backgroundColor: "var(--bg-surface)",
                borderColor: "var(--border-hairline)",
                color: "var(--ink-secondary)",
              }}
            >
              <ExternalLink className="w-3.5 h-3.5" />
            </button>

            <button
              type="button"
              onClick={() => void handleStop()}
              disabled={isStopping}
              aria-label="Stop recording"
              title="Stop recording"
              className="w-7 h-7 rounded-full inline-flex items-center justify-center cursor-pointer disabled:opacity-50"
              style={{
                backgroundColor: "var(--recording)",
                color: "#FFFFFF",
              }}
            >
              <Square className="w-3 h-3 fill-current" />
            </button>
          </div>
        </div>

        {jotOpen && (
          <form
            onSubmit={(e) => void handleSubmitJot(e)}
            className="px-2.5 pb-2.5 pt-1.5 border-t flex items-center gap-1.5 shrink-0"
            style={{ borderColor: "var(--border-hairline)" }}
          >
            <input
              ref={jotInputRef}
              type="text"
              value={jotText}
              onChange={(e) => setJotText(e.target.value)}
              onKeyDown={(e) => {
                if (e.nativeEvent.isComposing || e.keyCode === 229) return;
                if (e.key === "Escape") {
                  e.preventDefault();
                  void handleToggleJot();
                } else if (e.key === "Enter") {
                  e.preventDefault();
                  void handleSubmitJot();
                }
              }}
              placeholder="Quick note appended to this meeting..."
              aria-label="Quick jot note input"
              className="flex-1 min-w-0 px-2.5 py-1.5 rounded-lg border text-[12.5px] outline-none"
              style={{
                backgroundColor: "var(--bg-surface)",
                borderColor: "var(--border-hairline)",
                color: "var(--ink-primary)",
              }}
            />
            <button
              type="submit"
              disabled={!jotText.trim() || jotBusy}
              aria-label="Save quick note"
              className="px-2.5 py-1.5 rounded-lg inline-flex items-center justify-center cursor-pointer disabled:opacity-40"
              style={{
                backgroundColor: "var(--accent)",
                color: "var(--accent-ink)",
              }}
            >
              <Send className="w-3.5 h-3.5" />
            </button>
          </form>
        )}
      </div>
    </div>
  );
};
