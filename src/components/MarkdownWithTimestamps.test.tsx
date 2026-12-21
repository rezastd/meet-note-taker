import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { MarkdownWithTimestamps } from "./MarkdownWithTimestamps";

describe("MarkdownWithTimestamps", () => {
  it("renders a clickable chip for a timestamp citation", () => {
    const onTimestampClick = vi.fn();
    render(
      <MarkdownWithTimestamps
        content="We agreed at [04:12] to ship."
        onTimestampClick={onTimestampClick}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "04:12" }));
    expect(onTimestampClick).toHaveBeenCalledTimes(1);
    expect(onTimestampClick).toHaveBeenCalledWith(252);
  });

  it("reports the range start when a range chip is clicked", () => {
    const onTimestampClick = vi.fn();
    render(
      <MarkdownWithTimestamps
        content="Discussed [01:30-02:45] in depth."
        onTimestampClick={onTimestampClick}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "01:30\u201302:45" }));
    expect(onTimestampClick).toHaveBeenCalledWith(90);
  });

  it("keeps ordinary markdown links as anchors", () => {
    render(
      <MarkdownWithTimestamps content="See [the docs](https://example.com/docs)." />,
    );

    const link = screen.getByRole("link", { name: "the docs" });
    expect(link.getAttribute("href")).toBe("https://example.com/docs");
  });

  it("renders timestamps as plain text when no click handler is given", () => {
    const { container } = render(<MarkdownWithTimestamps content="At [00:30] sharp." />);
    expect(container.textContent).toContain("00:30");
  });
});
