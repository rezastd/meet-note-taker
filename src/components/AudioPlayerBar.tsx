import React, { useEffect, useMemo, useState } from "react";
import { Download, Pause, Play, RotateCcw, RotateCw, Star } from "lucide-react";
import type { MeetingBookmark, Speaker, TranscriptSegment } from "../types";

interface AudioPlayerBarProps {
  audioRef: React.RefObject<HTMLAudioElement | null>;
  audioSrc: string;
  fallbackDurationSecs: number;
  bookmarks?: MeetingBookmark[];
  segments?: TranscriptSegment[];
  speakers?: Speaker[];
  onPlaybackUpdate: (currentTimeMs: number, isPlaying: boolean) => void;
  onExportAudio?: () => void;
  onAddBookmark?: (timestampMs: number) => void;
}

const SPEED_OPTIONS = [0.5, 0.75, 1, 1.25, 1.5, 1.75, 2];
const RATE_STORAGE_KEY = "folio.playbackRate";

function readInitialRate(): number {
  try {
    const raw = localStorage.getItem(RATE_STORAGE_KEY);
    if (raw) {
      const parsed = Number(raw);
      if (SPEED_OPTIONS.includes(parsed)) return parsed;
    }
  } catch {
    // ignore storage errors
  }
  return 1;
}

function formatPlaybackTime(secs: number): string {
  const safe = Math.max(0, Math.floor(secs));
  const h = Math.floor(safe / 3600);
  const m = Math.floor((safe % 3600) / 60);
  const s = safe % 60;
  const pad = (n: number) => String(n).padStart(2, "0");
  return h > 0 ? `${h}:${pad(m)}:${pad(s)}` : `${pad(m)}:${pad(s)}`;
}

interface TimelineSpan {
  key: string;
  leftPct: number;
  widthPct: number;
  color: string;
}

function buildTimelineSpans(
  segments: TranscriptSegment[],
  speakers: Speaker[],
  maxRangeSecs: number
): TimelineSpan[] {
  if (segments.length === 0 || maxRangeSecs <= 0) return [];
  const totalMs = maxRangeSecs * 1000;
  const colorByKey = new Map(speakers.map((s) => [s.speakerKey, s.color]));
  const ordered = [...segments].sort((a, b) => a.startMs - b.startMs);

  const coalesced: Array<{ speakerKey: string; startMs: number; endMs: number }> = [];
  for (const seg of ordered) {
    const startMs = Math.max(0, seg.startMs);
    const endMs = Math.max(startMs + 300, seg.endMs);
    const prev = coalesced[coalesced.length - 1];
    if (prev && prev.speakerKey === seg.speakerKey && startMs - prev.endMs <= 600) {
      prev.endMs = Math.max(prev.endMs, endMs);
    } else {
      coalesced.push({ speakerKey: seg.speakerKey, startMs, endMs });
    }
  }

  return coalesced.map((span, idx) => {
    const leftPct = Math.min(100, Math.max(0, (span.startMs / totalMs) * 100));
    const rightPct = Math.min(100, Math.max(leftPct + 0.35, (span.endMs / totalMs) * 100));
    return {
      key: `${span.speakerKey}-${span.startMs}-${idx}`,
      leftPct,
      widthPct: Math.min(100 - leftPct, rightPct - leftPct),
      color: colorByKey.get(span.speakerKey) ?? "var(--accent)",
    };
  });
}

