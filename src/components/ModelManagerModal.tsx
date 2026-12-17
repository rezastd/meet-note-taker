import React, { useEffect, useState } from "react";
import { CheckCircle2, Cpu, Download, Trash2, X } from "lucide-react";
import type { HardwareInfo, ModelDownloadProgress, ModelStatus } from "../types";
import { api, listenEvent } from "../lib/tauri";

interface ModelManagerModalProps {
  isOpen: boolean;
  onClose: () => void;
}

export const ModelManagerModal: React.FC<ModelManagerModalProps> = ({ isOpen, onClose }) => {
  const [models, setModels] = useState<ModelStatus[]>([]);
  const [hardware, setHardware] = useState<HardwareInfo | null>(null);
  const [progress, setProgress] = useState<Record<string, ModelDownloadProgress>>({});
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  const load = async () => {
    try {
      const [m, hw] = await Promise.all([api.listModels(), api.getHardwareInfo()]);
      setModels(m);
      setHardware(hw);
    } catch (e) {
      setErrorMsg(String(e));
    }
  };

  useEffect(() => {
    if (!isOpen) return;
    load();
    let unlisten: (() => void) | undefined;
    listenEvent<ModelDownloadProgress>("model-download-progress", (p) => {
      setProgress((prev) => ({ ...prev, [p.id]: p }));
      if (p.stage === "completed") {
        load();
      } else if (p.stage === "error" && p.error) {
        setErrorMsg(p.error);
      }
    }).then((fn) => {
      unlisten = fn;
    });
    return () => {
      unlisten?.();
    };
  }, [isOpen]);

  if (!isOpen) return null;

  const handleDownload = async (id: string) => {
    setErrorMsg(null);
    try {
      await api.downloadModel(id);
      await load();
    } catch (e) {
      setErrorMsg(String(e));
    }
  };

  const handleDelete = async (id: string) => {
    setErrorMsg(null);
    try {
      await api.deleteModel(id);
      await load();
    } catch (e) {
      setErrorMsg(String(e));
    }
  };

  const groups = [
    { kind: "runtime", title: "Local Execution Runtimes" },
    { kind: "whisper", title: "Whisper Transcription Models" },
    { kind: "diarization", title: "Speaker Diarization Models (ONNX)" },
  ];

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center p-4 bg-black/45 backdrop-blur-[2px]">
      <div
        className="w-full max-w-2xl max-h-[85vh] flex flex-col rounded-2xl border overflow-hidden"
        style={{
          backgroundColor: "var(--bg-canvas)",
          borderColor: "var(--border-hairline)",
          boxShadow: "var(--shadow-modal)",
        }}
      >
        <div
          className="px-6 py-4 border-b flex items-center justify-between"
          style={{ borderColor: "var(--border-hairline)" }}
        >
          <div>
            <h2 className="font-serif-display text-[22px] font-medium m-0">
              Local Models &amp; Runtimes
            </h2>
            <p className="text-[13px] m-0 mt-0.5" style={{ color: "var(--ink-secondary)" }}>
              Download Whisper and sherpa-onnx diarization weights for offline transcription.
            </p>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="p-1.5 rounded-lg cursor-pointer"
            style={{ color: "var(--ink-secondary)" }}
          >
            <X className="w-5 h-5" />
          </button>
        </div>

        <div className="flex-1 overflow-y-auto px-6 py-5 space-y-6">
          {hardware && (
            <div
              className="px-4 py-3 rounded-xl border flex items-start gap-3"
              style={{
                backgroundColor: "var(--bg-sidebar)",
                borderColor: "var(--border-hairline)",
              }}
            >
              <Cpu className="w-4 h-4 mt-0.5 shrink-0" style={{ color: "var(--accent)" }} />
              <div className="text-[13px] space-y-0.5">
                <div className="font-medium">
                  Detected hardware:{" "}
                  {hardware.gpuName
                    ? `${hardware.gpuName}${hardware.vramMb ? ` (${hardware.vramMb} MB VRAM)` : ""}`
                    : `${hardware.os} ${hardware.arch} CPU`}
                </div>
                <div style={{ color: "var(--ink-secondary)" }}>
                  Recommended backend: {hardware.recommendedBackend} — suggested model:{" "}
                  <span className="font-mono-time">{hardware.recommendedWhisperModel}</span>
                </div>
              </div>
            </div>
          )}

          {errorMsg && (
            <div
              className="px-3.5 py-2.5 rounded-lg text-[13px] border"
              style={{
                backgroundColor: "var(--recording-subtle)",
                borderColor: "var(--recording)",
                color: "var(--recording)",
              }}
            >
              {errorMsg}
            </div>
          )}

          {groups.map((grp) => {
            const items = models.filter((m) => m.artifact.kind === grp.kind);
            return (
              <div key={grp.kind} className="space-y-2.5">
                <h3 className="text-[13.5px] font-semibold m-0">{grp.title}</h3>
                <div
                  className="rounded-xl border divide-y"
                  style={{
                    backgroundColor: "var(--bg-surface)",
                    borderColor: "var(--border-hairline)",
                  }}
                >
                  {items.map((item) => {
                    const prog = progress[item.artifact.id];
                    const isBusy =
                      prog && (prog.stage === "downloading" || prog.stage === "extracting");
                    const pct =
                      prog?.totalBytes && prog.totalBytes > 0
                        ? Math.round((prog.downloadedBytes / prog.totalBytes) * 100)
                        : null;

                    return (
                      <div
                        key={item.artifact.id}
                        className="px-4 py-3 flex flex-wrap items-center justify-between gap-4"
                        style={{ borderColor: "var(--border-hairline)" }}
                      >
                        <div className="min-w-0 flex-1">
                          <div className="flex flex-wrap items-center gap-2">
                            <span className="text-[14px] font-medium">
                              {item.artifact.name}
                            </span>
                            {item.artifact.recommended && (
                              <span
                                className="text-[11px] px-2 py-0.5 rounded-full"
                                style={{
                                  backgroundColor: "var(--accent-subtle)",
                                  color: "var(--accent)",
                                }}
                              >
                                Recommended
                              </span>
                            )}
                            <span
                              className="text-[12px]"
                              style={{ color: "var(--ink-muted)" }}
                            >
                              {item.artifact.sizeMb} MB
                            </span>
                          </div>
                          <p
                            className="text-[12.5px] m-0 mt-0.5"
                            style={{ color: "var(--ink-secondary)" }}
                          >
                            {item.artifact.description}
                          </p>
                          {isBusy && (
                            <div className="mt-2 space-y-1">
                              <div
                                className="h-1.5 rounded-full overflow-hidden"
                                style={{ backgroundColor: "var(--bg-sidebar)" }}
                              >
                                <div
                                  className="h-full transition-all"
                                  style={{
                                    width: `${pct ?? 40}%`,
                                    backgroundColor: "var(--accent)",
                                  }}
                                />
                              </div>
                              <div
                                className="text-[11.5px]"
                                style={{ color: "var(--ink-muted)" }}
                              >
                                {prog.stage === "extracting"
                                  ? "Extracting archive..."
                                  : pct !== null
                                  ? `Downloading ${pct}%`
                                  : `Downloading ${(prog.downloadedBytes / 1048576).toFixed(1)} MB...`}
                              </div>
                            </div>
                          )}
                        </div>

                        <div className="shrink-0 flex items-center gap-2">
                          {item.installed ? (
                            <>
                              {item.artifact.id === "runtime-whisper-cli" &&
                                hardware?.gpuName &&
                                item.runtimeVariant === "CPU" && (
                                  <button
                                    type="button"
                                    disabled={Boolean(isBusy)}
                                    onClick={() => handleDownload(item.artifact.id)}
                                    className="inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg text-[12px] font-medium cursor-pointer disabled:opacity-50"
                                    style={{
                                      backgroundColor: "var(--accent)",
                                      color: "var(--accent-ink)",
                                    }}
                                  >
                                    <Download className="w-3.5 h-3.5" />
                                    {isBusy ? "Working..." : "Upgrade to CUDA GPU"}
                                  </button>
                                )}
                              <span
                                className="inline-flex items-center gap-1 text-[12.5px]"
                                style={{ color: "var(--accent)" }}
                              >
                                <CheckCircle2 className="w-4 h-4" />
                                {item.runtimeVariant ? `Ready · ${item.runtimeVariant}` : "Ready"}
                              </span>
                              <button
                                type="button"
                                onClick={() => handleDelete(item.artifact.id)}
                                title="Remove downloaded files"
                                className="p-1.5 rounded-lg cursor-pointer"
                                style={{ color: "var(--ink-muted)" }}
                              >
                                <Trash2 className="w-4 h-4" />
                              </button>
                            </>
                          ) : (
                            <button
                              type="button"
                              disabled={Boolean(isBusy)}
                              onClick={() => handleDownload(item.artifact.id)}
                              className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-[12.5px] font-medium cursor-pointer disabled:opacity-50"
                              style={{
                                backgroundColor: "var(--accent)",
                                color: "var(--accent-ink)",
                              }}
                            >
                              <Download className="w-3.5 h-3.5" />
                              {isBusy ? "Working..." : "Install"}
                            </button>
                          )}
                        </div>
                      </div>
                    );
                  })}
                </div>
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
};
