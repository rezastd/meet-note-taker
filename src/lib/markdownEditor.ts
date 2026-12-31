export interface EditorRange {
  value: string;
  selectionStart: number;
  selectionEnd: number;
}

export type LinePrefixKind = "heading" | "bullet" | "checklist";

const LIST_LINE_RE = /^(\s*)(?:- \[[ xX]\] |[-*] |\d+[.)] )/;
const CHECKLIST_RE = /^(\s*)- \[[ xX]\] (.*)$/;
const BULLET_RE = /^(\s*)([-*]) (.*)$/;
const ORDERED_RE = /^(\s*)(\d+)([.)]) (.*)$/;
const URL_RE = /^https?:\/\/\S+$/i;

export function formatTimestampTag(seconds: number): string {
  const safe = Math.max(0, Math.floor(seconds));
  const h = Math.floor(safe / 3600);
  const m = Math.floor((safe % 3600) / 60);
  const s = safe % 60;
  const pad = (n: number) => String(n).padStart(2, "0");
  return h > 0 ? `[${h}:${pad(m)}:${pad(s)}]` : `[${pad(m)}:${pad(s)}]`;
}

export function wrapSelection(
  value: string,
  start: number,
  end: number,
  prefix: string,
  suffix: string,
  placeholder: string
): EditorRange {
  const selected = value.slice(start, end);
  // Unwrap if the surrounding text already has the delimiters.
  if (
    start >= prefix.length &&
    value.slice(start - prefix.length, start) === prefix &&
    value.slice(end, end + suffix.length) === suffix
  ) {
    const next =
      value.slice(0, start - prefix.length) + selected + value.slice(end + suffix.length);
    return {
      value: next,
      selectionStart: start - prefix.length,
      selectionEnd: end - prefix.length,
    };
  }
  // Unwrap if the selected text itself includes the delimiters.
  if (
    selected.length >= prefix.length + suffix.length &&
    selected.startsWith(prefix) &&
    selected.endsWith(suffix)
  ) {
    const inner = selected.slice(prefix.length, selected.length - suffix.length);
    const next = value.slice(0, start) + inner + value.slice(end);
    return {
      value: next,
      selectionStart: start,
      selectionEnd: start + inner.length,
    };
  }
  const inner = selected.length > 0 ? selected : placeholder;
  const next = value.slice(0, start) + prefix + inner + suffix + value.slice(end);
  return {
    value: next,
    selectionStart: start + prefix.length,
    selectionEnd: start + prefix.length + inner.length,
  };
}

export function insertLink(value: string, start: number, end: number): EditorRange {
  const selected = value.slice(start, end);
  if (URL_RE.test(selected.trim())) {
    const url = selected.trim();
    const label = "link";
    const inserted = `[${label}](${url})`;
    return {
      value: value.slice(0, start) + inserted + value.slice(end),
      selectionStart: start + 1,
      selectionEnd: start + 1 + label.length,
    };
  }
  const label = selected.length > 0 ? selected : "link text";
  const urlPlaceholder = "https://";
  const inserted = `[${label}](${urlPlaceholder})`;
  const urlStart = start + 1 + label.length + 2;
  return {
    value: value.slice(0, start) + inserted + value.slice(end),
    selectionStart: urlStart,
    selectionEnd: urlStart + urlPlaceholder.length,
  };
}

function getLineBounds(value: string, start: number, end: number): { blockStart: number; blockEnd: number } {
  const blockStart = value.lastIndexOf("\n", Math.max(0, start - 1)) + 1;
  const effectiveEnd = end > start && value[end - 1] === "\n" ? end - 1 : end;
  const nextNewline = value.indexOf("\n", effectiveEnd);
  const blockEnd = nextNewline === -1 ? value.length : nextNewline;
  return { blockStart, blockEnd };
}

function transformSingleLinePrefix(line: string, kind: LinePrefixKind): string {
  if (kind === "heading") {
    if (line.startsWith("### ")) return line.slice(4);
    if (line.startsWith("## ")) return `### ${line.slice(3)}`;
    if (line.startsWith("# ")) return `## ${line.slice(2)}`;
    return `## ${line}`;
  }

  const indentMatch = /^(\s*)(.*)$/.exec(line);
  const indent = indentMatch ? indentMatch[1] : "";
  const rest = indentMatch ? indentMatch[2] : line;

  if (kind === "bullet") {
    if (/^- \[[ xX]\] /.test(rest)) {
      return `${indent}- ${rest.replace(/^- \[[ xX]\] /, "")}`;
    }
    if (/^[-*] /.test(rest)) {
      return `${indent}${rest.slice(2)}`;
    }
    return `${indent}- ${rest}`;
  }

  // kind === "checklist"
  if (/^- \[[ xX]\] /.test(rest)) {
    return `${indent}${rest.replace(/^- \[[ xX]\] /, "")}`;
  }
  if (/^[-*] /.test(rest)) {
    return `${indent}- [ ] ${rest.slice(2)}`;
  }
  return `${indent}- [ ] ${rest}`;
}

