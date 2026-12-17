import { save } from "@tauri-apps/plugin-dialog";
import type { MeetingDetail, ToastItem } from "./types";
import { api, isTauriEnv } from "./lib";

export function useMeetingExports(
  activeMeeting: MeetingDetail | null,
  pushToast: (kind: ToastItem["kind"], message: string) => void
) {
  const handleCopyMarkdown = async () => {
    if (!activeMeeting) return;
    const md = await api.exportMeetingMarkdown(activeMeeting.id);
    await navigator.clipboard.writeText(md);
    pushToast("success", "Copied Markdown to clipboard.");
  };

  const handleExportMarkdown = async () => {
    if (!activeMeeting) return;
    if (!isTauriEnv()) {
      await handleCopyMarkdown();
      return;
    }
    const target = await save({
      defaultPath: `${activeMeeting.title}.md`,
      filters: [{ name: "Markdown", extensions: ["md"] }],
    });
    if (target) {
      await api.exportMeetingMarkdown(activeMeeting.id, target);
      pushToast("success", "Exported meeting Markdown.");
    }
  };

  const handleExportAudio = async () => {
    if (!activeMeeting) return;
    if (!isTauriEnv()) {
      pushToast("error", "Audio export is available in the desktop app.");
      return;
    }
    if (!activeMeeting.audioPath || activeMeeting.status === "recording") {
      pushToast("error", "No finished audio recording is available for this meeting.");
      return;
    }
    const safeTitle =
      activeMeeting.title.replace(/[<>:"/\\|?*]/g, "-").trim() || "meeting-recording";
    try {
      const target = await save({
        defaultPath: `${safeTitle}.wav`,
        filters: [{ name: "WAV Audio", extensions: ["wav"] }],
      });
      if (target) {
        await api.exportMeetingAudio(activeMeeting.id, target);
        pushToast("success", "Saved recording audio.");
      }
    } catch (e) {
      pushToast("error", String(e));
    }
  };

  return { handleCopyMarkdown, handleExportMarkdown, handleExportAudio };
}
