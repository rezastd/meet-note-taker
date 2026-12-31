import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { AppSettings } from "../../types";
import { PrivacyTab } from "./PrivacyTab";

function makeForm(overrides: Partial<AppSettings> = {}): AppSettings {
  return {
    sttProvider: "local",
    sttBaseUrl: "https://api.openai.com/v1",
    sttModel: "whisper-large-v3-turbo-q5_0",
    sttLiveModel: "whisper-small",
    sttPrompt: "",
    sttHasApiKey: false,
    llmProvider: "local_ollama",
    llmBaseUrl: "http://localhost:11434/v1",
    llmModel: "llama3.2",
    llmHasApiKey: false,
    strictLocalOnly: false,
    theme: "system",
    audioRetention: "keep_forever",
    obsidianVaultPath: "",
    meetingDetectionEnabled: true,
    defaultLanguage: "auto",
    defaultSummaryLanguage: "same",
    onboardingCompleted: true,
    micDeviceId: "",
    loopbackDeviceId: "",
    diarizationEnabled: true,
    liveSttUseLocal: false,
    liveNotesEnabled: true,
    liveNotesIntervalSecs: 60,
    autoEnhanceAfterTranscription: true,
    autoTitleEnabled: true,
    backupFolder: "",
    backupInterval: "manual",
    backupLastAt: "",
    embeddingModel: "",
    calendarHasIcsUrl: false,
    actionRemindersEnabled: true,
    actionReminderLastDate: "",
    globalShortcutRecord: "CommandOrControl+Shift+R",
    globalShortcutBookmark: "CommandOrControl+Shift+B",
    globalShortcutPause: "",
    miniPillMode: "auto_unfocused",
    miniPillX: "",
    miniPillY: "",
    ...overrides,
  };
}

describe("PrivacyTab backup section", () => {
  it("renders schedule options and the no-backups state", () => {
    render(<PrivacyTab form={makeForm()} onChangeForm={vi.fn()} />);

    expect(screen.getByText("Backup & Restore")).toBeTruthy();
    expect(screen.getByText("No backups yet")).toBeTruthy();
    for (const label of ["Manual only", "Daily", "Weekly"]) {
      expect(screen.getByRole("option", { name: label })).toBeTruthy();
    }
  });

  it("blocks backup creation until a folder is chosen", () => {
    render(<PrivacyTab form={makeForm()} onChangeForm={vi.fn()} />);

    fireEvent.click(screen.getByRole("button", { name: "Back up now" }));
    expect(screen.getByText("Choose a backup folder first.")).toBeTruthy();
  });

  it("walks pick → inspect → restore → restart through the demo api", async () => {
    render(
      <PrivacyTab
        form={makeForm({ backupFolder: "/tmp/backups" })}
        onChangeForm={vi.fn()}
        onPickBackupFile={vi.fn().mockResolvedValue("/tmp/library.folio-backup")}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "Choose backup file..." }));
    const restoreButton = await screen.findByRole("button", {
      name: "Restore this backup",
    });
    fireEvent.click(restoreButton);

    expect(
      await screen.findByRole("button", { name: "Restart Folio to reload" }),
    ).toBeTruthy();
    expect(screen.getByText(/Restored backup from/)).toBeTruthy();
  });
});
