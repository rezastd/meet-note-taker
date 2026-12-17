import React from "react";
import { Radio, X } from "lucide-react";

interface MeetingDetectedBannerProps {
  appName: string;
  onStartRecording: () => void;
  onDismiss: () => void;
}

export const MeetingDetectedBanner: React.FC<MeetingDetectedBannerProps> = ({
  appName,
  onStartRecording,
  onDismiss,
}) => {
  return (
    <div
      className="fixed top-4 right-4 z-40 max-w-[calc(100vw-2rem)] flex flex-wrap items-center gap-3 px-4 py-2.5 rounded-xl border"
      style={{
        backgroundColor: "var(--bg-elevated)",
        borderColor: "var(--border-strong)",
        boxShadow: "var(--shadow-bar)",
      }}
    >
      <Radio className="w-4 h-4 shrink-0" style={{ color: "var(--accent)" }} />
      <div className="text-[13px]">
        <span className="font-medium">{appName}</span>{" "}
        <span style={{ color: "var(--ink-secondary)" }}>is using your microphone.</span>
      </div>
      <button
        type="button"
        onClick={onStartRecording}
        className="px-2.5 py-1 rounded-md text-[12.5px] font-medium whitespace-nowrap shrink-0 cursor-pointer"
        style={{
          backgroundColor: "var(--accent)",
          color: "var(--accent-ink)",
        }}
      >
        Record notes
      </button>
      <button
        type="button"
        onClick={onDismiss}
        aria-label="Dismiss"
        className="p-1 rounded-md cursor-pointer"
        style={{ color: "var(--ink-muted)" }}
      >
        <X className="w-3.5 h-3.5" />
      </button>
    </div>
  );
};