export const AudioPlayerBar: React.FC<AudioPlayerBarProps> = ({
  audioRef,
  audioSrc,
  fallbackDurationSecs,
  bookmarks = [],
  segments = [],
  speakers = [],
  onPlaybackUpdate,
  onExportAudio,
  onAddBookmark,
}) => {
  const [isPlaying, setIsPlaying] = useState(false);
  const [currentSecs, setCurrentSecs] = useState(0);
  const [durationSecs, setDurationSecs] = useState(Math.max(0, fallbackDurationSecs));
  const [playbackRate, setPlaybackRate] = useState<number>(readInitialRate);

  useEffect(() => {
    setIsPlaying(false);
    setCurrentSecs(0);
    setDurationSecs(Math.max(0, fallbackDurationSecs));
    onPlaybackUpdate(0, false);
  }, [audioSrc]);

  useEffect(() => {
    if (fallbackDurationSecs > 0 && durationSecs === 0) {
      setDurationSecs(fallbackDurationSecs);
    }
  }, [fallbackDurationSecs, durationSecs]);

  const syncRate = () => {
    if (audioRef.current) {
      audioRef.current.playbackRate = playbackRate;
    }
  };

  useEffect(() => {
    syncRate();
    try {
      localStorage.setItem(RATE_STORAGE_KEY, String(playbackRate));
    } catch {
      // ignore storage errors
    }
  }, [playbackRate]);

  const togglePlay = () => {
    const el = audioRef.current;
    if (!el) return;
    if (el.paused) {
      syncRate();
      el.play()?.catch(() => {});
    } else {
      el.pause();
    }
  };

  const skipBy = (deltaSecs: number) => {
    const el = audioRef.current;
    if (!el) return;
    const maxDur = Number.isFinite(el.duration) && el.duration > 0 ? el.duration : durationSecs;
    const next = Math.max(0, Math.min(maxDur || Infinity, el.currentTime + deltaSecs));
    el.currentTime = next;
    setCurrentSecs(next);
    onPlaybackUpdate(next * 1000, !el.paused);
  };

  const stepRate = (delta: -1 | 1) => {
    setPlaybackRate((cur) => {
      const idx = SPEED_OPTIONS.indexOf(cur);
      const nextIdx = Math.min(
        SPEED_OPTIONS.length - 1,
        Math.max(0, (idx === -1 ? 2 : idx) + delta)
      );
      return SPEED_OPTIONS[nextIdx];
    });
  };

  const handleSeek = (e: React.ChangeEvent<HTMLInputElement>) => {
    const next = Number(e.target.value);
    setCurrentSecs(next);
    if (audioRef.current) {
      audioRef.current.currentTime = next;
      onPlaybackUpdate(next * 1000, !audioRef.current.paused);
    }
  };

  const handleContainerKeyDown = (e: React.KeyboardEvent<HTMLDivElement>) => {
    const target = e.target as HTMLElement | null;
    const tag = target?.tagName;
    if (e.key === "[") {
      e.preventDefault();
      stepRate(-1);
    } else if (e.key === "]") {
      e.preventDefault();
      stepRate(1);
    } else if (e.key === " " && tag !== "BUTTON" && tag !== "SELECT") {
      e.preventDefault();
      togglePlay();
    } else if (e.key === "ArrowLeft" && tag !== "INPUT" && tag !== "SELECT") {
      e.preventDefault();
      skipBy(-5);
    } else if (e.key === "ArrowRight" && tag !== "INPUT" && tag !== "SELECT") {
      e.preventDefault();
      skipBy(5);
    }
  };

  const maxRange = Math.max(durationSecs, currentSecs, 0.1);
  const timelineSpans = useMemo(
    () => buildTimelineSpans(segments, speakers, maxRange),
    [segments, speakers, maxRange]
  );

  return (
    <div
      role="region"
      aria-label="Audio playback controls"
      onKeyDown={handleContainerKeyDown}
      className="mb-6 px-2.5 @[520px]/workspace:px-3.5 py-2 rounded-xl border flex items-center gap-2 @[520px]/workspace:gap-3 min-w-0"
      style={{
        backgroundColor: "var(--bg-sidebar)",
        borderColor: "var(--border-hairline)",
      }}
    >
      <audio
        key={audioSrc}
        ref={audioRef}
        src={audioSrc}
        preload="metadata"
        className="hidden"
        onLoadedMetadata={(e) => {
          const el = e.currentTarget;
          if (Number.isFinite(el.duration) && el.duration > 0) {
            setDurationSecs(el.duration);
          }
          el.playbackRate = playbackRate;
        }}
        onTimeUpdate={(e) => {
          const el = e.currentTarget;
          setCurrentSecs(el.currentTime);
          onPlaybackUpdate(el.currentTime * 1000, !el.paused);
        }}
        onPlay={(e) => {
          e.currentTarget.playbackRate = playbackRate;
          setIsPlaying(true);
          onPlaybackUpdate(e.currentTarget.currentTime * 1000, true);
        }}
        onPause={(e) => {
          setIsPlaying(false);
          onPlaybackUpdate(e.currentTarget.currentTime * 1000, false);
        }}
        onEnded={(e) => {
          setIsPlaying(false);
          onPlaybackUpdate(e.currentTarget.currentTime * 1000, false);
        }}
        onSeeked={(e) => {
          const el = e.currentTarget;
          setCurrentSecs(el.currentTime);
          onPlaybackUpdate(el.currentTime * 1000, !el.paused);
        }}
      />

      <button
        type="button"
        onClick={togglePlay}
        aria-label={isPlaying ? "Pause audio" : "Play audio"}
        className="w-7 h-7 rounded-full flex items-center justify-center shrink-0 cursor-pointer transition-opacity hover:opacity-90"
        style={{
          backgroundColor: "var(--accent)",
          color: "var(--accent-ink)",
        }}
      >
        {isPlaying ? <Pause className="w-3.5 h-3.5" /> : <Play className="w-3.5 h-3.5 ml-0.5" />}
      </button>

      <div className="flex items-center gap-0.5 shrink-0">
        <button
          type="button"
          onClick={() => skipBy(-10)}
          title="Back 10 seconds"
          aria-label="Back 10 seconds"
          className="p-1 rounded-md cursor-pointer transition-colors"
          style={{ color: "var(--ink-secondary)" }}
        >
          <RotateCcw className="w-3.5 h-3.5" />
        </button>
        <button
          type="button"
          onClick={() => skipBy(10)}
          title="Forward 10 seconds"
          aria-label="Forward 10 seconds"
          className="p-1 rounded-md cursor-pointer transition-colors"
          style={{ color: "var(--ink-secondary)" }}
        >
          <RotateCw className="w-3.5 h-3.5" />
        </button>
      </div>

      <span className="font-mono-time text-[11.5px] shrink-0" style={{ color: "var(--ink-secondary)" }}>
        {formatPlaybackTime(currentSecs)}
      </span>

      <div className="relative flex-1 min-w-0 flex items-center h-6">
        {timelineSpans.length > 0 && (
          <div
            aria-hidden="true"
            data-testid="speaker-timeline"
            className="pointer-events-none absolute inset-x-0 top-1/2 -translate-y-1/2 h-2 rounded-full overflow-hidden"
            style={{ backgroundColor: "var(--border-hairline)" }}
          >
            {timelineSpans.map((span) => (
              <span
                key={span.key}
                data-speaker-span="true"
                className="absolute inset-y-0 opacity-65"
                style={{
                  left: `${span.leftPct}%`,
                  width: `${span.widthPct}%`,
                  backgroundColor: span.color,
                }}
              />
            ))}
          </div>
        )}
        <input
          type="range"
          min={0}
          max={maxRange}
          step={0.1}
          value={Math.min(currentSecs, maxRange)}
          onChange={handleSeek}
          aria-label="Seek recording"
          aria-valuetext={`${formatPlaybackTime(currentSecs)} of ${formatPlaybackTime(durationSecs)}`}
          className={`relative z-10 w-full h-1.5 cursor-pointer accent-[var(--accent)] focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[var(--accent)] rounded-full ${
            timelineSpans.length > 0 ? "folio-timeline-range" : ""
          }`}
        />
        {durationSecs > 0 &&
          bookmarks.map((b) => {
            const pct = Math.min(100, Math.max(0, (b.timestampMs / 1000 / maxRange) * 100));
            const tsLabel = formatPlaybackTime(b.timestampMs / 1000);
            const title = `★ [${tsLabel}]${b.label ? ` ${b.label}` : ""}`;
            return (
              <button
                key={b.id}
                type="button"
                title={title}
                aria-label={`Jump to bookmark ${title}`}
                onClick={() => {
                  const target = Math.max(0, b.timestampMs / 1000);
                  setCurrentSecs(target);
                  if (audioRef.current) {
                    audioRef.current.currentTime = target;
                    onPlaybackUpdate(target * 1000, !audioRef.current.paused);
                    audioRef.current.play()?.catch(() => {});
                  }
                }}
                className="absolute z-20 top-1/2 -translate-x-1/2 -translate-y-1/2 w-2.5 h-2.5 rounded-full border cursor-pointer transition-transform hover:scale-125"
                style={{
                  left: `${pct}%`,
                  backgroundColor: "var(--warning)",
                  borderColor: "var(--bg-surface)",
                }}
              />
            );
          })}
      </div>

      <span className="font-mono-time text-[11.5px] shrink-0" style={{ color: "var(--ink-muted)" }}>
        {formatPlaybackTime(durationSecs)}
      </span>

      <select
        name="playbackSpeed"
        aria-label="Playback speed"
        title="Playback speed ([ slower, ] faster)"
        value={playbackRate}
        onChange={(e) => setPlaybackRate(Number(e.target.value))}
        className="font-mono-time text-[11.5px] px-1.5 py-0.5 rounded-md border shrink-0 cursor-pointer outline-none focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-[var(--accent)]"
        style={{
          backgroundColor: "var(--bg-surface)",
          borderColor: "var(--border-hairline)",
          color: "var(--ink-primary)",
        }}
      >
        {SPEED_OPTIONS.map((rate) => (
          <option key={rate} value={rate}>
            {rate}×
          </option>
        ))}
      </select>

      {onAddBookmark && (
        <button
          type="button"
          onClick={() => onAddBookmark(Math.round(currentSecs * 1000))}
          title="Bookmark current moment"
          aria-label="Bookmark current playback position"
          className="p-1.5 rounded-md border shrink-0 cursor-pointer transition-colors focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-[var(--accent)]"
          style={{
            backgroundColor: "var(--bg-surface)",
            borderColor: "var(--border-hairline)",
            color: "var(--warning)",
          }}
        >
          <Star className="w-3.5 h-3.5" aria-hidden="true" />
        </button>
      )}

      {onExportAudio && (
        <button
          type="button"
          onClick={onExportAudio}
          title="Download recording audio (.wav)"
          aria-label="Download recording audio"
          className="p-1.5 rounded-md border shrink-0 cursor-pointer transition-colors"
          style={{
            backgroundColor: "var(--bg-surface)",
            borderColor: "var(--border-hairline)",
            color: "var(--ink-secondary)",
          }}
        >
          <Download className="w-3.5 h-3.5" />
        </button>
      )}
    </div>
  );
};
