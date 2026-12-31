import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { AppSettings } from "../../types";
import { CalendarTab } from "./CalendarTab";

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

describe("CalendarTab", () => {
  it("lists upcoming events from the api", async () => {
    render(<CalendarTab form={makeForm()} />);

    expect(await screen.findByText("Design Review with Elena")).toBeTruthy();
    expect(screen.getByText("Sprint Planning")).toBeTruthy();
    expect(screen.getByText("Subscribed")).toBeTruthy();
  });

  it("imports a picked .ics file and reports the count", async () => {
    render(
      <CalendarTab
        form={makeForm()}
        onPickCalendarFile={vi.fn().mockResolvedValue("/tmp/cal.ics")}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "Import .ics file..." }));
    expect(await screen.findByText("Imported 2 events.")).toBeTruthy();
  });

  it("removes an event row on delete", async () => {
    render(<CalendarTab form={makeForm()} />);

    const remove = await screen.findByRole("button", { name: "Remove Sprint Planning" });
    fireEvent.click(remove);
    expect(await screen.findByText("Design Review with Elena")).toBeTruthy();
    expect(screen.queryByText("Sprint Planning")).toBeNull();
  });
});
