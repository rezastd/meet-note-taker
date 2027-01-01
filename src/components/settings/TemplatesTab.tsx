import React, { useId, useState } from "react";
import { Copy, Edit2, Plus, Trash2, X } from "lucide-react";
import type { Template } from "../../types";
import { INPUT_STYLE } from "./constants";

interface TemplatesTabProps {
  templates: Template[];
  onSaveTemplate: (tpl: {
    id?: string;
    name: string;
    description: string;
    systemPrompt: string;
  }) => Promise<Template>;
  onDeleteTemplate: (id: string) => Promise<void>;
}

function TemplateCard({
  template,
  onEdit,
  onDuplicate,
  onDelete,
}: {
  template: Template;
  onEdit: (tpl: Template) => void;
  onDuplicate: (tpl: Template) => void;
  onDelete: (id: string) => void;
}) {
  return (
    <div className="p-3 rounded-xl border space-y-2" style={INPUT_STYLE}>
      <div className="flex items-start justify-between gap-3">
        <div className="min-w-0">
          <div className="text-[13.5px] font-medium">
            {template.name}{" "}
            {template.isBuiltin && (
              <span className="text-[11px] font-normal ml-1" style={{ color: "var(--ink-muted)" }}>
                (Built-in)
              </span>
            )}
          </div>
          <div className="text-[12.5px]" style={{ color: "var(--ink-secondary)" }}>
            {template.description}
          </div>
        </div>
        <div className="flex items-center gap-1 shrink-0">
          {template.isBuiltin ? (
            <button
              type="button"
              onClick={() => onDuplicate(template)}
              aria-label={`Duplicate ${template.name}`}
              title={`Duplicate ${template.name}`}
              className="inline-flex items-center gap-1 px-2 py-1 rounded-lg border text-[12px] cursor-pointer focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-[var(--accent)]"
              style={{
                borderColor: "var(--border-hairline)",
                color: "var(--ink-secondary)",
                backgroundColor: "var(--bg-canvas)",
              }}
            >
              <Copy className="w-3.5 h-3.5" aria-hidden="true" />
              Duplicate
            </button>
          ) : (
            <>
              <button
                type="button"
                onClick={() => onEdit(template)}
                aria-label={`Edit ${template.name}`}
                title={`Edit ${template.name}`}
                className="p-1.5 rounded-lg cursor-pointer focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-[var(--accent)]"
                style={{ color: "var(--ink-secondary)" }}
              >
                <Edit2 className="w-4 h-4" aria-hidden="true" />
              </button>
              <button
                type="button"
                onClick={() => onDelete(template.id)}
                aria-label={`Delete ${template.name}`}
                title={`Delete ${template.name}`}
                className="p-1.5 rounded-lg cursor-pointer focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-[var(--accent)]"
                style={{ color: "var(--ink-muted)" }}
              >
                <Trash2 className="w-4 h-4" aria-hidden="true" />
              </button>
            </>
          )}
        </div>
      </div>

      {template.isBuiltin && template.systemPrompt.trim() && (
        <details className="text-[12px]">
          <summary
            className="cursor-pointer select-none py-0.5 focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-[var(--accent)] rounded"
            style={{ color: "var(--ink-secondary)" }}
          >
            View prompt
          </summary>
          <pre
            className="mt-1.5 mb-0 p-2.5 rounded-lg border overflow-x-auto whitespace-pre-wrap text-[11.5px] font-mono-time"
            style={{
              backgroundColor: "var(--bg-canvas)",
              borderColor: "var(--border-hairline)",
              color: "var(--ink-secondary)",
            }}
          >
            <code>{template.systemPrompt}</code>
          </pre>
        </details>
      )}
    </div>
  );
}

