import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { Template } from "../../types";
import { TemplatesTab } from "./TemplatesTab";

const builtinTemplate: Template = {
  id: "tpl-general",
  name: "General Meeting",
  description: "Balanced summary",
  systemPrompt: "Provide a concise executive summary.",
  isBuiltin: true,
  createdAt: "2026-12-01T00:00:00Z",
};

const customTemplate: Template = {
  id: "tpl-custom",
  name: "Weekly Ops",
  description: "Operations sync",
  systemPrompt: "List blockers and owners.",
  isBuiltin: false,
  createdAt: "2026-12-02T00:00:00Z",
};

describe("TemplatesTab", () => {
  it("views built-in prompt in a disclosure and duplicates built-in templates", async () => {
    const duplicated: Template = {
      id: "tpl-copy",
      name: "General Meeting (Copy)",
      description: builtinTemplate.description,
      systemPrompt: builtinTemplate.systemPrompt,
      isBuiltin: false,
      createdAt: "2026-12-31T00:00:00Z",
    };
    const onSaveTemplate = vi.fn().mockResolvedValue(duplicated);

    render(
      <TemplatesTab
        templates={[builtinTemplate, customTemplate]}
        onSaveTemplate={onSaveTemplate}
        onDeleteTemplate={vi.fn().mockResolvedValue(undefined)}
      />
    );

    expect(screen.getByText("View prompt")).toBeTruthy();
    expect(screen.getByText(builtinTemplate.systemPrompt)).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Edit General Meeting" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Delete General Meeting" })).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "Duplicate General Meeting" }));
    await waitFor(() => {
      expect(onSaveTemplate).toHaveBeenCalledWith({
        name: "General Meeting (Copy)",
        description: builtinTemplate.description,
        systemPrompt: builtinTemplate.systemPrompt,
      });
    });

    expect((screen.getByLabelText("Template name") as HTMLInputElement).value).toBe(
      "General Meeting (Copy)"
    );
  });

  it("edits and deletes custom templates", async () => {
    const onSaveTemplate = vi.fn().mockResolvedValue(customTemplate);
    const onDeleteTemplate = vi.fn().mockResolvedValue(undefined);

    render(
      <TemplatesTab
        templates={[builtinTemplate, customTemplate]}
        onSaveTemplate={onSaveTemplate}
        onDeleteTemplate={onDeleteTemplate}
      />
    );

    fireEvent.click(screen.getByRole("button", { name: "Edit Weekly Ops" }));
    expect(screen.getByText("Edit Custom Markdown Template")).toBeTruthy();

    fireEvent.change(screen.getByLabelText("Template name"), {
      target: { value: "Weekly Ops v2" },
    });
    fireEvent.change(screen.getByLabelText("Prompt instructions"), {
      target: { value: "List blockers, metrics, and owners." },
    });
    fireEvent.click(screen.getByRole("button", { name: "Save changes" }));

    await waitFor(() => {
      expect(onSaveTemplate).toHaveBeenCalledWith({
        id: "tpl-custom",
        name: "Weekly Ops v2",
        description: "Operations sync",
        systemPrompt: "List blockers, metrics, and owners.",
      });
    });

    fireEvent.click(screen.getByRole("button", { name: "Delete Weekly Ops" }));
    expect(onDeleteTemplate).toHaveBeenCalledWith("tpl-custom");
  });
});
