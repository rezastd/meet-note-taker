import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const mockApi = vi.hoisted(() => ({
  getRecordingStatus: vi.fn(),
  pauseRecording: vi.fn(),
  resumeRecording: vi.fn(),
  addMeetingBookmark: vi.fn(),
  setCallPillExpanded: vi.fn(),
  appendRecordingQuickNote: vi.fn(),
  showMainWindow: vi.fn(),
  stopRecording: vi.fn(),
}));

const mockListenEvent = vi.hoisted(() => vi.fn());

vi.mock("../lib", () => ({
  api: mockApi,
  isTauriEnv: () => false,
  listenEvent: mockListenEvent,
}));

import { CallPillApp } from "./CallPillApp";

describe("CallPillApp", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mockApi.getRecordingStatus.mockResolvedValue({
      isRecording: true,
      isPaused: false,
      meetingId: "m-1",
    });
    mockApi.pauseRecording.mockResolvedValue({ isRecording: true, isPaused: true, meetingId: "m-1" });
    mockApi.resumeRecording.mockResolvedValue({ isRecording: true, isPaused: false, meetingId: "m-1" });
    mockApi.addMeetingBookmark.mockResolvedValue({
      id: "b-1",
      meetingId: "m-1",
      timestampMs: 10_000,
      label: "",
      createdAt: "2026-12-31T00:00:00Z",
    });
    mockApi.setCallPillExpanded.mockResolvedValue(undefined);
    mockApi.appendRecordingQuickNote.mockResolvedValue({
      meetingId: "m-1",
      line: "- [00:10] Ship Wave 2",
      manualNotes: "- [00:10] Ship Wave 2",
    });
    mockApi.showMainWindow.mockResolvedValue(undefined);
    mockApi.stopRecording.mockResolvedValue("m-1");
    mockListenEvent.mockResolvedValue(() => {});
  });

  it("handles pause/resume, bookmark, open main window, and stop actions", async () => {
    render(<CallPillApp />);

    fireEvent.click(screen.getByRole("button", { name: "Pause recording" }));
    await waitFor(() => expect(mockApi.pauseRecording).toHaveBeenCalledTimes(1));

    fireEvent.click(await screen.findByRole("button", { name: "Resume recording" }));
    await waitFor(() => expect(mockApi.resumeRecording).toHaveBeenCalledTimes(1));

    fireEvent.click(screen.getByRole("button", { name: "Bookmark key moment" }));
    await waitFor(() => expect(mockApi.addMeetingBookmark).toHaveBeenCalledTimes(1));

    fireEvent.click(screen.getByRole("button", { name: "Open Folio window" }));
    expect(mockApi.showMainWindow).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getByRole("button", { name: "Stop recording" }));
    await waitFor(() => {
      expect(mockApi.stopRecording).toHaveBeenCalledWith(true);
      expect(mockApi.showMainWindow).toHaveBeenCalledTimes(2);
    });
  });

  it("expands Quick Jot, guards IME Enter, submits notes, and collapses on Escape", async () => {
    render(<CallPillApp />);

    fireEvent.click(screen.getByRole("button", { name: "Quick jot note" }));
    await waitFor(() => expect(mockApi.setCallPillExpanded).toHaveBeenCalledWith(true));

    const input = screen.getByLabelText("Quick jot note input") as HTMLInputElement;
    fireEvent.change(input, { target: { value: "Ship Wave 2" } });

    fireEvent.keyDown(input, { key: "Enter", isComposing: true });
    expect(mockApi.appendRecordingQuickNote).not.toHaveBeenCalled();

    fireEvent.keyDown(input, { key: "Enter", keyCode: 229 });
    expect(mockApi.appendRecordingQuickNote).not.toHaveBeenCalled();

    fireEvent.keyDown(input, { key: "Enter" });
    await waitFor(() =>
      expect(mockApi.appendRecordingQuickNote).toHaveBeenCalledWith("Ship Wave 2")
    );
    await waitFor(() => expect(input.value).toBe(""));

    fireEvent.keyDown(input, { key: "Escape" });
    await waitFor(() => expect(mockApi.setCallPillExpanded).toHaveBeenCalledWith(false));
    expect(screen.queryByLabelText("Quick jot note input")).toBeNull();
  });
});