export function toggleLinePrefix(
  value: string,
  start: number,
  end: number,
  kind: LinePrefixKind
): EditorRange {
  const { blockStart, blockEnd } = getLineBounds(value, start, end);
  const segment = value.slice(blockStart, blockEnd);
  const lines = segment.split("\n");
  const updatedLines = lines.map((line) => transformSingleLinePrefix(line, kind));
  const replaced = updatedLines.join("\n");
  const next = value.slice(0, blockStart) + replaced + value.slice(blockEnd);

  if (lines.length === 1) {
    const delta = replaced.length - segment.length;
    return {
      value: next,
      selectionStart: Math.max(blockStart, start + delta),
      selectionEnd: Math.max(blockStart, end + delta),
    };
  }
  return {
    value: next,
    selectionStart: blockStart,
    selectionEnd: blockStart + replaced.length,
  };
}

export function handleSmartEnter(
  value: string,
  start: number,
  end: number
): EditorRange | null {
  if (start !== end) return null;
  const lineStart = value.lastIndexOf("\n", Math.max(0, start - 1)) + 1;
  const beforeCaret = value.slice(lineStart, start);

  const checkMatch = CHECKLIST_RE.exec(beforeCaret);
  if (checkMatch) {
    const [, indent, body] = checkMatch;
    if (body.length === 0) {
      const next = value.slice(0, lineStart) + value.slice(start);
      return { value: next, selectionStart: lineStart, selectionEnd: lineStart };
    }
    const insertion = `\n${indent}- [ ] `;
    return {
      value: value.slice(0, start) + insertion + value.slice(end),
      selectionStart: start + insertion.length,
      selectionEnd: start + insertion.length,
    };
  }

  const bulletMatch = BULLET_RE.exec(beforeCaret);
  if (bulletMatch) {
    const [, indent, marker, body] = bulletMatch;
    if (body.length === 0) {
      const next = value.slice(0, lineStart) + value.slice(start);
      return { value: next, selectionStart: lineStart, selectionEnd: lineStart };
    }
    const insertion = `\n${indent}${marker} `;
    return {
      value: value.slice(0, start) + insertion + value.slice(end),
      selectionStart: start + insertion.length,
      selectionEnd: start + insertion.length,
    };
  }

  const orderedMatch = ORDERED_RE.exec(beforeCaret);
  if (orderedMatch) {
    const [, indent, numStr, delim, body] = orderedMatch;
    if (body.length === 0) {
      const next = value.slice(0, lineStart) + value.slice(start);
      return { value: next, selectionStart: lineStart, selectionEnd: lineStart };
    }
    const nextNum = Number.parseInt(numStr, 10) + 1;
    const insertion = `\n${indent}${nextNum}${delim} `;
    return {
      value: value.slice(0, start) + insertion + value.slice(end),
      selectionStart: start + insertion.length,
      selectionEnd: start + insertion.length,
    };
  }

  return null;
}

export function handleTabIndent(
  value: string,
  start: number,
  end: number,
  outdent: boolean
): EditorRange | null {
  const { blockStart, blockEnd } = getLineBounds(value, start, end);
  const segment = value.slice(blockStart, blockEnd);
  const lines = segment.split("\n");
  const isCollapsed = start === end;

  if (isCollapsed) {
    const line = lines[0];
    const isList = LIST_LINE_RE.test(line);
    const hasLeadingSpaces = line.startsWith(" ");
    if (!isList && !(outdent && hasLeadingSpaces)) {
      return null;
    }
  }

  let firstDelta = 0;
  let totalDelta = 0;
  const updatedLines = lines.map((line, idx) => {
    if (outdent) {
      const removeCount = line.startsWith("  ") ? 2 : line.startsWith(" ") ? 1 : 0;
      if (idx === 0) firstDelta = -removeCount;
      totalDelta -= removeCount;
      return line.slice(removeCount);
    }
    if (idx === 0) firstDelta = 2;
    totalDelta += 2;
    return `  ${line}`;
  });

  const replaced = updatedLines.join("\n");
  const next = value.slice(0, blockStart) + replaced + value.slice(blockEnd);
  return {
    value: next,
    selectionStart: Math.max(blockStart, start + firstDelta),
    selectionEnd: Math.max(blockStart, end + totalDelta),
  };
}

export function insertTimestampAtSelection(
  value: string,
  start: number,
  end: number,
  seconds: number
): EditorRange {
  const tag = formatTimestampTag(seconds);
  const prevChar = start > 0 ? value[start - 1] : "";
  const nextChar = end < value.length ? value[end] : "";
  const leading = prevChar && !/\s/.test(prevChar) ? " " : "";
  const trailing = nextChar && !/\s/.test(nextChar) ? " " : "";
  const inserted = `${leading}${tag}${trailing}`;
  const caret = start + inserted.length;
  return {
    value: value.slice(0, start) + inserted + value.slice(end),
    selectionStart: caret,
    selectionEnd: caret,
  };
}
