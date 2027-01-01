import { useCallback, useEffect, useState } from "react";
import { save } from "@tauri-apps/plugin-dialog";
import type { MeetingDetail, ToastItem, TranscriptExportFormat } from "./types";
import { api, isTauriEnv } from "./lib";

function sanitizeFileStem(title: string): string {
  return title.replace(/[<>:"/\\|?*]/g, "-").trim() || "meeting-notes";
}

const TRANSCRIPT_FORMAT_META: Record<
  TranscriptExportFormat,
  { name: string; mime: string; label: string }
> = {
  srt: { name: "SubRip Subtitles", mime: "application/x-subrip;charset=utf-8", label: "SRT" },
  vtt: { name: "WebVTT Subtitles", mime: "text/vtt;charset=utf-8", label: "VTT" },
  txt: { name: "Plain Text Transcript", mime: "text/plain;charset=utf-8", label: "TXT" },
};

export function useMeetingExports(
  activeMeeting: MeetingDetail | null,
  pushToast: (kind: ToastItem["kind"], message: string) => void
) {
  const [isPrinting, setIsPrinting] = useState(false);

  useEffect(() => {
    if (!isPrinting || typeof window === "undefined") return;
    const onAfterPrint = () => setIsPrinting(false);
    window.addEventListener("afterprint", onAfterPrint);
    const frame = window.requestAnimationFrame(() => {
      try {
        window.print();
      } catch (e) {
        setIsPrinting(false);
        pushToast("error", String(e));
      }
    });
    // Fallback in case a webview skips firing afterprint.
    const fallback = window.setTimeout(() => setIsPrinting(false), 60_000);
    return () => {
      window.cancelAnimationFrame(frame);
      window.clearTimeout(fallback);
      window.removeEventListener("afterprint", onAfterPrint);
    };
  }, [isPrinting, pushToast]);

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
      defaultPath: `${sanitizeFileStem(activeMeeting.title)}.md`,
      filters: [{ name: "Markdown", extensions: ["md"] }],
    });
    if (target) {
      await api.exportMeetingMarkdown(activeMeeting.id, target);
      pushToast("success", "Exported meeting Markdown.");
    }
  };

  const handleExportHtml = async () => {
    if (!activeMeeting) return;
    const safeTitle = sanitizeFileStem(activeMeeting.title);
    try {
      if (!isTauriEnv()) {
        const html = await api.exportMeetingHtml(activeMeeting.id, undefined, true);
        const blob = new Blob([html], { type: "text/html;charset=utf-8" });
        const url = URL.createObjectURL(blob);
        const a = document.createElement("a");
        a.href = url;
        a.download = `${safeTitle}.html`;
        a.click();
        URL.revokeObjectURL(url);
        pushToast("success", "Downloaded Editorial HTML.");
        return;
      }
      const target = await save({
        defaultPath: `${safeTitle}.html`,
        filters: [{ name: "Editorial HTML", extensions: ["html", "htm"] }],
      });
      if (target) {
        await api.exportMeetingHtml(activeMeeting.id, target, true);
        pushToast("success", "Exported Editorial HTML.");
      }
    } catch (e) {
      pushToast("error", String(e));
    }
  };

  const handleExportTranscript = async (format: TranscriptExportFormat) => {
    if (!activeMeeting) return;
    if (activeMeeting.segments.length === 0) {
      pushToast("info", "No transcript segments to export yet.");
      return;
    }
    const meta = TRANSCRIPT_FORMAT_META[format];
    const safeTitle = sanitizeFileStem(activeMeeting.title);
    try {
      if (!isTauriEnv()) {
        const text = await api.exportMeetingTranscript(activeMeeting.id, format);
        const blob = new Blob([text], { type: meta.mime });
        const url = URL.createObjectURL(blob);
        const a = document.createElement("a");
        a.href = url;
        a.download = `${safeTitle}.${format}`;
        a.click();
        URL.revokeObjectURL(url);
        pushToast("success", `Downloaded transcript (.${format}).`);
        return;
      }
      const target = await save({
        defaultPath: `${safeTitle}.${format}`,
        filters: [{ name: meta.name, extensions: [format] }],
      });
      if (target) {
        await api.exportMeetingTranscript(activeMeeting.id, format, target);
        pushToast("success", `Exported ${meta.label} transcript.`);
      }
    } catch (e) {
      pushToast("error", String(e));
    }
  };

  const handlePrintMeeting = useCallback(() => {
    if (!activeMeeting) return;
    setIsPrinting(true);
  }, [activeMeeting]);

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
    const safeTitle = sanitizeFileStem(activeMeeting.title);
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

  return {
    handleCopyMarkdown,
    handleExportMarkdown,
    handleExportHtml,
    handleExportTranscript,
    handlePrintMeeting,
    isPrinting,
    handleExportAudio,
  };
}
