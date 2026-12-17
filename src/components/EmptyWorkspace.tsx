import React from "react";
import { FileAudio, Mic, PanelLeftOpen, Plus } from "lucide-react";

interface EmptyWorkspaceProps {
  isSidebarOpen: boolean;
  onOpenSidebar: () => void;
  onStartRecording: () => void;
  onImportAudio: () => void;
  onNewMeeting: () => void;
}

export const EmptyWorkspace: React.FC<EmptyWorkspaceProps> = ({
  isSidebarOpen,
  onOpenSidebar,
  onStartRecording,
  onImportAudio,
  onNewMeeting,
}) => {
  return (
    <main className="flex-1 min-w-0 overflow-y-auto relative flex items-center justify-center p-6 sm:p-8 pb-24">
      {!isSidebarOpen && (
        <button
          type="button"
          onClick={onOpenSidebar}
          title="Open sidebar"
          aria-label="Open sidebar"
          className="absolute top-3 left-4 p-1.5 rounded-lg border cursor-pointer"
          style={{
            borderColor: "var(--border-hairline)",
            color: "var(--ink-secondary)",
          }}
        >
          <PanelLeftOpen className="w-4 h-4" />
        </button>
      )}
      <div className="max-w-md text-center space-y-4">
        <h1 className="font-serif-display text-[32px] font-medium m-0">
          Quiet notes for every conversation.
        </h1>
        <p className="text-[14.5px] m-0" style={{ color: "var(--ink-secondary)" }}>
          Capture your microphone and system audio locally without bots, jot rough bullets
          while you listen, and synthesize structured notes with local or cloud AI.
        </p>
        <div className="pt-2 flex flex-wrap items-center justify-center gap-2.5">
          <button
            type="button"
            onClick={onStartRecording}
            className="inline-flex items-center gap-2 px-4 py-2 rounded-lg text-[13.5px] font-medium cursor-pointer"
            style={{
              backgroundColor: "var(--accent)",
              color: "var(--accent-ink)",
            }}
          >
            <Mic className="w-4 h-4" />
            Start recording
          </button>
          <button
            type="button"
            onClick={onImportAudio}
            className="inline-flex items-center gap-2 px-4 py-2 rounded-lg border text-[13.5px] cursor-pointer"
            style={{
              borderColor: "var(--border-strong)",
              backgroundColor: "var(--bg-surface)",
            }}
          >
            <FileAudio className="w-4 h-4" />
            Import audio
          </button>
          <button
            type="button"
            onClick={onNewMeeting}
            className="inline-flex items-center gap-2 px-4 py-2 rounded-lg border text-[13.5px] cursor-pointer"
            style={{
              borderColor: "var(--border-strong)",
              backgroundColor: "var(--bg-surface)",
            }}
          >
            <Plus className="w-4 h-4" />
            Blank note
          </button>
        </div>
      </div>
    </main>
  );
};
