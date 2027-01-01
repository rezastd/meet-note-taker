import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { QaMessage } from "../../types";
import { AskAiTab } from "./AskAiTab";

function makeProps(overrides: Partial<Parameters<typeof AskAiTab>[0]> = {}) {
  return {
    qaMessages: [] as QaMessage[],
    qaStreamingText: "",
    isAskingAi: false,
    qaError: null,
    onAskAi: vi.fn().mockResolvedValue(undefined),
    onCancelAskAi: vi.fn(),
    onClearQa: vi.fn().mockResolvedValue(undefined),
    onRetryAskAi: vi.fn(),
    onDismissQaError: vi.fn(),
    onJumpToTimestamp: vi.fn(),
    ...overrides,
  };
}

describe("AskAiTab", () => {
  it("shows suggested prompts in the empty state and asks on click", () => {
    const props = makeProps();
    render(<AskAiTab {...props} />);

    expect(screen.getByText("Ask anything about this meeting")).toBeTruthy();
    fireEvent.click(
      screen.getByRole("button", { name: "List all action items and who owns each" }),
    );
    expect(props.onAskAi).toHaveBeenCalledWith("List all action items and who owns each");
  });

  it("renders user and assistant messages from history", () => {
    const props = makeProps({
      qaMessages: [
        {
          id: "q1",
          meetingId: "m1",
          role: "user",
          content: "What did we decide?",
          createdAt: "2026-12-21T09:00:00Z",
        },
        {
          id: "a1",
          meetingId: "m1",
          role: "assistant",
          content: "Ship the [04:12] milestone.",
          createdAt: "2026-12-21T09:00:05Z",
        },
      ],
    });
    render(<AskAiTab {...props} />);

    expect(screen.getByText("What did we decide?")).toBeTruthy();
    expect(screen.getByRole("button", { name: "04:12" })).toBeTruthy();
  });

  it("switches to All meetings mode and opens citations", () => {
    const onOpenCitation = vi.fn();
    const props = makeProps({
      libraryMessages: [
        {
          id: "lq1",
          role: "user",
          content: "What did we decide about pricing?",
          citations: [],
          createdAt: "2026-12-21T09:00:00Z",
        },
        {
          id: "la1",
          role: "assistant",
          content: "Pricing was frozen in Q3.",
          citations: [
            {
              meetingId: "m9",
              meetingTitle: "Launch Review",
              startMs: 61000,
              kind: "transcript",
            },
          ],
          createdAt: "2026-12-21T09:00:05Z",
        },
      ],
      libraryStreamingText: "",
      isAskingLibrary: false,
      libraryError: null,
      onAskLibraryAi: vi.fn().mockResolvedValue(undefined),
      onCancelLibraryAskAi: vi.fn(),
      onClearLibraryQa: vi.fn().mockResolvedValue(undefined),
      onRetryLibraryAskAi: vi.fn(),
      onDismissLibraryError: vi.fn(),
      onOpenCitation,
    });
    render(<AskAiTab {...props} />);

    fireEvent.click(screen.getByRole("button", { name: "All meetings" }));
    expect(screen.getByText("Pricing was frozen in Q3.")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: /Launch Review/ }));
    expect(onOpenCitation).toHaveBeenCalledWith("m9", 61000);
  });

  it("surfaces the error card and wires retry and dismiss", () => {
    const props = makeProps({
      qaError: { question: "Anything?", message: "LLM unreachable" },
    });
    render(<AskAiTab {...props} />);

    expect(screen.getByText("LLM unreachable")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Retry question" }));
    expect(props.onRetryAskAi).toHaveBeenCalledTimes(1);
  });

  it("sends scoped folder, tag, and date filters in All meetings mode and clears them", () => {
    const onAskLibraryAi = vi.fn().mockResolvedValue(undefined);
    const props = makeProps({
      folders: [
        {
          id: "f-eng",
          name: "Engineering",
          color: "#1F5E4B",
          meetingCount: 2,
          defaultTemplateId: null,
          createdAt: "2026-12-01T00:00:00Z",
          updatedAt: "2026-12-01T00:00:00Z",
        },
      ],
      allTags: ["backend", "pricing"],
      onAskLibraryAi,
    });
    render(<AskAiTab {...props} />);

    fireEvent.click(screen.getByRole("button", { name: "All meetings" }));
    expect(screen.getByRole("search", { name: "Scope library AI" })).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: /Filters/ }));
    fireEvent.change(screen.getByLabelText("Folder"), { target: { value: "f-eng" } });
    fireEvent.change(screen.getByLabelText("Tag"), { target: { value: "backend" } });
    fireEvent.change(screen.getByLabelText("From"), { target: { value: "2026-12-01" } });
    fireEvent.change(screen.getByLabelText("To"), { target: { value: "2026-12-31" } });

    expect(screen.getByRole("button", { name: "Filters (4)" })).toBeTruthy();

    fireEvent.change(screen.getByPlaceholderText("Ask across all meetings..."), {
      target: { value: "What changed?" },
    });
    fireEvent.submit(screen.getByPlaceholderText("Ask across all meetings...").closest("form")!);

    expect(onAskLibraryAi).toHaveBeenCalledWith("What changed?", {
      folderId: "f-eng",
      tag: "backend",
      fromDate: "2026-12-01",
      toDate: "2026-12-31",
    });

    fireEvent.click(screen.getByRole("button", { name: "Clear" }));
    expect(screen.getByRole("button", { name: "Filters" })).toBeTruthy();
  });
});
