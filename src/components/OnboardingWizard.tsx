import React, { useEffect, useState } from "react";
import { Check, Cpu, Download, ShieldCheck, Sparkles } from "lucide-react";
import type { HardwareInfo, ModelDownloadProgress, ModelStatus } from "../types";
import { api, listenEvent } from "../lib";

interface OnboardingWizardProps {
  isOpen: boolean;
  onComplete: () => Promise<void>;
  onOpenSettings: () => void;
}

const RECOMMENDED_PACK = [
  "runtime-whisper-cli",
  "whisper-small",
  "whisper-large-v3-turbo-q5_0",
  "runtime-sherpa-onnx",
  "diarization-seg",
  "diarization-emb",
];

function HardwareSummaryCard({ hardware }: { hardware: HardwareInfo }) {
  const gpuLabel = hardware.gpuName
    ? `${hardware.gpuName} (${hardware.vramMb ?? "?"} MB VRAM)`
    : `${hardware.os} ${hardware.arch}`;
  const hasBigVram = Boolean(hardware.vramMb && hardware.vramMb >= 4000);
  const stackLabel = hasBigVram
    ? `${hardware.recommendedWhisperModel} (live + final pass on GPU)`
    : `Whisper Small (live) + ${hardware.recommendedWhisperModel} (final pass)`;

  return (
    <div
      className="p-4 rounded-xl border space-y-1.5"
      style={{
        backgroundColor: "var(--bg-sidebar)",
        borderColor: "var(--border-hairline)",
      }}
    >
      <div className="flex items-center gap-2 text-[13.5px] font-medium">
        <Cpu className="w-4 h-4" style={{ color: "var(--accent)" }} />
        {gpuLabel}
      </div>
      <p className="text-[13px] m-0" style={{ color: "var(--ink-secondary)" }}>
        {hardware.recommendedBackend}. Suggested stack: {stackLabel} + ONNX Diarization (~1.1 GB
        total).
      </p>
    </div>
  );
}

function InstallProgressBanner({
  currentId,
  progress,
}: {
  currentId: string | null;
  progress: ModelDownloadProgress;
}) {
  const hasTotal = Boolean(progress.totalBytes && progress.totalBytes > 0);
  const pct = hasTotal
    ? Math.round((progress.downloadedBytes / (progress.totalBytes as number)) * 100)
    : 45;

  return (
    <div
      className="p-3.5 rounded-xl border space-y-1.5"
      style={{
        backgroundColor: "var(--bg-surface)",
        borderColor: "var(--border-hairline)",
      }}
    >
      <div className="text-[13px] font-medium">
        Installing {currentId} ({progress.stage})...
      </div>
      <div className="h-2 rounded-full overflow-hidden" style={{ backgroundColor: "var(--bg-sidebar)" }}>
        <div
          className="h-full transition-all"
          style={{
            width: `${pct}%`,
            backgroundColor: "var(--accent)",
          }}
        />
      </div>
    </div>
  );
}

function OnboardingActions({
  installing,
  allInstalled,
  onComplete,
  onOpenSettings,
  onInstall,
}: {
  installing: boolean;
  allInstalled: boolean;
  onComplete: () => Promise<void>;
  onOpenSettings: () => void;
  onInstall: () => void;
}) {
  return (
    <div className="flex flex-wrap items-center justify-between gap-3 pt-2">
      <div className="flex items-center gap-2">
        <button
          type="button"
          onClick={onComplete}
          disabled={installing}
          className="px-3.5 py-2 rounded-lg border text-[13px] cursor-pointer"
          style={{
            borderColor: "var(--border-strong)",
            color: "var(--ink-secondary)",
          }}
        >
          Skip for now
        </button>
        <button
          type="button"
          onClick={() => {
            void onComplete();
            onOpenSettings();
          }}
          disabled={installing}
          className="px-3.5 py-2 rounded-lg border text-[13px] cursor-pointer"
          style={{
            borderColor: "var(--border-strong)",
            color: "var(--ink-primary)",
          }}
        >
          Use cloud / custom API
        </button>
      </div>

      {allInstalled ? (
        <button
          type="button"
          onClick={onComplete}
          className="inline-flex items-center gap-1.5 px-4 py-2 rounded-lg text-[13.5px] font-medium cursor-pointer"
          style={{
            backgroundColor: "var(--accent)",
            color: "var(--accent-ink)",
          }}
        >
          <Check className="w-4 h-4" />
          Get started
        </button>
      ) : (
        <button
          type="button"
          disabled={installing}
          onClick={onInstall}
          className="inline-flex items-center gap-1.5 px-4 py-2 rounded-lg text-[13.5px] font-medium cursor-pointer disabled:opacity-55"
          style={{
            backgroundColor: "var(--accent)",
            color: "var(--accent-ink)",
          }}
        >
          <Download className="w-4 h-4" />
          {installing ? "Downloading..." : "Download local models"}
        </button>
      )}
    </div>
  );
}

