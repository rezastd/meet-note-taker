import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { AppSettings } from "../types";
import { ShortcutsModal } from "./ShortcutsModal";

describe("ShortcutsModal", () => {
  it("opens as a native dialog without redundant modal ARIA attributes and shows configured hotkeys", () => {
    const onClose = vi.fn();
    const onOpenHotkeySettings = vi.fn();
    const settings = {
      globalShortcutRecord: "Ctrl+Shift+R",
      globalShortcutBookmark: "Ctrl+Shift+B",
      globalShortcutPause: "Ctrl+Shift+P",
    } as AppSettings;

    render(
      <ShortcutsModal
        isOpen={true}
        settings={settings}
        onClose={onClose}
        onOpenHotkeySettings={onOpenHotkeySettings}
      />
    );

    const dialog = screen.getByRole("dialog", { name: "Keyboard shortcuts" });
    expect(dialog.tagName).toBe("DIALOG");
    expect(dialog.getAttribute("role")).toBeNull();
    expect(dialog.getAttribute("aria-modal")).toBeNull();
    expect(dialog.hasAttribute("open")).toBe(true);

    expect(screen.getByText("Ctrl+Shift+R")).toBeTruthy();
    expect(screen.getByText("Ctrl+Shift+B")).toBeTruthy();
    expect(screen.getByText("Ctrl+Shift+P")).toBeTruthy();
    expect(screen.getByText("Play / pause recording audio")).toBeTruthy();
    expect(screen.getByText("Bold / italic selection")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Close keyboard shortcuts" }));
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("navigates to hotkey settings when Customize hotkeys is clicked", () => {
    const onClose = vi.fn();
    const onOpenHotkeySettings = vi.fn();

    render(
      <ShortcutsModal
        isOpen={true}
        settings={null}
        onClose={onClose}
        onOpenHotkeySettings={onOpenHotkeySettings}
      />
    );

    fireEvent.click(screen.getByRole("button", { name: "Customize hotkeys" }));
    expect(onClose).toHaveBeenCalledTimes(1);
    expect(onOpenHotkeySettings).toHaveBeenCalledTimes(1);
  });
});
