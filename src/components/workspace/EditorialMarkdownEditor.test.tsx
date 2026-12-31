import { useState } from "react";
import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { EditorialMarkdownEditor } from "./EditorialMarkdownEditor";

function Harness({
  initial = "",
  currentTimestampSecs = 65,
  allowPreviewToggle = true,
  onJumpToTimestamp,
}: {
  initial?: string;
  currentTimestampSecs?: number | null;
  allowPreviewToggle?: boolean;
  onJumpToTimestamp?: (secs: number) => void;
}) {
  const [value, setValue] = useState(initial);
  return (
    <EditorialMarkdownEditor
      value={value}
      onChange={setValue}
      ariaLabel="Notes editor"
      currentTimestampSecs={currentTimestampSecs}
      allowPreviewToggle={allowPreviewToggle}
      onJumpToTimestamp={onJumpToTimestamp}
    />
  );
}

describe("EditorialMarkdownEditor", () => {
  it("applies formatting from toolbar buttons and keyboard shortcuts", () => {
    render(<Harness initial="hello world" />);
    const textarea = screen.getByLabelText("Notes editor") as HTMLTextAreaElement;

    textarea.focus();
    textarea.setSelectionRange(6, 11);
    fireEvent.click(screen.getByRole("button", { name: "Bold" }));
    expect(textarea.value).toBe("hello **world**");

    textarea.setSelectionRange(0, 5);
    fireEvent.keyDown(textarea, { key: "i", ctrlKey: true });
    expect(textarea.value).toBe("*hello* **world**");

    textarea.setSelectionRange(textarea.value.length, textarea.value.length);
    fireEvent.keyDown(textarea, { key: "K", ctrlKey: true, shiftKey: true });
    expect(textarea.value).toBe("*hello* **world** [01:05]");
  });

  it("continues bullet lists on Enter and indents lists on Tab while passing Tab through on plain lines", () => {
    render(<Harness initial="- item" />);
    const textarea = screen.getByLabelText("Notes editor") as HTMLTextAreaElement;

    textarea.setSelectionRange(6, 6);
    fireEvent.keyDown(textarea, { key: "Enter" });
    expect(textarea.value).toBe("- item\n- ");

    const tabOnList = fireEvent.keyDown(textarea, { key: "Tab" });
    expect(tabOnList).toBe(false);
    expect(textarea.value).toBe("- item\n  - ");

    fireEvent.change(textarea, { target: { value: "plain text" } });
    textarea.setSelectionRange(5, 5);
    const tabOnPlain = fireEvent.keyDown(textarea, { key: "Tab" });
    expect(tabOnPlain).toBe(true);
    expect(textarea.value).toBe("plain text");
  });

  it("ignores formatting shortcuts and smart Enter during IME composition", () => {
    render(<Harness initial="- item" />);
    const textarea = screen.getByLabelText("Notes editor") as HTMLTextAreaElement;

    textarea.setSelectionRange(6, 6);
    const composing = fireEvent.keyDown(textarea, { key: "Enter", isComposing: true });
    expect(composing).toBe(true);
    expect(textarea.value).toBe("- item");

    const keyCode229 = fireEvent.keyDown(textarea, { key: "Enter", keyCode: 229 });
    expect(keyCode229).toBe(true);
    expect(textarea.value).toBe("- item");
  });

  it("toggles Preview and invokes onJumpToTimestamp when clicking a timestamp chip", () => {
    const onJump = vi.fn();
    render(
      <Harness
        initial="Key decision at [01:05]"
        allowPreviewToggle={true}
        onJumpToTimestamp={onJump}
      />
    );

    fireEvent.click(screen.getByRole("button", { name: "Preview" }));
    const chip = screen.getByRole("button", { name: /01:05/ });
    fireEvent.click(chip);
    expect(onJump).toHaveBeenCalledWith(65);

    fireEvent.click(screen.getByRole("button", { name: "Edit" }));
    expect(screen.getByLabelText("Notes editor")).toBeTruthy();
  });
});
