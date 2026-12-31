import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { MeetingSummary } from "../types";
import { Sidebar } from "./Sidebar";

function makeMeeting(overrides: Partial<MeetingSummary>): MeetingSummary {
  return {
    id: "m1",
    title: "Meeting One",
    createdAt: new Date().toISOString(),
    updatedAt: new Date().toISOString(),
    durationSecs: 300,
    status: "ready",
    localOnly: false,
    sourceType: "live",
    preview: "Default preview",
    speakerCount: 2,
    tags: [],
    ...overrides,
  };
}

function baseProps(meetings: MeetingSummary[]) {
  return {
    meetings,
    allTags: [],
    selectedTag: null,
    onSelectTag: vi.fn(),
    activeMeetingId: null,
    recordingMeetingId: null,
    searchQuery: "roadmap",
    isOpen: true,
    onClose: vi.fn(),
    onSearchChange: vi.fn(),
    onSelectMeeting: vi.fn(),
    onNewMeeting: vi.fn(),
    onImportAudio: vi.fn(),
    onRequestDeleteMeeting: vi.fn(),
    onOpenModels: vi.fn(),
    onOpenSettings: vi.fn(),
    strictLocalOnly: false,
  };
}

describe("Sidebar", () => {
  const older = makeMeeting({
    id: "m-old",
    title: "Older High-Relevance Meeting",
    createdAt: "2025-01-10T09:00:00Z",
    preview: "Old preview",
  });
  const newer = makeMeeting({
    id: "m-new",
    title: "Today Lower-Relevance Meeting",
    createdAt: new Date().toISOString(),
    preview: "New preview",
  });

  it("groups meetings under Today and Earlier when semantic search is inactive", () => {
    render(<Sidebar {...baseProps([older, newer])} isSemanticActive={false} />);

    expect(screen.getByText("Today")).toBeTruthy();
    expect(screen.getByText("Earlier")).toBeTruthy();
    expect(screen.queryByText("Best matches")).toBeNull();
  });

  it("renders a flat relevance-ranked Best matches list with snippets and clickable timestamps when semantic search is active", () => {
    const onOpenCitation = vi.fn();
    render(
      <Sidebar
        {...baseProps([older, newer])}
        isSemanticActive={true}
        semanticHits={{
          "m-old": {
            meetingId: "m-old",
            meetingTitle: older.title,
            snippet: "Discussed Q1 roadmap priorities",
            startMs: 125_000,
            kind: "transcript",
          },
          "m-new": {
            meetingId: "m-new",
            meetingTitle: newer.title,
            snippet: "Briefly mentioned roadmap later",
            startMs: null,
            kind: "notes",
          },
        }}
        onOpenCitation={onOpenCitation}
      />
    );

    expect(screen.getByText("Best matches")).toBeTruthy();
    expect(screen.queryByText("Earlier")).toBeNull();

    const oldEl = screen.getByText(older.title);
    const newEl = screen.getByText(newer.title);
    expect(oldEl.compareDocumentPosition(newEl) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(screen.getByText("Discussed Q1 roadmap priorities")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "[02:05]" }));
    expect(onOpenCitation).toHaveBeenCalledWith("m-old", 125_000);
  });

  it("fires onOpenActionItems when clicking the Action Items nav row", () => {
    const onOpenActionItems = vi.fn();
    render(
      <Sidebar
        {...baseProps([newer])}
        overdueActionCount={3}
        onOpenActionItems={onOpenActionItems}
      />
    );

    fireEvent.click(screen.getByRole("button", { name: /Action Items/i }));
    expect(onOpenActionItems).toHaveBeenCalledTimes(1);
    expect(screen.getByText("3")).toBeTruthy();
  });
});
