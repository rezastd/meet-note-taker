import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { GlossaryTerm } from "../../types";

const listGlossaryTerms = vi.fn();
const upsertGlossaryTerm = vi.fn();
const deleteGlossaryTerm = vi.fn();

vi.mock("../../lib", () => ({
  api: {
    listGlossaryTerms: () => listGlossaryTerms(),
    upsertGlossaryTerm: (input: unknown) => upsertGlossaryTerm(input),
    deleteGlossaryTerm: (id: string) => deleteGlossaryTerm(id),
  },
}));

import { GlossarySection } from "./GlossarySection";

describe("GlossarySection", () => {
  const existing: GlossaryTerm = {
    id: "g1",
    wrongPattern: "open ai api",
    replacement: "OpenAI API",
    caseSensitive: false,
    createdAt: "2026-12-31T00:00:00Z",
  };

  beforeEach(() => {
    listGlossaryTerms.mockReset();
    upsertGlossaryTerm.mockReset();
    deleteGlossaryTerm.mockReset();
    listGlossaryTerms.mockResolvedValue([existing]);
  });

  it("lists existing terms, adds a case-sensitive rule, and deletes a rule", async () => {
    upsertGlossaryTerm.mockResolvedValue({
      id: "g2",
      wrongPattern: "Go",
      replacement: "Golang",
      caseSensitive: true,
      createdAt: "2026-12-31T00:01:00Z",
    });
    deleteGlossaryTerm.mockResolvedValue(true);

    render(<GlossarySection />);

    expect(await screen.findByText("open ai api")).toBeTruthy();
    expect(screen.getByText("OpenAI API")).toBeTruthy();

    fireEvent.change(screen.getByLabelText("Heard / wrong phrase"), { target: { value: "Go" } });
    fireEvent.change(screen.getByLabelText("Replace with"), { target: { value: "Golang" } });
    fireEvent.click(screen.getByLabelText("Case-sensitive match"));
    fireEvent.click(screen.getByRole("button", { name: "Add term" }));

    await waitFor(() =>
      expect(upsertGlossaryTerm).toHaveBeenCalledWith({
        wrongPattern: "Go",
        replacement: "Golang",
        caseSensitive: true,
      })
    );
    expect(await screen.findByText("Golang")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Delete glossary rule open ai api" }));
    await waitFor(() => expect(deleteGlossaryTerm).toHaveBeenCalledWith("g1"));
    expect(screen.queryByText("open ai api")).toBeNull();
  });
});
