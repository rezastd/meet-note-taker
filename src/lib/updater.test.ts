import { describe, expect, it } from "vitest";
import { isSkippedVersion, shouldAutoCheckUpdates, trimNotes } from "./updater";

describe("shouldAutoCheckUpdates", () => {
  const open = {
    strictLocalOnly: false,
    onboardingCompleted: true,
    alreadyChecked: false,
  };

  it("allows the automatic check when all gates are open", () => {
    expect(shouldAutoCheckUpdates(open)).toBe(true);
  });

  it("blocks the check under Strict Local-Only Mode", () => {
    expect(shouldAutoCheckUpdates({ ...open, strictLocalOnly: true })).toBe(false);
  });

  it("blocks the check before onboarding completes", () => {
    expect(shouldAutoCheckUpdates({ ...open, onboardingCompleted: false })).toBe(false);
  });

  it("blocks repeat checks within the same session", () => {
    expect(shouldAutoCheckUpdates({ ...open, alreadyChecked: true })).toBe(false);
  });
});

describe("isSkippedVersion", () => {
  it("matches only the exact skipped version", () => {
    expect(isSkippedVersion("0.2.0", "0.2.0")).toBe(true);
    expect(isSkippedVersion("0.2.1", "0.2.0")).toBe(false);
  });

  it("never matches when nothing was skipped", () => {
    expect(isSkippedVersion("0.2.0", null)).toBe(false);
  });
});

describe("trimNotes", () => {
  it("returns null for missing or whitespace-only bodies", () => {
    expect(trimNotes(undefined)).toBeNull();
    expect(trimNotes(null)).toBeNull();
    expect(trimNotes("  \n ")).toBeNull();
  });

  it("collapses whitespace for short notes", () => {
    expect(trimNotes("Adds dark mode.\n\nAnd  fixes\tbugs.")).toBe(
      "Adds dark mode. And fixes bugs.",
    );
  });

  it("truncates long notes with an ellipsis", () => {
    const long = "word ".repeat(60).trim();
    const trimmed = trimNotes(long, 50);
    expect(trimmed).not.toBeNull();
    expect(trimmed!.length).toBeLessThanOrEqual(50);
    expect(trimmed!.endsWith("\u2026")).toBe(true);
  });
});
