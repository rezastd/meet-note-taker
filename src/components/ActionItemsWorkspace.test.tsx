import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "../lib";
import type { ActionItemWithMeeting, MeetingSummary } from "../types";
import { ActionItemsWorkspace } from "./ActionItemsWorkspace";

vi.mock("../lib", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../lib")>();
  return {
    ...actual,
    api: {
      ...actual.api,
      listActionItemsInbox: vi.fn(),
      updateActionItem: vi.fn(),
      addActionItem: vi.fn(),
      deleteActionItem: vi.fn(),
    },
  };
});

function isoDaysAgo(days: number): string {
  const d = new Date();
  d.setDate(d.getDate() - days);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

const sampleMeetings: MeetingSummary[] = [
  {
    id: "m1",
    title: "Architecture Sync",
    createdAt: "2026-12-20T09:00:00Z",
    updatedAt: "2026-12-20T10:00:00Z",
    durationSecs: 1800,
    status: "ready",
    localOnly: false,
    sourceType: "live",
    preview: "",
    speakerCount: 2,
    tags: [],
    folderId: null,
    isPinned: false,
  },
];

const sampleItems: ActionItemWithMeeting[] = [
  {
    id: "a1",
    meetingId: "m1",
    meetingTitle: "Architecture Sync",
    meetingCreatedAt: "2026-12-20T09:00:00Z",
    title: "Send security review",
    ownerSpeakerKey: "you",
    ownerName: "Alex",
    dueDate: isoDaysAgo(2),
    status: "open",
    evidenceStartMs: 95_000,
    source: "llm",
    createdAt: "2026-12-20T10:00:00Z",
    updatedAt: "2026-12-20T10:00:00Z",
  },
  {
    id: "a2",
    meetingId: "m1",
    meetingTitle: "Architecture Sync",
    meetingCreatedAt: "2026-12-20T09:00:00Z",
    title: "Publish release notes",
    ownerSpeakerKey: null,
    ownerName: "Elena",
    dueDate: null,
    status: "done",
    evidenceStartMs: null,
    source: "user",
    createdAt: "2026-12-20T10:05:00Z",
    updatedAt: "2026-12-20T10:05:00Z",
  },
];

describe("ActionItemsWorkspace", () => {
  beforeEach(() => {
    vi.mocked(api.listActionItemsInbox).mockResolvedValue(sampleItems);
    vi.mocked(api.updateActionItem).mockResolvedValue(sampleItems[0]);
  });

  it("filters overdue and done items and supports click-through navigation", async () => {
    const onOpenMeeting = vi.fn();
    const onOpenCitation = vi.fn();
    const onActionItemsChanged = vi.fn();

    render(
      <ActionItemsWorkspace
        meetings={sampleMeetings}
        isSidebarOpen={true}
        onOpenSidebar={vi.fn()}
        onOpenMeeting={onOpenMeeting}
        onOpenCitation={onOpenCitation}
        onActionItemsChanged={onActionItemsChanged}
        pushToast={vi.fn()}
      />
    );

    expect(await screen.findByDisplayValue("Send security review")).toBeTruthy();
    expect(screen.queryByDisplayValue("Publish release notes")).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: /^Overdue/i }));
    expect(screen.getByDisplayValue("Send security review")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "[01:35]" }));
    expect(onOpenCitation).toHaveBeenCalledWith("m1", 95_000);

    fireEvent.click(screen.getByRole("button", { name: "Architecture Sync" }));
    expect(onOpenMeeting).toHaveBeenCalledWith("m1");

    fireEvent.click(screen.getByRole("button", { name: /^Done/i }));
    expect(screen.getByDisplayValue("Publish release notes")).toBeTruthy();
    expect(screen.queryByDisplayValue("Send security review")).toBeNull();
  });

  it("toggles task status through api.updateActionItem", async () => {
    const onActionItemsChanged = vi.fn();
    render(
      <ActionItemsWorkspace
        meetings={sampleMeetings}
        isSidebarOpen={true}
        onOpenSidebar={vi.fn()}
        onOpenMeeting={vi.fn()}
        onOpenCitation={vi.fn()}
        onActionItemsChanged={onActionItemsChanged}
        pushToast={vi.fn()}
      />
    );

    await screen.findByDisplayValue("Send security review");
    fireEvent.click(screen.getByRole("button", { name: 'Mark "Send security review" done' }));

    await waitFor(() => {
      expect(api.updateActionItem).toHaveBeenCalledWith("a1", { status: "done" });
      expect(onActionItemsChanged).toHaveBeenCalledTimes(1);
    });
  });
});
