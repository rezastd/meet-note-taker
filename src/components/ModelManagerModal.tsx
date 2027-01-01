import React, { useEffect, useState } from "react";
import { CheckCircle2, Cpu, Download, RefreshCw, Trash2, X } from "lucide-react";
import type {
  HardwareInfo,
  ModelDownloadProgress,
  ModelStatus,
  ReindexProgressPayload,
  ReindexSummary,
} from "../types";
import { api, listenEvent } from "../lib";

interface ModelManagerModalProps {
  isOpen: boolean;
  onClose: () => void;
}

const MODEL_GROUPS = [
  { kind: "runtime", title: "Local Execution Runtimes" },
  { kind: "whisper", title: "Whisper Transcription Models" },
  { kind: "diarization", title: "Speaker Diarization Models (ONNX)" },
  { kind: "embedding", title: "Offline Semantic Search Models (Pure-Rust Candle)" },
];

function ModelHardwareBanner({ hardware }: { hardware: HardwareInfo }) {
  const vramSuffix = hardware.vramMb ? ` (${hardware.vramMb} MB VRAM)` : "";
  const hwLabel = hardware.gpuName
    ? `${hardware.gpuName}${vramSuffix}`
    : `${hardware.os} ${hardware.arch} CPU`;

  return (
    <div
      className="px-4 py-3 rounded-xl border flex items-start gap-3"
      style={{
        backgroundColor: "var(--bg-sidebar)",
        borderColor: "var(--border-hairline)",
      }}
    >
      <Cpu className="w-4 h-4 mt-0.5 shrink-0" style={{ color: "var(--accent)" }} />
      <div className="text-[13px] space-y-0.5">
        <div className="font-medium">Detected hardware: {hwLabel}</div>
        <div style={{ color: "var(--ink-secondary)" }}>
          Recommended backend: {hardware.recommendedBackend} — suggested model:{" "}
          <span className="font-mono-time">{hardware.recommendedWhisperModel}</span>
        </div>
      </div>
    </div>
  );
}

function ArtifactProgressBar({ prog }: { prog: ModelDownloadProgress }) {
  const hasTotal = Boolean(prog.totalBytes && prog.totalBytes > 0);
  const pct = hasTotal
    ? Math.round((prog.downloadedBytes / (prog.totalBytes as number)) * 100)
    : null;
  let statusText = `Downloading ${(prog.downloadedBytes / 1048576).toFixed(1)} MB...`;
  if (prog.stage === "extracting") {
    statusText = "Extracting archive...";
  } else if (pct !== null) {
    statusText = `Downloading ${pct}%`;
  }

  return (
    <div className="mt-2 space-y-1">
      <div className="h-1.5 rounded-full overflow-hidden" style={{ backgroundColor: "var(--bg-sidebar)" }}>
        <div
          className="h-full transition-all"
          style={{
            width: `${pct ?? 40}%`,
            backgroundColor: "var(--accent)",
          }}
        />
      </div>
      <div className="text-[11.5px]" style={{ color: "var(--ink-muted)" }}>
        {statusText}
      </div>
    </div>
  );
}

