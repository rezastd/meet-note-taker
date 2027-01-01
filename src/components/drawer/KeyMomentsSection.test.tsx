import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { MeetingBookmark } from "../../types";
import { KeyMomentsSection } from "./KeyMomentsSection";

const bookmarks: MeetingBookmark[] = [
  {
    id: "bm-1",
    meetingId: "m1",
    timestampMs: 75_000,
    label: "Pricing decision",
    createdAt: "2026-12-31T00:00:00Z",
  },
  {
    id: "bm-2",
    meetingId: "m1",
    timestampMs: 140_000,
    label: "",
    createdAt: "2026-12-31T00:01:00Z",
  },
];

describe("KeyMomentsSection", () => {
  it("renders nothing when there are no bookmarks", () => {
    const { container } = render(
      <KeyMomentsSection bookmarks={[]} onSeekAudio={vi.fn()} />
    );
    expect(container.firstChild).toBeNull();
  });

  it("lists bookmarks, seeks on click, edits inline, and deletes", async () => {
    const onSeekAudio = vi.fn();
    const onUpdateBookmark = vi.fn().mockResolvedValue(undefined);
    const onDeleteBookmark = vi.fn().mockResolvedValue(undefined);

    render(
      <KeyMomentsSection
        bookmarks={bookmarks}
        onSeekAudio={onSeekAudio}
        onUpdateBookmark={onUpdateBookmark}
        onDeleteBookmark={onDeleteBookmark}
      />
    );

    expect(screen.getByText("Key moments (2)")).toBeTruthy();
    expect(screen.getByText("Pricing decision")).toBeTruthy();
    expect(screen.getByText("Untitled moment")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Jump to bookmark 01:15" }));
    expect(onSeekAudio).toHaveBeenCalledWith(75);

    fireEvent.click(screen.getByRole("button", { name: "Edit bookmark 02:20" }));
    const input = screen.getByLabelText("Bookmark label");
    fireEvent.change(input, { target: { value: "Launch date" } });
    fireEvent.click(screen.getByRole("button", { name: "Save bookmark 02:20" }));

    await waitFor(() => {
      expect(onUpdateBookmark).toHaveBeenCalledWith("bm-2", "Launch date");
    });

    fireEvent.click(screen.getByRole("button", { name: "Delete bookmark 01:15" }));
    expect(onDeleteBookmark).toHaveBeenCalledWith("bm-1");
  });
});
