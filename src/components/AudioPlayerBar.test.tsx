import React from "react";
import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Speaker, TranscriptSegment } from "../types";
import { AudioPlayerBar } from "./AudioPlayerBar";

const speakers: Speaker[] = [
  {
    id: "sp1",
    meetingId: "m1",
    speakerKey: "you",
    displayName: "You",
    color: "#1F5E4B",
  },
  {
    id: "sp2",
    meetingId: "m1",
    speakerKey: "remote_0",
    displayName: "Elena",
    color: "#3B6E8C",
  },
];

const segments: TranscriptSegment[] = [
  {
    id: "s1",
    meetingId: "m1",
    channel: "mic",
    speakerKey: "you",
    startMs: 0,
    endMs: 4000,
    text: "Hello",
    isFinal: true,
    pass: "final",
  },
  {
    id: "s2",
    meetingId: "m1",
    channel: "mic",
    speakerKey: "you",
    startMs: 4200,
    endMs: 8000,
    text: "Still me",
    isFinal: true,
    pass: "final",
  },
  {
    id: "s3",
    meetingId: "m1",
    channel: "system",
    speakerKey: "remote_0",
    startMs: 12000,
    endMs: 20000,
    text: "Hi there",
    isFinal: true,
    pass: "final",
  },
];

describe("AudioPlayerBar", () => {
  beforeEach(() => {
    localStorage.clear();
    vi.spyOn(window.HTMLMediaElement.prototype, "play").mockResolvedValue(undefined);
  });

  it("renders direct 0.5x-2x speed selector and persists choice", () => {
    const audioRef = React.createRef<HTMLAudioElement>();
    render(
      <AudioPlayerBar
        audioRef={audioRef}
        audioSrc="http://127.0.0.1:4321/audio/m1"
        fallbackDurationSecs={60}
        onPlaybackUpdate={vi.fn()}
      />
    );

    const select = screen.getByLabelText("Playback speed") as HTMLSelectElement;
    expect(Array.from(select.options).map((o) => o.value)).toEqual([
      "0.5",
      "0.75",
      "1",
      "1.25",
      "1.5",
      "1.75",
      "2",
    ]);

    fireEvent.change(select, { target: { value: "1.5" } });
    expect(select.value).toBe("1.5");
    expect(localStorage.getItem("folio.playbackRate")).toBe("1.5");

    // Keyboard bracket shortcuts step speed up and down
    fireEvent.keyDown(screen.getByRole("region", { name: "Audio playback controls" }), {
      key: "]",
    });
    expect(select.value).toBe("1.75");
    fireEvent.keyDown(screen.getByRole("region", { name: "Audio playback controls" }), {
      key: "[",
    });
    expect(select.value).toBe("1.5");
  });

  it("exposes aria-valuetext, coalesced speaker timeline spans, and bookmark seeking", () => {
    const audioRef = React.createRef<HTMLAudioElement>();
    const onPlaybackUpdate = vi.fn();
    render(
      <AudioPlayerBar
        audioRef={audioRef}
        audioSrc="http://127.0.0.1:4321/audio/m1"
        fallbackDurationSecs={60}
        segments={segments}
        speakers={speakers}
        bookmarks={[
          {
            id: "b1",
            meetingId: "m1",
            timestampMs: 30_000,
            label: "Pricing",
            createdAt: "2026-12-31T00:00:00Z",
          },
        ]}
        onPlaybackUpdate={onPlaybackUpdate}
      />
    );

    const slider = screen.getByRole("slider", { name: "Seek recording" });
    expect(slider.getAttribute("aria-valuetext")).toBe("00:00 of 01:00");
    expect(slider.className).toContain("folio-timeline-range");

    const timeline = screen.getByTestId("speaker-timeline");
    // Adjacent same-speaker segments (0-4s and 4.2-8s) coalesce into 1 span + Elena's span = 2
    expect(timeline.querySelectorAll('[data-speaker-span="true"]')).toHaveLength(2);

    fireEvent.click(screen.getByRole("button", { name: /Jump to bookmark.*00:30.*Pricing/ }));
    expect(onPlaybackUpdate).toHaveBeenCalledWith(30_000, false);
  });

  it("bookmarks the current playback position when the star button is clicked", () => {
    const audioRef = React.createRef<HTMLAudioElement>();
    const onAddBookmark = vi.fn();
    render(
      <AudioPlayerBar
        audioRef={audioRef}
        audioSrc="http://127.0.0.1:4321/audio/m1"
        fallbackDurationSecs={60}
        onPlaybackUpdate={vi.fn()}
        onAddBookmark={onAddBookmark}
      />
    );

    const slider = screen.getByRole("slider", { name: "Seek recording" });
    fireEvent.change(slider, { target: { value: "24" } });
    fireEvent.click(screen.getByRole("button", { name: "Bookmark current playback position" }));
    expect(onAddBookmark).toHaveBeenCalledWith(24_000);
  });
});