function ArtifactActionButtons({
  item,
  isBusy,
  canUpgradeCuda,
  onDownload,
  onDelete,
}: {
  item: ModelStatus;
  isBusy: boolean;
  canUpgradeCuda: boolean;
  onDownload: (id: string) => void;
  onDelete: (id: string) => void;
}) {
  if (!item.installed) {
    return (
      <button
        type="button"
        disabled={isBusy}
        onClick={() => onDownload(item.artifact.id)}
        className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-[12.5px] font-medium cursor-pointer disabled:opacity-50"
        style={{
          backgroundColor: "var(--accent)",
          color: "var(--accent-ink)",
        }}
      >
        <Download className="w-3.5 h-3.5" />
        {isBusy ? "Working..." : "Install"}
      </button>
    );
  }

  return (
    <>
      {canUpgradeCuda && (
        <button
          type="button"
          disabled={isBusy}
          onClick={() => onDownload(item.artifact.id)}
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
      <span className="inline-flex items-center gap-1 text-[12.5px]" style={{ color: "var(--accent)" }}>
        <CheckCircle2 className="w-4 h-4" />
        {item.runtimeVariant ? `Ready · ${item.runtimeVariant}` : "Ready"}
      </span>
      <button
        type="button"
        onClick={() => onDelete(item.artifact.id)}
        title="Remove downloaded files"
        className="p-1.5 rounded-lg cursor-pointer"
        style={{ color: "var(--ink-muted)" }}
      >
        <Trash2 className="w-4 h-4" />
      </button>
    </>
  );
}

function ModelArtifactRow({
  item,
  prog,
  hasGpu,
  onDownload,
  onDelete,
}: {
  item: ModelStatus;
  prog: ModelDownloadProgress | undefined;
  hasGpu: boolean;
  onDownload: (id: string) => void;
  onDelete: (id: string) => void;
}) {
  const isBusy = Boolean(prog && (prog.stage === "downloading" || prog.stage === "extracting"));
  const canUpgradeCuda =
    item.artifact.id === "runtime-whisper-cli" && hasGpu && item.runtimeVariant === "CPU";

  return (
    <div
      className="px-4 py-3 flex flex-wrap items-center justify-between gap-4"
      style={{ borderColor: "var(--border-hairline)" }}
    >
      <div className="min-w-0 flex-1">
        <div className="flex flex-wrap items-center gap-2">
          <span className="text-[14px] font-medium">{item.artifact.name}</span>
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
          <span className="text-[12px]" style={{ color: "var(--ink-muted)" }}>
            {item.artifact.sizeMb} MB
          </span>
        </div>
        <p className="text-[12.5px] m-0 mt-0.5" style={{ color: "var(--ink-secondary)" }}>
          {item.artifact.description}
        </p>
        {isBusy && prog && <ArtifactProgressBar prog={prog} />}
      </div>

      <div className="shrink-0 flex items-center gap-2">
        <ArtifactActionButtons
          item={item}
          isBusy={isBusy}
          canUpgradeCuda={canUpgradeCuda}
          onDownload={onDownload}
          onDelete={onDelete}
        />
      </div>
    </div>
  );
}

function ModelGroupSection({
  title,
  items,
  progress,
  hasGpu,
  onDownload,
  onDelete,
}: {
  title: string;
  items: ModelStatus[];
  progress: Record<string, ModelDownloadProgress>;
  hasGpu: boolean;
  onDownload: (id: string) => void;
  onDelete: (id: string) => void;
}) {
  return (
    <div className="space-y-2.5">
      <h3 className="text-[13.5px] font-semibold m-0">{title}</h3>
      <div
        className="rounded-xl border divide-y"
        style={{
          backgroundColor: "var(--bg-surface)",
          borderColor: "var(--border-hairline)",
        }}
      >
        {items.map((item) => (
          <ModelArtifactRow
            key={item.artifact.id}
            item={item}
            prog={progress[item.artifact.id]}
            hasGpu={hasGpu}
            onDownload={onDownload}
            onDelete={onDelete}
          />
        ))}
      </div>
    </div>
  );
}

export const ModelManagerModal: React.FC<ModelManagerModalProps> = ({ isOpen, onClose }) => {
  const [models, setModels] = useState<ModelStatus[]>([]);
  const [hardware, setHardware] = useState<HardwareInfo | null>(null);
  const [progress, setProgress] = useState<Record<string, ModelDownloadProgress>>({});
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [reindexing, setReindexing] = useState(false);
  const [reindexProgress, setReindexProgress] = useState<ReindexProgressPayload | null>(null);
  const [reindexSummary, setReindexSummary] = useState<ReindexSummary | null>(null);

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
    let cancelled = false;
    void load();
    let unlistenDownload: (() => void) | undefined;
    let unlistenReindex: (() => void) | undefined;
    listenEvent<ModelDownloadProgress>("model-download-progress", (p) => {
      if (cancelled) return;
      setProgress((prev) => ({ ...prev, [p.id]: p }));
      if (p.stage === "completed") {
        void load();
      } else if (p.stage === "error" && p.error) {
        setErrorMsg(p.error);
      }
    }).then((fn) => {
      if (cancelled) fn();
      else unlistenDownload = fn;
    });
    listenEvent<ReindexProgressPayload>("reindex-progress", (p) => {
      if (!cancelled) setReindexProgress(p);
    }).then((fn) => {
      if (cancelled) fn();
      else unlistenReindex = fn;
    });
    return () => {
      cancelled = true;
      unlistenDownload?.();
      unlistenReindex?.();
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

  const handleReindex = async () => {
    setErrorMsg(null);
    setReindexSummary(null);
    setReindexProgress(null);
    setReindexing(true);
    try {
      const summary = await api.reindexAllMeetings();
      setReindexSummary(summary);
    } catch (e) {
      setErrorMsg(String(e));
    } finally {
      setReindexing(false);
      setReindexProgress(null);
    }
  };

  const hasEmbeddingInstalled = models.some(
    (m) => m.artifact.kind === "embedding" && m.installed
  );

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
              Download Whisper, sherpa-onnx diarization, and offline embedding models.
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
          {hardware && <ModelHardwareBanner hardware={hardware} />}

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

          {MODEL_GROUPS.map((grp) => (
            <div key={grp.kind} className="space-y-2">
              <ModelGroupSection
                title={grp.title}
                items={models.filter((m) => m.artifact.kind === grp.kind)}
                progress={progress}
                hasGpu={Boolean(hardware?.gpuName)}
                onDownload={handleDownload}
                onDelete={handleDelete}
              />
              {grp.kind === "embedding" && hasEmbeddingInstalled && (
                <div className="flex flex-wrap items-center gap-3 pt-1">
                  <button
                    type="button"
                    onClick={() => void handleReindex()}
                    disabled={reindexing}
                    className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg border text-[12.5px] font-medium cursor-pointer disabled:opacity-60"
                    style={{
                      backgroundColor: "var(--bg-surface)",
                      borderColor: "var(--border-hairline)",
                      color: "var(--ink-primary)",
                    }}
                  >
                    <RefreshCw className={`w-3.5 h-3.5 ${reindexing ? "animate-spin" : ""}`} />
                    {reindexing
                      ? reindexProgress
                        ? `Re-indexing ${reindexProgress.current}/${reindexProgress.total}...`
                        : "Re-indexing..."
                      : "Re-index meetings"}
                  </button>
                  {reindexSummary && (
                    <span className="text-[12px]" style={{ color: "var(--accent)" }}>
                      Indexed {reindexSummary.indexedMeetings} of {reindexSummary.totalMeetings}{" "}
                      meetings ({reindexSummary.backendUsed})
                    </span>
                  )}
                </div>
              )}
            </div>
          ))}
        </div>
      </div>
    </div>
  );
};
