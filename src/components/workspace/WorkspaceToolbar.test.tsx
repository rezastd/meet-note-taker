import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { MeetingDetail } from "../../types";
import { WorkspaceToolbar } from "./WorkspaceToolbar";

function makeMeeting(enhancedNotes: string): MeetingDetail {
  return {
    id: "m1",
    title: "Design Review",
    createdAt: "2027-01-02T10:00:00Z",
    updatedAt: "2027-01-02T11:00:00Z",
    durationSecs: 3600,
    status: "completed",
    audioPath: null,
    localOnly: false,
    language: "auto",
    summaryLanguage: "same",
    templateId: "general",
    manualNotes: "",
    enhancedNotes,
    sourceType: "live",
    tags: [],
    folderId: null,
    isPinned: false,
    speakers: [],
    segments: [],
    qaMessages: [],
    actionItems: [],
    calendarEventId: null,
    bookmarks: [],
  };
}

function renderToolbar(meeting: MeetingDetail, onEmailSummary = vi.fn()) {
  render(
    <WorkspaceToolbar
      meeting={meeting}
      templates={[
        {
          id: "general",
          name: "General Meeting",
          description: "",
          systemPrompt: "",
          isBuiltin: true,
          createdAt: "",
        },
      ]}
      viewMode="enhanced"
      isSidebarOpen
      isDrawerOpen
      isEnhancing={false}
      copied={false}
      liveNotesEnabled={false}
      liveNotesIntervalSecs={60}
      liveNotesStatusText={null}
      liveNotesErrorText={null}
      syncTargets={[]}
      syncStates={[]}
      isSyncing={false}
      onOpenSidebar={vi.fn()}
      onOpenDrawer={vi.fn()}
      onChangeViewMode={vi.fn()}
      onUpdateMeeting={vi.fn().mockResolvedValue(undefined)}
      onEnhanceNotes={vi.fn().mockResolvedValue(undefined)}
      onCancelEnhance={vi.fn()}
      onToggleLiveNotes={vi.fn().mockResolvedValue(undefined)}
      onCopy={vi.fn().mockResolvedValue(undefined)}
      onExportMarkdown={vi.fn()}
      onExportHtml={vi.fn()}
      onPrintMeeting={vi.fn()}
      onSyncNow={vi.fn().mockResolvedValue(undefined)}
      onOpenSyncSettings={vi.fn()}
      onEmailSummary={onEmailSummary}
    />
  );
  return onEmailSummary;
}

describe("WorkspaceToolbar Email summary action", () => {
  it("is disabled until enhanced notes exist", () => {
    renderToolbar(makeMeeting(""));
    const button = screen.getByRole("button", {
      name: "Email summary",
    }) as HTMLButtonElement;
    expect(button.disabled).toBe(true);
  });

  it("opens the compose flow once notes exist", () => {
    const onEmailSummary = renderToolbar(makeMeeting("## Summary\nDone"));
    const button = screen.getByRole("button", {
      name: "Email summary",
    }) as HTMLButtonElement;
    expect(button.disabled).toBe(false);
    fireEvent.click(button);
    expect(onEmailSummary).toHaveBeenCalledTimes(1);
  });
});
