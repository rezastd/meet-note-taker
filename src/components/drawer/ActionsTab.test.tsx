import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { ActionItem, MeetingDetail } from "../../types";
import { ActionsTab } from "./ActionsTab";

function makeItem(overrides: Partial<ActionItem> = {}): ActionItem {
  return {
    id: "mock-action-1",
    meetingId: "preview-1",
    title: "Send pricing page to Elena",
    ownerSpeakerKey: "remote_0",
    ownerName: "Elena",
    dueDate: "2999-01-01",
    status: "open",
    evidenceStartMs: 252_000,
    source: "llm",
    createdAt: "2026-12-21T09:00:00Z",
    updatedAt: "2026-12-21T09:00:00Z",
    ...overrides,
  };
}

function makeMeeting(items: ActionItem[]): MeetingDetail {
  return {
    id: "preview-1",
    title: "Preview Meeting",
    createdAt: "2026-12-21T09:00:00Z",
    updatedAt: "2026-12-21T09:00:00Z",
    durationSecs: 600,
    status: "ready",
    audioPath: null,
    localOnly: false,
    language: "auto",
    summaryLanguage: "same",
    templateId: "tpl-general",
    manualNotes: "",
    enhancedNotes: "",
    sourceType: "live",
    tags: [],
    folderId: null,
    isPinned: false,
    speakers: [],
    segments: [],
    qaMessages: [],
    actionItems: items,
    calendarEventId: null,
    bookmarks: [],
  };
}

describe("ActionsTab", () => {
  it("renders open and done groups with counts", () => {
    render(
      <ActionsTab
        meeting={makeMeeting([
          makeItem(),
          makeItem({ id: "mock-action-3", title: "Share the agenda", status: "done", dueDate: null }),
        ])}
        onJumpToTimestamp={vi.fn()}
      />,
    );

    expect(screen.getByText("1 open · 1 done")).toBeTruthy();
    expect(screen.getByText("Done")).toBeTruthy();
    expect(screen.getByDisplayValue("Send pricing page to Elena")).toBeTruthy();
  });

  it("jumps to the evidence timestamp on chip click", () => {
    const onJump = vi.fn();
    render(<ActionsTab meeting={makeMeeting([makeItem()])} onJumpToTimestamp={onJump} />);

    fireEvent.click(screen.getByRole("button", { name: "04:12" }));
    expect(onJump).toHaveBeenCalledWith(252);
  });

  it("marks an item done through the api and notifies", async () => {
    const onItemsChanged = vi.fn();
    render(
      <ActionsTab
        meeting={makeMeeting([makeItem()])}
        onJumpToTimestamp={vi.fn()}
        onItemsChanged={onItemsChanged}
      />,
    );

    fireEvent.click(screen.getByRole("checkbox", { name: "Mark action item done" }));
    expect(await screen.findByText("0 open · 1 done")).toBeTruthy();
    expect(onItemsChanged).toHaveBeenCalled();
  });

  it("adds a new item through the form", async () => {
    render(<ActionsTab meeting={makeMeeting([])} onJumpToTimestamp={vi.fn()} />);

    expect(screen.getByText(/extracted automatically/)).toBeTruthy();
    fireEvent.change(screen.getByPlaceholderText("New action item"), {
      target: { value: "Write the release notes" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Add action item" }));

    expect(await screen.findByDisplayValue("Write the release notes")).toBeTruthy();
  });
});