export const TemplatesTab: React.FC<TemplatesTabProps> = ({
  templates,
  onSaveTemplate,
  onDeleteTemplate,
}) => {
  const [editingId, setEditingId] = useState<string | null>(null);
  const [tplName, setTplName] = useState("");
  const [tplDesc, setTplDesc] = useState("");
  const [tplPrompt, setTplPrompt] = useState("");
  const [busy, setBusy] = useState(false);

  const nameId = useId();
  const descId = useId();
  const promptId = useId();

  const resetForm = () => {
    setEditingId(null);
    setTplName("");
    setTplDesc("");
    setTplPrompt("");
  };

  const loadForEdit = (tpl: Template) => {
    setEditingId(tpl.id);
    setTplName(tpl.name);
    setTplDesc(tpl.description);
    setTplPrompt(tpl.systemPrompt);
  };

  const handleDuplicate = async (tpl: Template) => {
    if (busy) return;
    setBusy(true);
    try {
      const created = await onSaveTemplate({
        name: `${tpl.name} (Copy)`,
        description: tpl.description,
        systemPrompt: tpl.systemPrompt,
      });
      loadForEdit(created);
    } finally {
      setBusy(false);
    }
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!tplName.trim() || !tplPrompt.trim() || busy) return;
    setBusy(true);
    try {
      await onSaveTemplate({
        id: editingId ?? undefined,
        name: tplName.trim(),
        description: tplDesc.trim() || "Custom template",
        systemPrompt: tplPrompt.trim(),
      });
      resetForm();
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="space-y-4">
      <div className="space-y-2">
        {templates.map((t) => (
          <TemplateCard
            key={t.id}
            template={t}
            onEdit={loadForEdit}
            onDuplicate={(tpl) => void handleDuplicate(tpl)}
            onDelete={(id) => {
              if (editingId === id) resetForm();
              void onDeleteTemplate(id);
            }}
          />
        ))}
      </div>

      <form
        onSubmit={(e) => void handleSubmit(e)}
        className="p-4 rounded-xl border space-y-3"
        style={{
          backgroundColor: "var(--bg-sidebar)",
          borderColor: "var(--border-hairline)",
        }}
      >
        <div className="flex items-center justify-between gap-2">
          <div className="text-[13.5px] font-medium">
            {editingId ? "Edit Custom Markdown Template" : "New Custom Markdown Template"}
          </div>
          {editingId && (
            <button
              type="button"
              onClick={resetForm}
              className="inline-flex items-center gap-1 text-[12px] px-2 py-0.5 rounded-md border cursor-pointer"
              style={{
                borderColor: "var(--border-hairline)",
                color: "var(--ink-secondary)",
              }}
            >
              <X className="w-3 h-3" aria-hidden="true" />
              Cancel
            </button>
          )}
        </div>
        <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
          <div className="space-y-1">
            <label htmlFor={nameId} className="block text-[12px]" style={{ color: "var(--ink-secondary)" }}>
              Template name
            </label>
            <input
              id={nameId}
              type="text"
              value={tplName}
              onChange={(e) => setTplName(e.target.value)}
              placeholder="e.g. Weekly Ops"
              className="w-full px-3 py-1.5 rounded-lg border text-[13px] outline-none focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-[var(--accent)]"
              style={INPUT_STYLE}
            />
          </div>
          <div className="space-y-1">
            <label htmlFor={descId} className="block text-[12px]" style={{ color: "var(--ink-secondary)" }}>
              Short description
            </label>
            <input
              id={descId}
              type="text"
              value={tplDesc}
              onChange={(e) => setTplDesc(e.target.value)}
              placeholder="When to use this template"
              className="w-full px-3 py-1.5 rounded-lg border text-[13px] outline-none focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-[var(--accent)]"
              style={INPUT_STYLE}
            />
          </div>
        </div>
        <div className="space-y-1">
          <label htmlFor={promptId} className="block text-[12px]" style={{ color: "var(--ink-secondary)" }}>
            Prompt instructions
          </label>
          <textarea
            id={promptId}
            value={tplPrompt}
            onChange={(e) => setTplPrompt(e.target.value)}
            rows={4}
            placeholder="Markdown structure instructions for the AI..."
            className="w-full px-3 py-2 rounded-lg border text-[13px] outline-none focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-[var(--accent)]"
            style={INPUT_STYLE}
          />
        </div>
        <button
          type="submit"
          disabled={busy || !tplName.trim() || !tplPrompt.trim()}
          className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-[13px] font-medium cursor-pointer disabled:opacity-50"
          style={{
            backgroundColor: "var(--accent)",
            color: "var(--accent-ink)",
          }}
        >
          <Plus className="w-3.5 h-3.5" aria-hidden="true" />
          {editingId ? "Save changes" : "Add template"}
        </button>
      </form>
    </section>
  );
};
