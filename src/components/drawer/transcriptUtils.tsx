import React from "react";
import type { Speaker, TranscriptSegment } from "../../types";

export function formatMs(ms: number): string {
  const totalSecs = Math.max(0, Math.floor(ms / 1000));
  const m = Math.floor(totalSecs / 60);
  const s = totalSecs % 60;
  return `${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
}

export function renderHighlightedText(text: string, needle: string): React.ReactNode {
  const q = needle.trim();
  if (!q) return text;
  const lowerText = text.toLowerCase();
  const lowerQ = q.toLowerCase();
  const nodes: React.ReactNode[] = [];
  let cursor = 0;
  let idx = lowerText.indexOf(lowerQ, cursor);
  let key = 0;
  while (idx !== -1) {
    if (idx > cursor) {
      nodes.push(text.slice(cursor, idx));
    }
    nodes.push(
      <mark key={key++} className="folio-transcript-mark">
        {text.slice(idx, idx + q.length)}
      </mark>
    );
    cursor = idx + q.length;
    idx = lowerText.indexOf(lowerQ, cursor);
  }
  if (cursor < text.length) {
    nodes.push(text.slice(cursor));
  }
  return nodes.length > 0 ? nodes : text;
}

export function filterTranscriptSegments(
  segments: TranscriptSegment[],
  speakerMap: Map<string, Speaker>,
  selectedSpeaker: string | null,
  searchNeedle: string
): TranscriptSegment[] {
  return segments.filter((seg) => {
    if (selectedSpeaker && seg.speakerKey !== selectedSpeaker) return false;
    if (!searchNeedle) return true;
    const spName = speakerMap.get(seg.speakerKey)?.displayName || seg.speakerKey;
    return (
      seg.text.toLowerCase().includes(searchNeedle) ||
      spName.toLowerCase().includes(searchNeedle)
    );
  });
}

export function findActiveSegmentId(
  segments: TranscriptSegment[],
  playbackTimeMs: number | null,
  isAudioPlaying: boolean
): string | null {
  if (playbackTimeMs === null || (!isAudioPlaying && playbackTimeMs <= 0)) {
    return null;
  }
  const exact = segments.find(
    (s) => playbackTimeMs >= s.startMs && playbackTimeMs <= s.endMs
  );
  if (exact) return exact.id;
  if (!isAudioPlaying) return null;

  for (let i = segments.length - 1; i >= 0; i--) {
    const s = segments[i];
    if (s.startMs <= playbackTimeMs && playbackTimeMs - s.endMs <= 2500) {
      return s.id;
    }
  }
  return null;
}

export function findJumpTargetSegment(
  segments: TranscriptSegment[],
  targetMs: number
): TranscriptSegment | null {
  if (segments.length === 0) return null;
  const exact = segments.find((s) => targetMs >= s.startMs && targetMs <= s.endMs);
  if (exact) return exact;

  return segments.reduce((best, cur) =>
    Math.abs(cur.startMs - targetMs) < Math.abs(best.startMs - targetMs) ? cur : best
  );
}

export function shouldClearSearchForJump(
  searchQuery: string,
  target: TranscriptSegment,
  speakers: Speaker[]
): boolean {
  const q = searchQuery.trim().toLowerCase();
  if (!q) return false;
  const spName =
    speakers.find((s) => s.speakerKey === target.speakerKey)?.displayName ?? target.speakerKey;
  return !target.text.toLowerCase().includes(q) && !spName.toLowerCase().includes(q);
}

export function getEmptyTranscriptMessage(status: string, hasFilter: boolean): string {
  if (status === "recording") {
    return "Listening... Live transcript lines will appear after each phrase.";
  }
  if (hasFilter) {
    return "No transcript lines match your filter.";
  }
  return "No transcript yet. Record a meeting or import an audio/video file.";
}