export const OnboardingWizard: React.FC<OnboardingWizardProps> = ({
  isOpen,
  onComplete,
  onOpenSettings,
}) => {
  const [hardware, setHardware] = useState<HardwareInfo | null>(null);
  const [models, setModels] = useState<ModelStatus[]>([]);
  const [installing, setInstalling] = useState(false);
  const [currentId, setCurrentId] = useState<string | null>(null);
  const [progress, setProgress] = useState<ModelDownloadProgress | null>(null);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  useEffect(() => {
    if (!isOpen) return;
    let cancelled = false;
    Promise.all([api.getHardwareInfo(), api.listModels()])
      .then(([hw, m]) => {
        if (cancelled) return;
        setHardware(hw);
        setModels(m);
      })
      .catch(() => {});

    let unlisten: (() => void) | undefined;
    listenEvent<ModelDownloadProgress>("model-download-progress", (p) => {
      if (cancelled) return;
      setProgress(p);
    }).then((fn) => {
      if (cancelled) fn();
      else unlisten = fn;
    });
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [isOpen]);

  if (!isOpen) return null;

  const missingRecommended = RECOMMENDED_PACK.filter(
    (id) => !models.find((m) => m.artifact.id === id)?.installed
  );

  const handleInstallRecommended = async () => {
    setInstalling(true);
    setErrorMsg(null);
    try {
      for (const id of missingRecommended) {
        setCurrentId(id);
        await api.downloadModel(id);
      }
      const updated = await api.listModels();
      setModels(updated);
      setCurrentId(null);
      await onComplete();
    } catch (e) {
      setErrorMsg(String(e));
    } finally {
      setInstalling(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center p-4 bg-black/50 backdrop-blur-[2px]">
      <div
        className="w-full max-w-xl max-h-[90dvh] overflow-y-auto rounded-2xl border p-7 space-y-6"
        style={{
          backgroundColor: "var(--bg-canvas)",
          borderColor: "var(--border-hairline)",
          boxShadow: "var(--shadow-modal)",
        }}
      >
        <div>
          <h1 className="font-serif-display text-[28px] font-medium m-0">
            Welcome to Folio by Za-Labs
          </h1>
          <p className="text-[14.5px] mt-1.5 m-0" style={{ color: "var(--ink-secondary)" }}>
            Local-first meeting notes with dual-stream audio capture, speaker diarization, and
            your choice of local or cloud AI models.
          </p>
        </div>

        {hardware && <HardwareSummaryCard hardware={hardware} />}

        <div className="space-y-2.5 text-[13.5px]">
          <div className="flex items-center gap-2.5">
            <ShieldCheck className="w-4 h-4 shrink-0" style={{ color: "var(--accent)" }} />
            <span>API keys stay in your OS Keychain; Strict Local-Only Mode blocks external calls.</span>
          </div>
          <div className="flex items-center gap-2.5">
            <Sparkles className="w-4 h-4 shrink-0" style={{ color: "var(--accent)" }} />
            <span>Connect Ollama or LM Studio on localhost:11434, or any OpenAI-compatible API.</span>
          </div>
        </div>

        {installing && progress && (
          <InstallProgressBanner currentId={currentId} progress={progress} />
        )}

        {errorMsg && (
          <div
            className="p-3 rounded-lg text-[13px] border"
            style={{
              backgroundColor: "var(--recording-subtle)",
              borderColor: "var(--recording)",
              color: "var(--recording)",
            }}
          >
            {errorMsg}
          </div>
        )}

        <OnboardingActions
          installing={installing}
          allInstalled={missingRecommended.length === 0}
          onComplete={onComplete}
          onOpenSettings={onOpenSettings}
          onInstall={handleInstallRecommended}
        />
      </div>
    </div>
  );
};
