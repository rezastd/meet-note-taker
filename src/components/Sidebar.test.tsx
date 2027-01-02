import { fireEvent, render, screen, waitFor } from "@testing-library/react";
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
    folderId: null,
    isPinned: false,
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

  it("renders folders with counts, filters meetings by folder, and creates a folder inline", () => {
    const filed = makeMeeting({ id: "m-eng", title: "Arch Sync", folderId: "f-eng" });
    const unfiled = makeMeeting({ id: "m-misc", title: "Quick Chat", folderId: null });
    const onSelectFolder = vi.fn();
    const onUpsertFolder = vi.fn().mockResolvedValue(undefined);
    const folders = [
      {
        id: "f-eng",
        name: "Engineering",
        color: "#1F5E4B",
        meetingCount: 1,
        defaultTemplateId: null,
        createdAt: "2026-12-01T00:00:00Z",
        updatedAt: "2026-12-01T00:00:00Z",
      },
    ];

    const { rerender } = render(
      <Sidebar
        {...baseProps([filed, unfiled])}
        folders={folders}
        selectedFolderId={null}
        onSelectFolder={onSelectFolder}
        onUpsertFolder={onUpsertFolder}
      />
    );

    expect(screen.getByText("Engineering")).toBeTruthy();
    expect(screen.getByText("Arch Sync")).toBeTruthy();
    expect(screen.getByText("Quick Chat")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Engineering" }));
    expect(onSelectFolder).toHaveBeenCalledWith("f-eng");

    rerender(
      <Sidebar
        {...baseProps([filed, unfiled])}
        folders={folders}
        selectedFolderId="f-eng"
        onSelectFolder={onSelectFolder}
        onUpsertFolder={onUpsertFolder}
      />
    );
    expect(screen.getByText("Arch Sync")).toBeTruthy();
    expect(screen.queryByText("Quick Chat")).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "New folder" }));
    fireEvent.change(screen.getByLabelText("Folder name"), { target: { value: "Weekly 1:1" } });
    fireEvent.click(screen.getByRole("button", { name: "Create folder" }));
    expect(onUpsertFolder).toHaveBeenCalledWith({
      name: "Weekly 1:1",
      color: "#1F5E4B",
      defaultTemplateId: null,
    });
  });

  it("lets users pick a default template when creating a folder", () => {
    const onUpsertFolder = vi.fn().mockResolvedValue(undefined);
    const templates = [
      {
        id: "tpl-general",
        name: "General Meeting",
        description: "Default summary",
        systemPrompt: "Summarize",
        isBuiltin: true,
        createdAt: "2026-12-01T00:00:00Z",
      },
      {
        id: "tpl-1on1",
        name: "1:1 Check-in",
        description: "Manager sync",
        systemPrompt: "Notes for 1:1",
        isBuiltin: true,
        createdAt: "2026-12-01T00:00:00Z",
      },
    ];

    render(
      <Sidebar
        {...baseProps([])}
        folders={[]}
        templates={templates}
        selectedFolderId={null}
        onSelectFolder={vi.fn()}
        onUpsertFolder={onUpsertFolder}
      />
    );

    fireEvent.click(screen.getByRole("button", { name: "New folder" }));
    fireEvent.change(screen.getByLabelText("Folder name"), { target: { value: "Directs" } });
    fireEvent.change(screen.getByLabelText("Default template"), {
      target: { value: "tpl-1on1" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Create folder" }));
    expect(onUpsertFolder).toHaveBeenCalledWith({
      name: "Directs",
      color: "#1F5E4B",
      defaultTemplateId: "tpl-1on1",
    });
  });

  it("groups pinned meetings first and toggles pin without selecting the row", () => {
    const pinnedOld = makeMeeting({
      id: "m-pin",
      title: "Pinned Quarterly Sync",
      createdAt: "2025-01-01T09:00:00Z",
      isPinned: true,
    });
    const todayNote = makeMeeting({
      id: "m-today",
      title: "Daily Standup",
      createdAt: new Date().toISOString(),
      isPinned: false,
    });
    const onSelectMeeting = vi.fn();
    const onTogglePin = vi.fn().mockResolvedValue(undefined);

    render(
      <Sidebar
        {...baseProps([pinnedOld, todayNote])}
        onSelectMeeting={onSelectMeeting}
        onTogglePin={onTogglePin}
      />
    );

    const pinnedHeading = screen.getByText("Pinned");
    const todayHeading = screen.getByText("Today");
    expect(
      pinnedHeading.compareDocumentPosition(todayHeading) & Node.DOCUMENT_POSITION_FOLLOWING
    ).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Unpin Pinned Quarterly Sync" }));
    expect(onTogglePin).toHaveBeenCalledWith("m-pin", false);
    expect(onSelectMeeting).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole("button", { name: "Pin Daily Standup" }));
    expect(onTogglePin).toHaveBeenCalledWith("m-today", true);
    expect(onSelectMeeting).not.toHaveBeenCalled();
  });

  it("supports multi-select mode and SidebarBulkBar actions while skipping active recording", async () => {
    const live = makeMeeting({ id: "m-live", title: "Live Call" });
    const first = makeMeeting({ id: "m-1", title: "Design Sync" });
    const second = makeMeeting({ id: "m-2", title: "Sprint Retro" });
    const folders = [
      {
        id: "f-prod",
        name: "Product",
        color: "#1F5E4B",
        meetingCount: 0,
        defaultTemplateId: null,
        createdAt: "2026-12-01T00:00:00Z",
        updatedAt: "2026-12-01T00:00:00Z",
      },
    ];
    const onBulkMoveToFolder = vi.fn().mockResolvedValue(undefined);
    const onBulkAddTag = vi.fn().mockResolvedValue(undefined);
    const onBulkExportBundle = vi.fn().mockResolvedValue(undefined);
    const onRequestBulkDelete = vi.fn();

    render(
      <Sidebar
        {...baseProps([live, first, second])}
        folders={folders}
        recordingMeetingId="m-live"
        onSelectFolder={vi.fn()}
        onBulkMoveToFolder={onBulkMoveToFolder}
        onBulkAddTag={onBulkAddTag}
        onBulkExportBundle={onBulkExportBundle}
        onRequestBulkDelete={onRequestBulkDelete}
      />
    );

    fireEvent.click(screen.getByRole("button", { name: "Select" }));
    expect(screen.getByRole("toolbar", { name: "Bulk meeting actions" })).toBeTruthy();

    // Live recording row must not offer a bulk selection checkbox
    expect(screen.queryByRole("checkbox", { name: "Select Live Call" })).toBeNull();
    fireEvent.click(screen.getByRole("checkbox", { name: "Select Design Sync" }));
    fireEvent.click(screen.getByRole("checkbox", { name: "Select Sprint Retro" }));
    expect(screen.getByText("2 selected")).toBeTruthy();

    // Export Markdown zip (keeps selection mode open)
    fireEvent.click(screen.getByRole("button", { name: "Export selected meetings as Markdown zip" }));
    expect(onBulkExportBundle).toHaveBeenCalledWith(["m-1", "m-2"], "markdown");

    // Wait for busy guard to clear after async export resolves
    const moveSelect = screen.getByLabelText("Move selected meetings to folder") as HTMLSelectElement;
    await waitFor(() => expect(moveSelect.disabled).toBe(false));

    // Move to folder (exits selection mode after async completion)
    fireEvent.change(moveSelect, {
      target: { value: "f-prod" },
    });
    expect(onBulkMoveToFolder).toHaveBeenCalledWith(["m-1", "m-2"], "f-prod");

    // Re-enter selection mode for bulk tag
    fireEvent.click(await screen.findByRole("button", { name: "Select" }));
    fireEvent.click(screen.getByRole("checkbox", { name: "Select Design Sync" }));
    fireEvent.click(screen.getByRole("button", { name: "Add tag to selected meetings" }));
    fireEvent.change(screen.getByLabelText("Tag name for selected meetings"), {
      target: { value: "q1-plan" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Add" }));
    expect(onBulkAddTag).toHaveBeenCalledWith(["m-1"], "q1-plan");

    // Re-enter selection mode for bulk delete
    fireEvent.click(await screen.findByRole("button", { name: "Select" }));
    fireEvent.click(screen.getByRole("checkbox", { name: "Select Sprint Retro" }));
    fireEvent.click(screen.getByRole("button", { name: "Delete selected meetings" }));
    expect(onRequestBulkDelete).toHaveBeenCalledWith(["m-2"]);
  });

  it("renders collapsible upcoming calendar prep and folder export actions", () => {
    const onPrepCalendarEvent = vi.fn().mockResolvedValue(undefined);
    const onExportFolder = vi.fn();
    const filed = makeMeeting({ id: "m-eng", title: "Arch Sync", folderId: "f-eng" });
    const folders = [
      {
        id: "f-eng",
        name: "Engineering",
        color: "#1F5E4B",
        meetingCount: 1,
        defaultTemplateId: null,
        createdAt: "2026-12-01T00:00:00Z",
        updatedAt: "2026-12-01T00:00:00Z",
      },
      {
        id: "f-empty",
        name: "Empty Folder",
        color: "#3B6E8C",
        meetingCount: 0,
        defaultTemplateId: null,
        createdAt: "2026-12-01T00:00:00Z",
        updatedAt: "2026-12-01T00:00:00Z",
      },
    ];
    const upcomingEvents = [
      {
        id: "evt-1",
        title: "Design Review",
        startAt: "2027-01-03T10:00:00Z",
        endAt: "2027-01-03T10:30:00Z",
        attendees: ["Elena Park"],
        location: "Room A",
        url: null,
        source: "ics_file",
        externalId: "ext-1",
        createdAt: "2027-01-01T00:00:00Z",
      },
    ];

    render(
      <Sidebar
        {...baseProps([filed])}
        folders={folders}
        selectedFolderId={null}
        onSelectFolder={vi.fn()}
        onExportFolder={onExportFolder}
        upcomingEvents={upcomingEvents}
        onPrepCalendarEvent={onPrepCalendarEvent}
      />
    );

    // Folder export button appears only when meetingCount > 0
    fireEvent.click(screen.getByRole("button", { name: "Export folder Engineering" }));
    expect(onExportFolder).toHaveBeenCalledWith("f-eng");
    expect(screen.queryByRole("button", { name: "Export folder Empty Folder" })).toBeNull();

    // Collapsible Upcoming disclosure
    const summary = screen.getByText("Upcoming (1)");
    fireEvent.click(summary);
    fireEvent.click(screen.getByRole("button", { name: "Prep note for Design Review" }));
    expect(onPrepCalendarEvent).toHaveBeenCalledWith("evt-1");
  });
});
