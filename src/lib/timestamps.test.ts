import { describe, expect, it } from "vitest";
import { linkifyTimestamps, parseTimestampToSeconds } from "./timestamps";

describe("parseTimestampToSeconds", () => {
  it("parses MM:SS timestamps", () => {
    expect(parseTimestampToSeconds("04:12")).toBe(252);
    expect(parseTimestampToSeconds("0:00")).toBe(0);
    expect(parseTimestampToSeconds("59:59")).toBe(3599);
  });

  it("allows elapsed minutes beyond 59 for long meetings", () => {
    expect(parseTimestampToSeconds("75:30")).toBe(4530);
  });

  it("parses HH:MM:SS timestamps", () => {
    expect(parseTimestampToSeconds("1:02:03")).toBe(3723);
    expect(parseTimestampToSeconds("12:00:00")).toBe(43200);
  });

  it("trims surrounding whitespace", () => {
    expect(parseTimestampToSeconds(" 04:12 ")).toBe(252);
  });

  it("rejects out-of-range seconds and minutes", () => {
    expect(parseTimestampToSeconds("04:60")).toBeNull();
    expect(parseTimestampToSeconds("1:60:00")).toBeNull();
    expect(parseTimestampToSeconds("1:00:60")).toBeNull();
  });

  it("rejects malformed input", () => {
    expect(parseTimestampToSeconds("")).toBeNull();
    expect(parseTimestampToSeconds("abc")).toBeNull();
    expect(parseTimestampToSeconds("12:5")).toBeNull();
    expect(parseTimestampToSeconds("1:2:03")).toBeNull();
    expect(parseTimestampToSeconds("-04:12")).toBeNull();
  });
});

describe("linkifyTimestamps", () => {
  it("returns empty input unchanged", () => {
    expect(linkifyTimestamps("")).toBe("");
  });

  it("leaves plain text without timestamps unchanged", () => {
    expect(linkifyTimestamps("No citations here.")).toBe("No citations here.");
  });

  it("rewrites a standalone citation into a folio-ts link", () => {
    expect(linkifyTimestamps("Decided at [04:12] to ship.")).toBe(
      "Decided at [04:12](#folio-ts-04:12) to ship.",
    );
  });

  it("rewrites a range citation and normalizes the dash", () => {
    expect(linkifyTimestamps("[04:12-05:30]")).toBe("[04:12\u201305:30](#folio-ts-04:12)");
    expect(linkifyTimestamps("[04:12 \u2014 05:30]")).toBe(
      "[04:12\u201305:30](#folio-ts-04:12)",
    );
  });

  it("leaves invalid timestamps untouched", () => {
    expect(linkifyTimestamps("[99:99] later")).toBe("[99:99] later");
  });

  it("leaves fenced code blocks untouched", () => {
    const md = "```\n[04:12]\n```";
    expect(linkifyTimestamps(md)).toBe(md);
  });

  it("leaves inline code untouched", () => {
    expect(linkifyTimestamps("Use `[04:12]` literally")).toBe("Use `[04:12]` literally");
  });

  it("does not double-linkify existing markdown links", () => {
    const md = "[04:12](https://example.com)";
    expect(linkifyTimestamps(md)).toBe(md);
  });

  it("linkifies timestamps outside code while preserving code", () => {
    expect(linkifyTimestamps("[01:00] and `[02:00]`")).toBe(
      "[01:00](#folio-ts-01:00) and `[02:00]`",
    );
  });
});
