import React, { useEffect, useId, useState } from "react";
import { Plus, Trash2 } from "lucide-react";
import type { GlossaryTerm } from "../../types";
import { api } from "../../lib";

const INPUT_STYLE: React.CSSProperties = {
  backgroundColor: "var(--bg-canvas)",
  borderColor: "var(--border-hairline)",
  color: "var(--ink-primary)",
};

export const GlossarySection: React.FC = () => {
  const [terms, setTerms] = useState<GlossaryTerm[]>([]);
  const [wrongPattern, setWrongPattern] = useState("");
  const [replacement, setReplacement] = useState("");
  const [caseSensitive, setCaseSensitive] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const wrongId = useId();
  const replacementId = useId();
  const caseId = useId();
  const headingId = useId();

  useEffect(() => {
    let cancelled = false;
    api
      .listGlossaryTerms()
      .then((list) => {
        if (!cancelled) setTerms(list);
      })
      .catch(() => {
        if (!cancelled) setTerms([]);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  const handleAdd = async (e: React.FormEvent) => {
    e.preventDefault();
    const wrong = wrongPattern.trim();
    const rep = replacement.trim();
    if (!wrong || !rep || busy) return;
    setBusy(true);
    setError(null);
    try {
      const saved = await api.upsertGlossaryTerm({
        wrongPattern: wrong,
        replacement: rep,
        caseSensitive,
      });
      setTerms((prev) => [...prev.filter((t) => t.id !== saved.id), saved]);
      setWrongPattern("");
      setReplacement("");
      setCaseSensitive(false);
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleDelete = async (id: string) => {
    setError(null);
    try {
      await api.deleteGlossaryTerm(id);
      setTerms((prev) => prev.filter((t) => t.id !== id));
    } catch (err) {
      setError(String(err));
    }
  };

  const handleEnterGuard = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "Enter" && (e.nativeEvent.isComposing || e.keyCode === 229)) {
      e.preventDefault();
    }
  };

  return (
    <div
      className="pt-4 mt-4 border-t space-y-3"
      style={{ borderColor: "var(--border-hairline)" }}
    >
      <div>
        <h4 id={headingId} className="text-[13px] font-semibold m-0" style={{ color: "var(--ink-primary)" }}>
          Glossary &amp; Auto-Replace
        </h4>
        <p className="text-[11.5px] m-0 mt-0.5" style={{ color: "var(--ink-muted)" }}>
          Automatically corrects misheard product names, acronyms, and people during live and final
          transcription, and enriches the Whisper prompt.
        </p>
      </div>

      <form aria-labelledby={headingId} onSubmit={(e) => void handleAdd(e)} className="space-y-2.5">
        <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
          <div className="space-y-1 text-[12px]">
            <label htmlFor={wrongId} style={{ color: "var(--ink-secondary)" }}>
              Heard / wrong phrase
            </label>
            <input
              id={wrongId}
              name="wrongPattern"
              type="text"
              value={wrongPattern}
              onChange={(e) => setWrongPattern(e.target.value)}
              onKeyDown={handleEnterGuard}
              placeholder="e.g. open ai api"
              autoCorrect="off"
              autoCapitalize="none"
              spellCheck={false}
              required
              className="w-full px-2.5 py-1.5 rounded-lg border outline-none text-[13px]"
              style={INPUT_STYLE}
            />
          </div>
          <div className="space-y-1 text-[12px]">
            <label htmlFor={replacementId} style={{ color: "var(--ink-secondary)" }}>
              Replace with
            </label>
            <input
              id={replacementId}
              name="replacement"
              type="text"
              value={replacement}
              onChange={(e) => setReplacement(e.target.value)}
              onKeyDown={handleEnterGuard}
              placeholder="e.g. OpenAI API"
              autoCorrect="off"
              autoCapitalize="none"
              spellCheck={false}
              required
              className="w-full px-2.5 py-1.5 rounded-lg border outline-none text-[13px]"
              style={INPUT_STYLE}
            />
          </div>
        </div>

        <div className="flex flex-wrap items-center justify-between gap-2">
          <label htmlFor={caseId} className="inline-flex items-center gap-2 text-[12px] cursor-pointer">
            <input
              id={caseId}
              name="caseSensitive"
              type="checkbox"
              checked={caseSensitive}
              onChange={(e) => setCaseSensitive(e.target.checked)}
              className="accent-[var(--accent)]"
            />
            <span style={{ color: "var(--ink-secondary)" }}>Case-sensitive match</span>
          </label>
          <button
            type="submit"
            disabled={busy || !wrongPattern.trim() || !replacement.trim()}
            className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-[12px] font-medium cursor-pointer disabled:opacity-45"
            style={{
              backgroundColor: "var(--accent)",
              color: "var(--accent-ink)",
            }}
          >
            <Plus className="w-3.5 h-3.5" aria-hidden="true" />
            Add term
          </button>
        </div>
      </form>

      {error && (
        <div role="alert" className="text-[12px]" style={{ color: "var(--recording)" }}>
          {error}
        </div>
      )}

      {terms.length === 0 ? (
        <p className="text-[12px] m-0" style={{ color: "var(--ink-muted)" }}>
          No glossary rules yet.
        </p>
      ) : (
        <ul className="space-y-1.5 list-none p-0 m-0">
          {terms.map((term) => (
            <li
              key={term.id}
              className="flex items-center justify-between gap-2 px-2.5 py-1.5 rounded-lg border text-[12.5px]"
              style={{
                backgroundColor: "var(--bg-canvas)",
                borderColor: "var(--border-hairline)",
              }}
            >
              <div className="min-w-0 flex flex-wrap items-center gap-1.5">
                <span className="truncate font-mono-time text-[12px]" style={{ color: "var(--ink-secondary)" }}>
                  {term.wrongPattern}
                </span>
                <span aria-hidden="true" style={{ color: "var(--ink-muted)" }}>
                  →
                </span>
                <span className="truncate font-medium" style={{ color: "var(--ink-primary)" }}>
                  {term.replacement}
                </span>
                {term.caseSensitive && (
                  <span
                    className="text-[10.5px] px-1.5 py-0 rounded-full border"
                    style={{
                      borderColor: "var(--border-hairline)",
                      color: "var(--ink-muted)",
                    }}
                  >
                    Aa
                  </span>
                )}
              </div>
              <button
                type="button"
                onClick={() => void handleDelete(term.id)}
                aria-label={`Delete glossary rule ${term.wrongPattern}`}
                title="Delete rule"
                className="p-1 rounded-md cursor-pointer shrink-0 opacity-70 hover:opacity-100"
                style={{ color: "var(--ink-muted)" }}
              >
                <Trash2 className="w-3.5 h-3.5" aria-hidden="true" />
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
};
