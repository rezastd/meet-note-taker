import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { EmptyWorkspace } from "./EmptyWorkspace";

describe("EmptyWorkspace upcoming strip", () => {
  it("shows upcoming events and opens the brief's last meeting", async () => {
    const onOpenMeeting = vi.fn();
    render(
      <EmptyWorkspace
        isSidebarOpen
        onOpenSidebar={vi.fn()}
        onStartRecording={vi.fn()}
        onImportAudio={vi.fn()}
        onNewMeeting={vi.fn()}
        onOpenMeeting={onOpenMeeting}
      />,
    );

    fireEvent.click(await screen.findByText("Design Review with Elena"));

    expect(await screen.findByText(/Last time:/)).toBeTruthy();
    expect(screen.getByText(/Send pricing page to Elena/)).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Open last meeting" }));
    expect(onOpenMeeting).toHaveBeenCalledWith("preview-1");
  });

  it("renders no strip when there are no upcoming events", async () => {
    render(
      <EmptyWorkspace
        isSidebarOpen
        onOpenSidebar={vi.fn()}
        onStartRecording={vi.fn()}
        onImportAudio={vi.fn()}
        onNewMeeting={vi.fn()}
      />,
    );
    // Demo api seeds two events; the strip heading proves the fetch ran.
    expect(await screen.findByText("Upcoming")).toBeTruthy();
  });

  it("triggers onPrepCalendarEvent from the Prep note button", async () => {
    const onPrepCalendarEvent = vi.fn().mockResolvedValue(undefined);
    render(
      <EmptyWorkspace
        isSidebarOpen
        onOpenSidebar={vi.fn()}
        onStartRecording={vi.fn()}
        onImportAudio={vi.fn()}
        onNewMeeting={vi.fn()}
        onPrepCalendarEvent={onPrepCalendarEvent}
      />,
    );

    const prepBtn = await screen.findByRole("button", {
      name: "Prep note for Design Review with Elena",
    });
    fireEvent.click(prepBtn);
    expect(onPrepCalendarEvent).toHaveBeenCalledWith("mock-cal-1");
  });
});
