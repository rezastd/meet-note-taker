import React from "react";
import { Bookmark, Mic, Moon, Pause, PictureInPicture2, Play, Plus, Square, Volume2 } from "lucide-react";

interface RecordingBarProps {
  isRecording: boolean;
  isPaused: boolean;
  isStopping?: boolean;
  elapsedSecs: number;
  micLevel: number;
  systemLevel: number;
  transcriptionMessage: string | null;
  liveNotesBadge: string | null;
  canResumeMeeting?: boolean;
  onStartRecording: () => void;
  onResumeMeeting?: () => void;
  onStopRecording: () => void;
  onPauseRecording: () => void;
  onResumeRecording: () => void;
  onBookmarkMoment?: () => void;
  onToggleCallPill?: () => void;
}

function formatClock(secs: number): string {
  const h = Math.floor(secs / 3600);
  const m = Math.floor((secs % 3600) / 60);
  const s = secs % 60;
  const pad = (n: number) => String(n).padStart(2, "0");
  return h > 0 ? `${pad(h)}:${pad(m)}:${pad(s)}` : `${pad(m)}:${pad(s)}`;
}

const LevelBars: React.FC<{ level: number; active: boolean }> = ({ level, active }) => {
  const bars = [0.2, 0.45, 0.7, 0.9];
  return (
    <div className="flex items-end gap-[2px] h-3.5">
      {bars.map((threshold, idx) => {
        const lit = active && level >= threshold * 0.65;
        const height = 4 + idx * 3;
        return (
          <span
            key={idx}
            className="w-[2.5px] rounded-full transition-all duration-75"
            style={{
              height: `${height}px`,
              backgroundColor: lit ? "var(--accent)" : "var(--border-strong)",
            }}
          />
        );
      })}
    </div>
  );
};

