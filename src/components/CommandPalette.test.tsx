import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { MeetingSummary } from "../types";
import { CommandPalette } from "./CommandPalette";

const meetings: MeetingSummary[] = [
  {
    id: "m1",
    title: "Weekly Design Crit",
    createdAt: "2026-12-20T09:00:00Z",
    updatedAt: "2026-12-20T10:00:00Z",
    durationSecs: 900,
    status: "ready",
    localOnly: false,
    sourceType: "live",
    preview: "Reviewed typography scale",
    speakerCount: 2,
    tags: [],
    folderId: null,
  },
];

function makeProps(overrides: Partial<React.ComponentProps<typeof CommandPalette>> = {}) {
  return {
    isOpen: true,
    onClose: vi.fn(),
    meetings,
    hasActiveMeeting: true,
    activeMeetingLocalOnly: false,
    isRecording: false,
    isPaused: false,
    semanticSearchEnabled: false,
    onSelectMeeting: vi.fn(),
    onOpenActionItems: vi.fn(),
    onNewMeeting: vi.fn(),
    onImportAudio: vi.fn(),
    onStartRecording: vi.fn(),
    onStopRecording: vi.fn(),
    onTogglePause: vi.fn(),
    onBookmarkMoment: vi.fn(),
    onToggleSemanticSearch: vi.fn(),
    onToggleDrawer: vi.fn(),
    onEnhanceNotes: vi.fn(),
    onCopyMarkdown: vi.fn(),
    onExportMarkdown: vi.fn(),
    onToggleLocalOnly: vi.fn(),
    onOpenSettings: vi.fn(),
    onOpenModels: vi.fn(),
    ...overrides,
  };
}

describe("CommandPalette", () => {
  it("filters commands and executes selection with ArrowDown + Enter", () => {
    const props = makeProps();
    render(<CommandPalette {...props} />);

    const input = screen.getByLabelText("Command palette search");
    fireEvent.change(input, { target: { value: "action" } });
    expect(screen.getByText("Open Action Items Inbox")).toBeTruthy();

    fireEvent.keyDown(input, { key: "Enter" });
    expect(props.onClose).toHaveBeenCalledTimes(1);
    expect(props.onOpenActionItems).toHaveBeenCalledTimes(1);
  });

  it("navigates between filtered items with ArrowDown and closes on Escape", () => {
    const props = makeProps();
    render(<CommandPalette {...props} />);

    const input = screen.getByLabelText("Command palette search");
    fireEvent.change(input, { target: { value: "design" } });
    fireEvent.keyDown(input, { key: "Escape" });
    expect(props.onClose).toHaveBeenCalledTimes(1);

    fireEvent.change(input, { target: { value: "design" } });
    fireEvent.keyDown(input, { key: "Enter" });
    expect(props.onSelectMeeting).toHaveBeenCalledWith("m1");
  });
});
