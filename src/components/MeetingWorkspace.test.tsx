import { describe, expect, it } from "vitest";
import { shouldShowEmailPrompt } from "./MeetingWorkspace";

describe("shouldShowEmailPrompt", () => {
  const ready = {
    localOnly: false,
    enhancedNotes: "## Summary\nDone",
    notesBefore: "",
    alreadyDismissed: false,
  };

  it("shows when new enhanced notes land on a hybrid meeting", () => {
    expect(shouldShowEmailPrompt(ready)).toBe(true);
    expect(shouldShowEmailPrompt({ ...ready, notesBefore: "v1" })).toBe(true);
  });

  it("never shows for local-only meetings", () => {
    expect(shouldShowEmailPrompt({ ...ready, localOnly: true })).toBe(false);
  });

  it("stays quiet when notes are unchanged, empty, or already dismissed", () => {
    expect(
      shouldShowEmailPrompt({ ...ready, notesBefore: ready.enhancedNotes })
    ).toBe(false);
    expect(shouldShowEmailPrompt({ ...ready, enhancedNotes: "  " })).toBe(false);
    expect(shouldShowEmailPrompt({ ...ready, alreadyDismissed: true })).toBe(false);
  });
});
