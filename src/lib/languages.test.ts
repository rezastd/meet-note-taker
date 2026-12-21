import { describe, expect, it } from "vitest";
import { AUDIO_LANGUAGES, SUMMARY_LANGUAGES } from "./languages";

// The exact code lists are a contract with the Rust backend, which stores
// these values on meetings/settings and passes audio codes to STT providers.
describe("AUDIO_LANGUAGES", () => {
  it("starts with the auto-detect sentinel", () => {
    expect(AUDIO_LANGUAGES[0]).toEqual({ code: "auto", label: "Auto-detect" });
  });

  it("has unique codes and non-empty labels", () => {
    const codes = AUDIO_LANGUAGES.map((l) => l.code);
    expect(new Set(codes).size).toBe(codes.length);
    for (const lang of AUDIO_LANGUAGES) {
      expect(lang.label.trim().length).toBeGreaterThan(0);
    }
  });

  it("matches the backend-supported audio language codes", () => {
    expect(AUDIO_LANGUAGES.map((l) => l.code)).toEqual([
      "auto",
      "en",
      "id",
      "vi",
      "es",
      "fr",
      "de",
      "ja",
      "ko",
      "zh",
    ]);
  });
});

describe("SUMMARY_LANGUAGES", () => {
  it("starts with the match-transcript sentinel", () => {
    expect(SUMMARY_LANGUAGES[0]).toEqual({ code: "same", label: "Match transcript" });
  });

  it("has unique codes", () => {
    const codes = SUMMARY_LANGUAGES.map((l) => l.code);
    expect(new Set(codes).size).toBe(codes.length);
  });

  it("matches the backend-supported summary language values", () => {
    expect(SUMMARY_LANGUAGES.map((l) => l.code)).toEqual([
      "same",
      "English",
      "Bahasa Indonesia",
      "Vietnamese",
      "Spanish",
      "French",
      "German",
      "Japanese",
      "Korean",
      "Chinese",
    ]);
  });
});
