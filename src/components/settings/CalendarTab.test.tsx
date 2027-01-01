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
    embeddingBackend: "auto",
    calendarHasIcsUrl: false,
    calendarGoogleClientId: "",
    calendarMsClientId: "",
    calendarGoogleConnected: false,
    calendarMsConnected: false,
    calendarGoogleHasSecret: false,
    calendarGoogleAccount: "",
    calendarMsAccount: "",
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

  it("renders Google and Microsoft OAuth cards with accessible setup guides and source badges", async () => {
    const { api } = await import("../../lib");
    const listSpy = vi.spyOn(api, "listCalendarEvents").mockResolvedValue([
      {
        id: "ev-g",
        title: "Google Standup",
        startAt: "2026-12-31T10:00:00Z",
        endAt: "2026-12-31T10:30:00Z",
        attendees: [],
        location: null,
        url: null,
        source: "google",
        externalId: "g-1",
        createdAt: "2026-12-31T00:00:00Z",
      },
      {
        id: "ev-m",
        title: "Outlook Sync",
        startAt: "2026-12-31T11:00:00Z",
        endAt: "2026-12-31T11:30:00Z",
        attendees: [],
        location: null,
        url: null,
        source: "microsoft",
        externalId: "m-1",
        createdAt: "2026-12-31T00:00:00Z",
      },
    ]);
    const connectSpy = vi.spyOn(api, "connectCalendarOauth").mockResolvedValue({
      provider: "google",
      account: "user@example.com",
      syncedEvents: 2,
    });
    const disconnectSpy = vi.spyOn(api, "disconnectCalendarOauth").mockResolvedValue(1);

    try {
      const { container, rerender } = render(<CalendarTab form={makeForm()} />);

      expect(await screen.findByText("Google Standup")).toBeTruthy();
      expect(screen.getByText("Google")).toBeTruthy();
      expect(screen.getByText("Microsoft")).toBeTruthy();

      const summaries = Array.from(container.querySelectorAll("details > summary"));
      expect(summaries.length).toBe(2);
      for (const summary of summaries) {
        expect(summary.querySelector("h1, h2, h3, h4, h5, h6")).toBeNull();
      }

      fireEvent.change(screen.getByLabelText("OAuth Client ID"), {
        target: { value: "my-client-id.apps.googleusercontent.com" },
      });
      fireEvent.change(screen.getByLabelText(/Client Secret/), {
        target: { value: "my-secret" },
      });
      fireEvent.click(screen.getByRole("button", { name: "Connect Google Calendar" }));

      expect(connectSpy).toHaveBeenCalledWith(
        "google",
        "my-client-id.apps.googleusercontent.com",
        "my-secret"
      );
      expect(
        await screen.findByText("Google Calendar connected (user@example.com). 2 events synced.")
      ).toBeTruthy();

      rerender(
        <CalendarTab
          form={makeForm({
            calendarGoogleConnected: true,
            calendarGoogleAccount: "user@example.com",
            calendarGoogleHasSecret: true,
          })}
        />
      );
      fireEvent.click(screen.getByLabelText("Remove cached Google events"));
      fireEvent.click(screen.getByRole("button", { name: "Disconnect Google" }));

      expect(disconnectSpy).toHaveBeenCalledWith("google", true);
      expect(
        await screen.findByText("Google Calendar disconnected (1 cached events removed).")
      ).toBeTruthy();
    } finally {
      listSpy.mockRestore();
      connectSpy.mockRestore();
      disconnectSpy.mockRestore();
    }
  });
});
