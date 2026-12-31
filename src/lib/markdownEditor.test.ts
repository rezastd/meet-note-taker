import { describe, expect, it } from "vitest";
import {
  formatTimestampTag,
  handleSmartEnter,
  handleTabIndent,
  insertLink,
  insertTimestampAtSelection,
  toggleLinePrefix,
  wrapSelection,
} from "./markdownEditor";

describe("markdownEditor", () => {
  it("formats timestamp tags for MM:SS and H:MM:SS", () => {
    expect(formatTimestampTag(-5)).toBe("[00:00]");
    expect(formatTimestampTag(65)).toBe("[01:05]");
    expect(formatTimestampTag(3723)).toBe("[1:02:03]");
  });

  it("wraps, unwraps, and inserts placeholder with wrapSelection", () => {
    const wrapped = wrapSelection("hello world", 6, 11, "**", "**", "bold text");
    expect(wrapped).toEqual({
      value: "hello **world**",
      selectionStart: 8,
      selectionEnd: 13,
    });

    const unwrappedOuter = wrapSelection(wrapped.value, 8, 13, "**", "**", "bold text");
    expect(unwrappedOuter).toEqual({
      value: "hello world",
      selectionStart: 6,
      selectionEnd: 11,
    });

    const unwrappedInner = wrapSelection(wrapped.value, 6, 15, "**", "**", "bold text");
    expect(unwrappedInner).toEqual({
      value: "hello world",
      selectionStart: 6,
      selectionEnd: 11,
    });

    const collapsed = wrapSelection("hi ", 3, 3, "*", "*", "italic text");
    expect(collapsed).toEqual({
      value: "hi *italic text*",
      selectionStart: 4,
      selectionEnd: 15,
    });
  });

  it("handles URL selection, text selection, and collapsed selection in insertLink", () => {
    const fromUrl = insertLink("see https://example.com", 4, 23);
    expect(fromUrl.value).toBe("see [link](https://example.com)");
    expect(fromUrl.value.slice(fromUrl.selectionStart, fromUrl.selectionEnd)).toBe("link");

    const fromText = insertLink("read docs now", 5, 9);
    expect(fromText.value).toBe("read [docs](https://) now");
    expect(fromText.value.slice(fromText.selectionStart, fromText.selectionEnd)).toBe("https://");

    const collapsed = insertLink("", 0, 0);
    expect(collapsed.value).toBe("[link text](https://)");
    expect(collapsed.value.slice(collapsed.selectionStart, collapsed.selectionEnd)).toBe("https://");
  });

  it("cycles heading levels and toggles bullets and checklists", () => {
    expect(toggleLinePrefix("Title", 0, 0, "heading").value).toBe("## Title");
    expect(toggleLinePrefix("## Title", 0, 0, "heading").value).toBe("### Title");
    expect(toggleLinePrefix("### Title", 0, 0, "heading").value).toBe("Title");

    expect(toggleLinePrefix("Item", 0, 0, "bullet").value).toBe("- Item");
    expect(toggleLinePrefix("- Item", 0, 0, "bullet").value).toBe("Item");
    expect(toggleLinePrefix("- [x] Task", 0, 0, "bullet").value).toBe("- Task");

    expect(toggleLinePrefix("Task", 0, 0, "checklist").value).toBe("- [ ] Task");
    expect(toggleLinePrefix("- Task", 0, 0, "checklist").value).toBe("- [ ] Task");
    expect(toggleLinePrefix("- [ ] Task", 0, 0, "checklist").value).toBe("Task");
  });

  it("continues lists and exits empty markers on smart Enter", () => {
    const bullet = handleSmartEnter("- first", 7, 7);
    expect(bullet?.value).toBe("- first\n- ");

    const star = handleSmartEnter("  * nested", 10, 10);
    expect(star?.value).toBe("  * nested\n  * ");

    const ordered = handleSmartEnter("1. one", 6, 6);
    expect(ordered?.value).toBe("1. one\n2. ");

    const todo = handleSmartEnter("- [x] done", 10, 10);
    expect(todo?.value).toBe("- [x] done\n- [ ] ");

    const exitBullet = handleSmartEnter("- first\n- ", 10, 10);
    expect(exitBullet).toEqual({
      value: "- first\n",
      selectionStart: 8,
      selectionEnd: 8,
    });

    const exitOrdered = handleSmartEnter("2. ", 3, 3);
    expect(exitOrdered).toEqual({
      value: "",
      selectionStart: 0,
      selectionEnd: 0,
    });

    const exitCheck = handleSmartEnter("- [ ] ", 6, 6);
    expect(exitCheck).toEqual({
      value: "",
      selectionStart: 0,
      selectionEnd: 0,
    });

    expect(handleSmartEnter("plain line", 10, 10)).toBeNull();
  });

  it("indents and outdents list items while returning null on plain collapsed lines", () => {
    expect(handleTabIndent("plain text", 5, 5, false)).toBeNull();

    const indented = handleTabIndent("- child", 7, 7, false);
    expect(indented).toEqual({
      value: "  - child",
      selectionStart: 9,
      selectionEnd: 9,
    });

    const outdented = handleTabIndent("  - child", 9, 9, true);
    expect(outdented).toEqual({
      value: "- child",
      selectionStart: 7,
      selectionEnd: 7,
    });

    const multi = handleTabIndent("one\ntwo", 0, 7, false);
    expect(multi?.value).toBe("  one\n  two");
  });

  it("inserts timestamp tags with clean surrounding spacing", () => {
    expect(insertTimestampAtSelection("discussedbudget", 9, 9, 65).value).toBe(
      "discussed [01:05] budget"
    );
    expect(insertTimestampAtSelection("note ", 5, 5, 12).value).toBe("note [00:12]");
  });
});
