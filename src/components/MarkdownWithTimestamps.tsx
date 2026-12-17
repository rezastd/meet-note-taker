import React, { useMemo } from "react";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import { linkifyTimestamps, parseTimestampToSeconds } from "../lib/timestamps";

interface MarkdownWithTimestampsProps {
  content: string;
  onTimestampClick?: (seconds: number) => void;
  className?: string;
}

const TS_PREFIX = "#folio-ts-";

export const MarkdownWithTimestamps: React.FC<MarkdownWithTimestampsProps> = ({
  content,
  onTimestampClick,
  className,
}) => {
  const processed = useMemo(() => linkifyTimestamps(content), [content]);

  return (
    <div className={className}>
      <ReactMarkdown
        remarkPlugins={[remarkGfm]}
        components={{
          a: ({ href, children }) => {
            if (href && href.startsWith(TS_PREFIX)) {
              const rawTs = href.slice(TS_PREFIX.length);
              const secs = parseTimestampToSeconds(rawTs);
              if (secs !== null) {
                return (
                  <button
                    type="button"
                    onClick={() => onTimestampClick?.(secs)}
                    title={`Jump to ${rawTs}`}
                    className="folio-ts-chip font-mono-time"
                  >
                    {children}
                  </button>
                );
              }
            }
            return (
              <a
                href={href}
                target="_blank"
                rel="noreferrer"
                className="underline decoration-[var(--border-strong)] underline-offset-2 hover:decoration-[var(--accent)]"
                style={{ color: "var(--accent)" }}
              >
                {children}
              </a>
            );
          },
        }}
      >
        {processed}
      </ReactMarkdown>
    </div>
  );
};
