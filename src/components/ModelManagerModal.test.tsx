import { fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { api } from "../lib";
import { ModelManagerModal } from "./ModelManagerModal";

describe("ModelManagerModal embedding group", () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("renders installed offline embedding model and triggers re-indexing", async () => {
    vi.spyOn(api, "getHardwareInfo").mockResolvedValue({
      os: "macos",
      arch: "arm64",
      gpuName: "Apple Silicon",
      vramMb: null,
      recommendedBackend: "Metal GPU",
      recommendedWhisperModel: "whisper-large-v3-turbo-q5_0",
    });
    vi.spyOn(api, "listModels").mockResolvedValue([
      {
        artifact: {
          id: "embed-multilingual-e5-small",
          name: "Multilingual E5 Small (Offline Search)",
          kind: "embedding",
          description: "Pure-Rust Candle multilingual semantic embeddings.",
          sizeMb: 236,
          url: "https://huggingface.co/hale03/multilingual-e5-small-f16",
          archiveType: "hf_e5_bundle",
          relativePath: "embeddings/multilingual-e5-small",
          recommended: true,
        },
        installed: true,
        localPath: "/data/embeddings/multilingual-e5-small",
        runtimeVariant: "CPU (384-d)",
      },
    ]);
    const reindexSpy = vi.spyOn(api, "reindexAllMeetings").mockResolvedValue({
      totalMeetings: 3,
      indexedMeetings: 3,
      skippedMeetings: 0,
      backendUsed: "local",
      modelTag: "local:embed-multilingual-e5-small",
    });

    render(<ModelManagerModal isOpen={true} onClose={vi.fn()} />);

    expect(
      await screen.findByText("Offline Semantic Search Models (Pure-Rust Candle)")
    ).toBeTruthy();
    expect(screen.getByText("Ready · CPU (384-d)")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Re-index meetings" }));
    expect(reindexSpy).toHaveBeenCalledTimes(1);
    expect(await screen.findByText("Indexed 3 of 3 meetings (local)")).toBeTruthy();
  });
});
