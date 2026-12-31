import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { ExportMenu } from "./ExportMenu";

describe("ExportMenu", () => {
  it("supports keyboard navigation and Escape focus restoration", () => {
    const onMd = vi.fn();
    const onHtml = vi.fn();
    const onPrint = vi.fn();
    render(
      <ExportMenu onExportMarkdown={onMd} onExportHtml={onHtml} onPrintMeeting={onPrint} />
    );

    const trigger = screen.getByRole("button", { name: "Export options" });
    trigger.focus();

    fireEvent.keyDown(trigger, { key: "ArrowDown" });
    const items = screen.getAllByRole("menuitem");
    expect(items).toHaveLength(3);
    expect(document.activeElement).toBe(items[0]);

    const menu = screen.getByRole("menu", { name: "Export options" });
    fireEvent.keyDown(menu, { key: "ArrowDown" });
    expect(document.activeElement).toBe(items[1]);

    fireEvent.keyDown(menu, { key: "End" });
    expect(document.activeElement).toBe(items[2]);

    fireEvent.keyDown(menu, { key: "Home" });
    expect(document.activeElement).toBe(items[0]);

    fireEvent.keyDown(menu, { key: "ArrowUp" });
    expect(document.activeElement).toBe(items[2]);

    fireEvent.keyDown(document, { key: "Escape" });
    expect(screen.queryByRole("menu")).toBeNull();
    expect(document.activeElement).toBe(trigger);
  });

  it("invokes Markdown, HTML, and Print callbacks and closes the menu", () => {
    const onMd = vi.fn();
    const onHtml = vi.fn();
    const onPrint = vi.fn();
    render(
      <ExportMenu onExportMarkdown={onMd} onExportHtml={onHtml} onPrintMeeting={onPrint} />
    );

    const trigger = screen.getByRole("button", { name: "Export options" });

    fireEvent.click(trigger);
    fireEvent.click(screen.getByRole("menuitem", { name: /Export Markdown/ }));
    expect(onMd).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole("menu")).toBeNull();

    fireEvent.click(trigger);
    fireEvent.click(screen.getByRole("menuitem", { name: /Export Editorial HTML/ }));
    expect(onHtml).toHaveBeenCalledTimes(1);

    fireEvent.click(trigger);
    fireEvent.click(screen.getByRole("menuitem", { name: /Print \/ Save as PDF/ }));
    expect(onPrint).toHaveBeenCalledTimes(1);
  });
});
