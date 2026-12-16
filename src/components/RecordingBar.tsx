import React from "react";
import { Mic, Moon, Square, Volume2 } from "lucide-react";

interface RecordingBarProps {
  isRecording: boolean;
  elapsedSecs: number;
  micLevel: number;
  systemLevel: number;
  transcriptionMessage: string | null;
  liveNotesBadge: string | null;
  onStartRecording: () => void;
  onStopRecording: () => void;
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
  elapsedSecs,
  micLevel,
  systemLevel,
  transcriptionMessage,
  liveNotesBadge,
  onStartRecording,
  onStopRecording,
}) => {
  return (
    <div className="pointer-events-none fixed bottom-5 left-1/2 -translate-x-1/2 z-30 flex justify-center">
      <div
        className="pointer-events-auto flex items-center gap-4 px-4 py-2 rounded-full border backdrop-blur-md transition-all"
        style={{
          backgroundColor: "var(--bg-elevated)",
          borderColor: isRecording ? "var(--recording)" : "var(--border-hairline)",
          boxShadow: "var(--shadow-bar)",
        }}
      >
        {isRecording ? (
          <>
            <button
              type="button"
              onClick={onStopRecording}
              className="flex items-center gap-2 px-3.5 py-1.5 rounded-full text-[13px] font-medium cursor-pointer transition-opacity hover:opacity-90"
              style={{
                backgroundColor: "var(--recording)",
                color: "#FFFFFF",
              }}
            >
              <Square className="w-3.5 h-3.5 fill-current" />
              Stop recording
            </button>

            <div className="flex items-center gap-2">
              <span
                className="w-2 h-2 rounded-full animate-pulse"
                style={{ backgroundColor: "var(--recording)" }}
              />
              <span className="font-mono-time text-[13px] font-medium">
                {formatClock(elapsedSecs)}
              </span>
            </div>

            <div
              className="h-4 w-px"
              style={{ backgroundColor: "var(--border-hairline)" }}
            />

            <div className="flex items-center gap-3 text-[12px]" style={{ color: "var(--ink-secondary)" }}>
              <div className="flex items-center gap-1.5" title="Microphone input">
                <Mic className="w-3.5 h-3.5" />
                <LevelBars level={micLevel} active={true} />
              </div>
              <div className="flex items-center gap-1.5" title="System audio loopback">
                <Volume2 className="w-3.5 h-3.5" />
                <LevelBars level={systemLevel} active={true} />
              </div>
              <span
                className="inline-flex items-center gap-1 pl-1 text-[11.5px]"
                title="System sleep prevented while recording"
                style={{ color: "var(--ink-muted)" }}
              >
                <Moon className="w-3 h-3" />
                {liveNotesBadge ? liveNotesBadge : "Awake"}
              </span>
            </div>
          </>
        ) : (
          <>
            <button
              type="button"
              onClick={onStartRecording}
              className="flex items-center gap-2 px-4 py-1.5 rounded-full text-[13px] font-medium cursor-pointer transition-colors"
              style={{
                backgroundColor: "var(--accent)",
                color: "var(--accent-ink)",
              }}
            >
              <Mic className="w-3.5 h-3.5" />
              Start recording
            </button>
            <span className="text-[12.5px] pr-1" style={{ color: "var(--ink-secondary)" }}>
              {transcriptionMessage ? transcriptionMessage : "Captures mic + system audio locally"}
            </span>
          </>
        )}
      </div>
    </div>
  );
};
