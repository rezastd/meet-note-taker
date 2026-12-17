const TIMESTAMP_REGEX = /^(\d{1,2}):(\d{2})(?::(\d{2}))?$/;
const INLINE_TIMESTAMP_PATTERN =
  /\[(\d{1,2}:\d{2}(?::\d{2})?)(?:\s*[-\u2013\u2014]\s*(\d{1,2}:\d{2}(?::\d{2})?))?\](?!\(|\[)/g;
const CODE_SEGMENT_SPLIT = /(```[\s\S]*?```|`[^`\n]+`)/g;

/**
 * Parses a `MM:SS` or `HH:MM:SS` timestamp into total seconds.
 * Returns `null` if the string is malformed or has out-of-range minutes/seconds.
 */
export function parseTimestampToSeconds(raw: string): number | null {
  const match = TIMESTAMP_REGEX.exec(raw.trim());
  if (!match) return null;

  if (match[3] !== undefined) {
    const hours = Number(match[1]);
    const mins = Number(match[2]);
    const secs = Number(match[3]);
    if (mins >= 60 || secs >= 60) return null;
    return hours * 3600 + mins * 60 + secs;
  }

  const mins = Number(match[1]);
  const secs = Number(match[2]);
  if (secs >= 60) return null;
  return mins * 60 + secs;
}

/**
 * Rewrites standalone `[MM:SS]` or `[MM:SS-MM:SS]` timestamp citations in Markdown
 * into `#folio-ts-...` links while leaving fenced and inline code untouched.
 */
export function linkifyTimestamps(markdown: string): string {
  if (!markdown) return markdown;
  const parts = markdown.split(CODE_SEGMENT_SPLIT);
  return parts
    .map((part, idx) => {
      if (idx % 2 === 1) return part;
      return part.replace(INLINE_TIMESTAMP_PATTERN, (full, start: string, end?: string) => {
        if (parseTimestampToSeconds(start) === null) {
          return full;
        }
        const label = end && parseTimestampToSeconds(end) !== null ? `${start}\u2013${end}` : start;
        return `[${label}](#folio-ts-${start})`;
      });
    })
    .join("");
}
