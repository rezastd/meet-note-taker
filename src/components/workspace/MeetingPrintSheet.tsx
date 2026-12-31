import React from "react";
import { createPortal } from "react-dom";
import type { MeetingDetail } from "../../types";
import { MarkdownWithTimestamps } from "../MarkdownWithTimestamps";

function formatDuration(secs: number): string {
  const safe = Math.max(0, Math.floor(secs));
  const mins = Math.floor(safe / 60);
  const rem = safe % 60;
  if (mins >= 60) return `${Math.floor(mins / 60)}h ${mins % 60}m`;
  if (mins > 0) return `${mins}m ${rem}s`;
  return `${rem}s`;
}

function formatTs(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  const pad = (n: number) => String(n).padStart(2, "0");
  return h > 0 ? `${pad(h)}:${pad(m)}:${pad(s)}` : `${pad(m)}:${pad(s)}`;
}

function stripDuplicateActionItems(md: string): string {
  const lines = md.replace(/\r\n/g, "\n").split("\n");
  const out: string[] = [];
  let skipLevel: number | null = null;
  for (const line of lines) {
    const trimmed = line.trim();
    const match = /^(#{2,6})\s+(.+)$/.exec(trimmed);
    if (skipLevel !== null) {
      if (match && match[1].length <= skipLevel) {
        skipLevel = null;
        out.push(line);
      }
      continue;
    }
    if (match) {
      const heading = match[2].replace(/[^a-zA-Z0-9\s]/g, "").trim().toLowerCase();
      if (heading === "action items" || heading === "next steps  action items") {
        skipLevel = match[1].length;
        continue;
      }
    }
    out.push(line);
  }
  return out.join("\n").trim();
}

export const MeetingPrintSheet: React.FC<{ meeting: MeetingDetail }> = ({ meeting }) => {
  if (typeof document === "undefined") return null;

  const speakerNames = new Map(meeting.speakers.map((s) => [s.speakerKey, s.displayName]));
  const activeItems = meeting.actionItems.filter((item) => item.status !== "dropped");
  const enhancedMd =
    activeItems.length > 0 ? stripDuplicateActionItems(meeting.enhancedNotes) : meeting.enhancedNotes;
  const dateLabel = new Date(meeting.createdAt).toLocaleString();

  return createPortal(
    <div id="folio-print-root">
      <article style={{ maxWidth: "68ch", margin: "0 auto", color: "#1C2120" }}>
        <header style={{ borderBottom: "1px solid #E3E0D8", paddingBottom: "16px", marginBottom: "24px" }}>
          <div style={{ fontSize: "11px", textTransform: "uppercase", letterSpacing: "0.05em", color: "#1F5E4B", fontWeight: 600 }}>
            Folio by Za-Labs
          </div>
          <h1 style={{ fontFamily: "var(--font-serif)", fontSize: "28px", fontWeight: 500, margin: "6px 0 12px" }}>
            {meeting.title}
          </h1>
          <div style={{ display: "flex", flexWrap: "wrap", gap: "8px 20px", fontSize: "12.5px", color: "#5C6562" }}>
            <span><strong>Date:</strong> {dateLabel}</span>
            <span><strong>Duration:</strong> {formatDuration(meeting.durationSecs)}</span>
            {meeting.speakers.length > 0 && (
              <span><strong>Speakers:</strong> {meeting.speakers.map((s) => s.displayName).join(", ")}</span>
            )}
            {meeting.tags.length > 0 && (
              <span><strong>Tags:</strong> {meeting.tags.map((t) => `#${t}`).join(" ")}</span>
            )}
            {meeting.localOnly && (
              <span style={{ color: "#1F5E4B", fontWeight: 500 }}>Local only</span>
            )}
          </div>
        </header>

        {enhancedMd.trim() && (
          <section style={{ marginBottom: "24px" }}>
            <MarkdownWithTimestamps content={enhancedMd} className="folio-markdown" />
          </section>
        )}

        {activeItems.length > 0 && (
          <section style={{ marginBottom: "24px" }}>
            <h2 style={{ fontFamily: "var(--font-serif)", fontSize: "20px", fontWeight: 500, borderBottom: "1px solid #E3E0D8", paddingBottom: "4px" }}>
              Action Items
            </h2>
            <ul style={{ listStyle: "none", paddingLeft: 0 }}>
              {activeItems.map((item) => (
                <li key={item.id} style={{ display: "flex", gap: "8px", margin: "6px 0", fontSize: "14px" }}>
                  <input type="checkbox" checked={item.status === "done"} readOnly />
                  <span style={{ textDecoration: item.status === "done" ? "line-through" : "none" }}>
                    {item.ownerName && <strong>{item.ownerName}: </strong>}
                    {item.title}
                    {item.dueDate && <span style={{ color: "#5C6562" }}> (due {item.dueDate})</span>}
                    {item.evidenceStartMs != null && (
                      <span className="font-mono-time" style={{ color: "#1F5E4B", marginLeft: "6px", fontSize: "12px" }}>
                        [{formatTs(item.evidenceStartMs)}]
                      </span>
                    )}
                  </span>
                </li>
              ))}
            </ul>
          </section>
        )}

        {meeting.bookmarks.length > 0 && (
          <section style={{ marginBottom: "24px" }}>
            <h2 style={{ fontFamily: "var(--font-serif)", fontSize: "20px", fontWeight: 500, borderBottom: "1px solid #E3E0D8", paddingBottom: "4px" }}>
              Bookmarked Key Moments
            </h2>
            <ul style={{ listStyle: "none", paddingLeft: 0 }}>
              {meeting.bookmarks.map((bm) => (
                <li key={bm.id} style={{ margin: "4px 0", fontSize: "14px" }}>
                  <span className="font-mono-time" style={{ color: "#1F5E4B" }}>
                    ★ [{formatTs(bm.timestampMs)}]
                  </span>
                  {bm.label ? ` ${bm.label}` : ""}
                </li>
              ))}
            </ul>
          </section>
        )}

        {meeting.manualNotes.trim() && (
          <section style={{ marginBottom: "24px" }}>
            <h2 style={{ fontFamily: "var(--font-serif)", fontSize: "20px", fontWeight: 500, borderBottom: "1px solid #E3E0D8", paddingBottom: "4px" }}>
              My Rough Notes
            </h2>
            <MarkdownWithTimestamps content={meeting.manualNotes} className="folio-markdown" />
          </section>
        )}

        {meeting.segments.length > 0 && (
          <section>
            <h2 style={{ fontFamily: "var(--font-serif)", fontSize: "20px", fontWeight: 500, borderBottom: "1px solid #E3E0D8", paddingBottom: "4px" }}>
              Transcript
            </h2>
            <ul style={{ listStyle: "none", paddingLeft: 0 }}>
              {meeting.segments.map((seg) => (
                <li key={seg.id} style={{ margin: "6px 0", fontSize: "13.5px" }}>
                  <span className="font-mono-time" style={{ color: "#1F5E4B", marginRight: "6px", fontSize: "12px" }}>
                    [{formatTs(seg.startMs)}]
                  </span>
                  <strong>{speakerNames.get(seg.speakerKey) ?? seg.speakerKey}: </strong>
                  {seg.text}
                </li>
              ))}
            </ul>
          </section>
        )}
      </article>
    </div>,
    document.body
  );
};
