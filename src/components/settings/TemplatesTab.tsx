import React, { useState } from "react";
import { Plus, Trash2 } from "lucide-react";
import type { Template } from "../../types";
import { INPUT_STYLE } from "./constants";

interface TemplatesTabProps {
  templates: Template[];
  onCreateTemplate: (tpl: { name: string; description: string; systemPrompt: string }) => Promise<void>;
  onDeleteTemplate: (id: string) => Promise<void>;
}

function TemplateCard({
  template,
  onDelete,
}: {
  template: Template;
  onDelete: (id: string) => void;
}) {
  return (
    <div
      className="p-3 rounded-xl border flex items-start justify-between gap-3"
      style={INPUT_STYLE}
    >
      <div>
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
      {!template.isBuiltin && (
        <button
          type="button"
          onClick={() => onDelete(template.id)}
          className="p-1.5 rounded-lg cursor-pointer"
          style={{ color: "var(--ink-muted)" }}
        >
          <Trash2 className="w-4 h-4" />
        </button>
      )}
    </div>
  );
}

export const TemplatesTab: React.FC<TemplatesTabProps> = ({
  templates,
  onCreateTemplate,
  onDeleteTemplate,
}) => {
  const [tplName, setTplName] = useState("");
  const [tplDesc, setTplDesc] = useState("");
  const [tplPrompt, setTplPrompt] = useState("");

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!tplName.trim() || !tplPrompt.trim()) return;
    await onCreateTemplate({
      name: tplName.trim(),
      description: tplDesc.trim() || "Custom template",
      systemPrompt: tplPrompt.trim(),
    });
    setTplName("");
    setTplDesc("");
    setTplPrompt("");
  };

  return (
    <section className="space-y-4">
      <div className="space-y-2">
        {templates.map((t) => (
          <TemplateCard key={t.id} template={t} onDelete={(id) => void onDeleteTemplate(id)} />
        ))}
      </div>

      <form
        onSubmit={handleSubmit}
        className="p-4 rounded-xl border space-y-3"
        style={{
          backgroundColor: "var(--bg-sidebar)",
          borderColor: "var(--border-hairline)",
        }}
      >
        <div className="text-[13.5px] font-medium">New Custom Markdown Template</div>
        <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
          <input
            type="text"
            value={tplName}
            onChange={(e) => setTplName(e.target.value)}
            placeholder="Template name (e.g. Weekly Ops)"
            className="px-3 py-1.5 rounded-lg border text-[13px] outline-none"
            style={INPUT_STYLE}
          />
          <input
            type="text"
            value={tplDesc}
            onChange={(e) => setTplDesc(e.target.value)}
            placeholder="Short description"
            className="px-3 py-1.5 rounded-lg border text-[13px] outline-none"
            style={INPUT_STYLE}
          />
        </div>
        <textarea
          value={tplPrompt}
          onChange={(e) => setTplPrompt(e.target.value)}
          rows={3}
          placeholder="Markdown structure instructions for the AI..."
          className="w-full px-3 py-2 rounded-lg border text-[13px] outline-none"
          style={INPUT_STYLE}
        />
        <button
          type="submit"
          className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-[13px] font-medium cursor-pointer"
          style={{
            backgroundColor: "var(--accent)",
            color: "var(--accent-ink)",
          }}
        >
          <Plus className="w-3.5 h-3.5" />
          Add template
        </button>
      </form>
    </section>
  );
};