export const RecordingBar: React.FC<RecordingBarProps> = ({
  isRecording,
  isPaused,
  isStopping = false,
  elapsedSecs,
  micLevel,
  systemLevel,
  transcriptionMessage,
  liveNotesBadge,
  canResumeMeeting = false,
  onStartRecording,
  onResumeMeeting,
  onStopRecording,
  onPauseRecording,
  onResumeRecording,
  onBookmarkMoment,
  onToggleCallPill,
}) => {
  return (
    <div className="pointer-events-none fixed inset-x-4 bottom-4 z-30 flex justify-center">
      <div
        className="pointer-events-auto max-w-full min-w-0 flex items-center gap-2.5 sm:gap-3.5 px-3 sm:px-4 py-2 rounded-full border backdrop-blur-md transition-all"
        style={{
          backgroundColor: "var(--bg-elevated)",
          borderColor: isRecording
            ? isPaused
              ? "var(--warning)"
              : "var(--recording)"
            : "var(--border-hairline)",
          boxShadow: "var(--shadow-bar)",
        }}
      >
        {isRecording ? (
          <>
            <button
              type="button"
              onClick={onStopRecording}
              disabled={isStopping}
              className="flex items-center gap-2 px-3.5 py-1.5 rounded-full text-[13px] font-medium whitespace-nowrap shrink-0 cursor-pointer transition-opacity hover:opacity-90 disabled:opacity-60 disabled:cursor-not-allowed"
              style={{
                backgroundColor: "var(--recording)",
                color: "#FFFFFF",
              }}
            >
              <Square className="w-3.5 h-3.5 fill-current shrink-0" />
              {isStopping ? "Stopping..." : "Stop"}
            </button>

            <button
              type="button"
              onClick={isPaused ? onResumeRecording : onPauseRecording}
              disabled={isStopping}
              className="flex items-center gap-1.5 px-3 py-1.5 rounded-full border text-[13px] font-medium whitespace-nowrap shrink-0 cursor-pointer transition-colors disabled:opacity-60 disabled:cursor-not-allowed"
              style={{
                backgroundColor: isPaused ? "var(--accent-subtle)" : "var(--bg-surface)",
                borderColor: isPaused ? "var(--accent)" : "var(--border-strong)",
                color: isPaused ? "var(--accent)" : "var(--ink-primary)",
              }}
            >
              {isPaused ? (
                <>
                  <Play className="w-3.5 h-3.5 fill-current shrink-0" />
                  Resume
                </>
              ) : (
                <>
                  <Pause className="w-3.5 h-3.5 shrink-0" />
                  Pause
                </>
              )}
            </button>

            {onBookmarkMoment && (
              <button
                type="button"
                onClick={onBookmarkMoment}
                disabled={isStopping}
                aria-label="Bookmark key moment"
                title="Bookmark key moment"
                className="flex items-center gap-1.5 px-3 py-1.5 rounded-full border text-[13px] font-medium whitespace-nowrap shrink-0 cursor-pointer transition-colors disabled:opacity-60 disabled:cursor-not-allowed"
                style={{
                  backgroundColor: "var(--bg-surface)",
                  borderColor: "var(--border-strong)",
                  color: "var(--accent)",
                }}
              >
                <Bookmark className="w-3.5 h-3.5 shrink-0" />
                <span className="hidden sm:inline">Bookmark</span>
              </button>
            )}

            {onToggleCallPill && (
              <button
                type="button"
                onClick={onToggleCallPill}
                aria-label="Toggle mini call pill"
                title="Pop out floating mini call pill"
                className="p-1.5 rounded-full border shrink-0 cursor-pointer transition-colors"
                style={{
                  backgroundColor: "var(--bg-surface)",
                  borderColor: "var(--border-strong)",
                  color: "var(--ink-secondary)",
                }}
              >
                <PictureInPicture2 className="w-3.5 h-3.5" />
              </button>
            )}

            <div className="flex items-center gap-2 whitespace-nowrap shrink-0">
              <span
                className={`w-2 h-2 rounded-full ${isPaused ? "" : "animate-pulse"}`}
                style={{ backgroundColor: isPaused ? "var(--warning)" : "var(--recording)" }}
              />
              <span className="font-mono-time text-[13px] font-medium">
                {formatClock(elapsedSecs)}
              </span>
              {isPaused && (
                <span
                  className="text-[11px] font-medium px-1.5 py-0.5 rounded-full"
                  style={{
                    backgroundColor: "var(--warning-subtle)",
                    color: "var(--warning)",
                  }}
                >
                  Paused
                </span>
              )}
            </div>

            <div
              className="h-4 w-px shrink-0"
              style={{ backgroundColor: "var(--border-hairline)" }}
            />

            <div className="flex items-center gap-3 text-[12px] min-w-0" style={{ color: "var(--ink-secondary)" }}>
              <div className="flex items-center gap-1.5 shrink-0" title="Microphone input">
                <Mic className="w-3.5 h-3.5" />
                <LevelBars level={micLevel} active={!isPaused} />
              </div>
              <div className="flex items-center gap-1.5 shrink-0" title="System audio loopback">
                <Volume2 className="w-3.5 h-3.5" />
                <LevelBars level={systemLevel} active={!isPaused} />
              </div>
              <span
                className="inline-flex items-center gap-1 pl-1 text-[11.5px] max-w-[140px] min-w-0"
                title="System sleep prevented while recording"
                style={{ color: "var(--ink-muted)" }}
              >
                <Moon className="w-3 h-3 shrink-0" />
                <span className="truncate">{liveNotesBadge ? liveNotesBadge : "Awake"}</span>
              </span>
            </div>
          </>
        ) : canResumeMeeting && onResumeMeeting ? (
          <>
            <button
              type="button"
              onClick={onResumeMeeting}
              title="Continue recording into this meeting"
              className="flex items-center gap-2 px-4 py-1.5 rounded-full text-[13px] font-medium whitespace-nowrap shrink-0 cursor-pointer transition-colors"
              style={{
                backgroundColor: "var(--accent)",
                color: "var(--accent-ink)",
              }}
            >
              <Mic className="w-3.5 h-3.5 shrink-0" />
              Resume meeting
            </button>
            <button
              type="button"
              onClick={onStartRecording}
              title="Start a brand-new meeting recording"
              className="flex items-center gap-1.5 px-3.5 py-1.5 rounded-full border text-[13px] font-medium whitespace-nowrap shrink-0 cursor-pointer transition-colors"
              style={{
                backgroundColor: "var(--bg-surface)",
                borderColor: "var(--border-strong)",
                color: "var(--ink-primary)",
              }}
            >
              <Plus className="w-3.5 h-3.5 shrink-0" />
              New recording
            </button>
            {transcriptionMessage && (
              <span
                className="hidden sm:inline text-[12.5px] pr-1 truncate max-w-[220px] lg:max-w-[300px]"
                style={{ color: "var(--ink-secondary)" }}
              >
                {transcriptionMessage}
              </span>
            )}
          </>
        ) : (
          <>
            <button
              type="button"
              onClick={onStartRecording}
              className="flex items-center gap-2 px-4 py-1.5 rounded-full text-[13px] font-medium whitespace-nowrap shrink-0 cursor-pointer transition-colors"
              style={{
                backgroundColor: "var(--accent)",
                color: "var(--accent-ink)",
              }}
            >
              <Mic className="w-3.5 h-3.5 shrink-0" />
              Start recording
            </button>
            <span
              className="hidden sm:inline text-[12.5px] pr-1 truncate max-w-[240px] lg:max-w-[340px]"
              style={{ color: "var(--ink-secondary)" }}
            >
              {transcriptionMessage ? transcriptionMessage : "Captures mic + system audio locally"}
            </span>
          </>
        )}
      </div>
    </div>
  );
};
