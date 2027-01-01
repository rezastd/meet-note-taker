import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { NoteRevision, Template } from "../../types";
import { NoteHistoryPanel } from "./NoteHistoryPanel";

const templates: Template[] = [
  {
    id: "tpl-general",
    name: "General Meeting",
    description: "Default notes",
    systemPrompt: "Summarize",
    isBuiltin: true,
    createdAt: "2026-12-01T00:00:00Z",
  },
];

const revisions: NoteRevision[] = [
  {
    id: "rev-2",
    meetingId: "m1",
    templateId: "tpl-general",
    content: "## Newer Snapshot\n- Decision A [00:15]",
    source: "before_restore",
    createdAt: "2026-12-31T12:30:00Z",
  },
  {
    id: "rev-1",
    meetingId: "m1",
    templateId: "tpl-general",
    content: "## Older Snapshot\n- Action item B",
    source: "before_enhance",
    createdAt: "2026-12-31T12:00:00Z",
  },
];

describe("NoteHistoryPanel", () => {
  it("renders nothing when there are no revisions", () => {
    const { container } = render(
      <NoteHistoryPanel
        revisions={[]}
        templates={templates}
        onRestore={vi.fn().mockResolvedValue(undefined)}
        onJumpToTimestamp={vi.fn()}
      />
    );
    expect(container.firstChild).toBeNull();
  });

  it("lists snapshots, previews markdown, and invokes onRestore", async () => {
    const onRestore = vi.fn().mockResolvedValue(undefined);
    const onJumpToTimestamp = vi.fn();

    render(
      <NoteHistoryPanel
        revisions={revisions}
        templates={templates}
        onRestore={onRestore}
        onJumpToTimestamp={onJumpToTimestamp}
      />
    );

    const toggle = screen.getByRole("button", { name: /History\s*2/ });
    expect(toggle.getAttribute("aria-expanded")).toBe("false");
    fireEvent.click(toggle);
    expect(toggle.getAttribute("aria-expanded")).toBe("true");

    expect(screen.getByText("Before restore")).toBeTruthy();
    expect(screen.getByText("Before enhance")).toBeTruthy();
    expect(screen.getByText("Newer Snapshot")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: /00:15/ }));
    expect(onJumpToTimestamp).toHaveBeenCalledWith(15);

    const previewButtons = screen.getAllByRole("button", { name: /^Preview snapshot from/ });
    fireEvent.click(previewButtons[1]);
    expect(screen.getByText("Older Snapshot")).toBeTruthy();

    const restoreButtons = screen.getAllByRole("button", { name: /^Restore snapshot from/ });
    fireEvent.click(restoreButtons[1]);
    await waitFor(() => {
      expect(onRestore).toHaveBeenCalledWith("rev-1");
    });
  });
});
