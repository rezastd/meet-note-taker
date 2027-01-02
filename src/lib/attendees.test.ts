import { describe, expect, it } from "vitest";
import {
  attendeeDisplayName,
  attendeeEmailAddress,
  isPlausibleEmailAddress,
} from "./attendees";

describe("attendee helpers", () => {
  it("splits Name <email> entries for display and addressing", () => {
    expect(attendeeDisplayName("Elena Park <elena@example.com>")).toBe("Elena Park");
    expect(attendeeEmailAddress("Elena Park <elena@example.com>")).toBe(
      "elena@example.com"
    );
  });

  it("treats bare emails as their own display name and address", () => {
    expect(attendeeDisplayName("sam@example.com")).toBe("sam@example.com");
    expect(attendeeEmailAddress("sam@example.com")).toBe("sam@example.com");
  });

  it("leaves name-only attendees without an address", () => {
    expect(attendeeDisplayName("Sam Ortiz")).toBe("Sam Ortiz");
    expect(attendeeEmailAddress("Sam Ortiz")).toBeNull();
  });

  it("validates plausible addresses", () => {
    expect(isPlausibleEmailAddress("a@b.co")).toBe(true);
    expect(isPlausibleEmailAddress("not an email")).toBe(false);
    expect(isPlausibleEmailAddress("missing-at.example.com")).toBe(false);
    expect(isPlausibleEmailAddress("@example.com")).toBe(false);
  });
});
