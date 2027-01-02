import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { EmailDraft, MeetingSyncState } from "../../types";
import { EmailComposeDialog } from "./EmailComposeDialog";

function makeDraft(overrides: Partial<EmailDraft> = {}): EmailDraft {
  return {
    subject: "Meeting summary: Design Review — Jan 2, 2027",
    body: "Summary\nAll good.\n\nAction items\n- [ ] Ship it",
    recipients: [
      { name: "Elena Park", email: "elena@example.com" },
      { name: "Sam Ortiz", email: null },
    ],
    notionUrl: null,
    notionTargetId: null,
    localOnly: false,
    ...overrides,
  };
}

describe("EmailComposeDialog", () => {
  beforeEach(() => {
    vi.restoreAllMocks();
  });

  it("flags the name-only recipient, accepts an address, and opens the mail app", async () => {
    const { api } = await import("../../lib");
    vi.spyOn(api, "getEmailDraft").mockResolvedValue(makeDraft());
    const openSpy = vi.spyOn(api, "openMailDraft").mockResolvedValue(undefined);

    render(<EmailComposeDialog meetingId="m1" onClose={vi.fn()} />);

    expect(await screen.findByLabelText("Subject")).toBeTruthy();
    expect(screen.getByText(/No email on file/)).toBeTruthy();

    const emailInputs = screen.getAllByLabelText("Recipient email");
    expect((emailInputs[0] as HTMLInputElement).value).toBe("elena@example.com");
    fireEvent.change(emailInputs[1], { target: { value: "sam@example.com" } });

    fireEvent.click(screen.getByRole("button", { name: /Open in mail app/ }));

    expect(await screen.findByText("Draft opened in your mail app")).toBeTruthy();
    expect(openSpy).toHaveBeenCalledWith(
      ["elena@example.com", "sam@example.com"],
      "Meeting summary: Design Review — Jan 2, 2027",
      "Summary\nAll good.\n\nAction items\n- [ ] Ship it"
    );
  });

  it("warns for local-only meetings and inserts the Notion link after sync-now", async () => {
    const { api } = await import("../../lib");
    vi.spyOn(api, "getEmailDraft").mockResolvedValue(
      makeDraft({ localOnly: true, notionTargetId: "t1", recipients: [] })
    );
    const syncedState: MeetingSyncState = {
      meetingId: "m1",
      targetId: "t1",
      targetName: "Notion",
      targetKind: "notion",
      status: "synced",
      remoteId: "page-1",
      remoteUrl: "https://notion.so/page-1",
      contentHash: null,
      lastSyncedAt: "2027-01-02T11:00:00Z",
      lastError: null,
      retryCount: 0,
      nextRetryAt: null,
      updatedAt: "2027-01-02T11:00:00Z",
    };
    const syncSpy = vi.spyOn(api, "syncMeetingNow").mockResolvedValue([syncedState]);

    render(<EmailComposeDialog meetingId="m1" onClose={vi.fn()} />);

    expect(await screen.findByText(/marked Local-Only/)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: /Sync to Notion now/ }));

    await waitFor(() => {
      expect(syncSpy).toHaveBeenCalledWith("m1", "t1");
    });
    const body = await screen.findByLabelText("Body");
    await waitFor(() => {
      expect((body as HTMLTextAreaElement).value).toContain(
        "Full notes in Notion: https://notion.so/page-1"
      );
    });
  });

  it("blocks opening while a recipient address is invalid", async () => {
    const { api } = await import("../../lib");
    vi.spyOn(api, "getEmailDraft").mockResolvedValue(
      makeDraft({ recipients: [{ name: "Sam Ortiz", email: "not-an-email" }] })
    );
    const openSpy = vi.spyOn(api, "openMailDraft").mockResolvedValue(undefined);

    render(<EmailComposeDialog meetingId="m1" onClose={vi.fn()} />);

    expect(await screen.findByText("Not a valid email address.")).toBeTruthy();
    const button = screen.getByRole("button", {
      name: /Open in mail app/,
    }) as HTMLButtonElement;
    expect(button.disabled).toBe(true);
    expect(openSpy).not.toHaveBeenCalled();
  });

  it("flags over-length drafts instead of truncating them", async () => {
    const { api } = await import("../../lib");
    vi.spyOn(api, "getEmailDraft").mockResolvedValue(
      makeDraft({ body: "x".repeat(2100) })
    );

    render(<EmailComposeDialog meetingId="m1" onClose={vi.fn()} />);

    expect(await screen.findByText(/Long draft:/)).toBeTruthy();
    const body = screen.getByLabelText("Body") as HTMLTextAreaElement;
    expect(body.value).toHaveLength(2100);
  });

  it("surfaces draft load errors", async () => {
    const { api } = await import("../../lib");
    vi.spyOn(api, "getEmailDraft").mockRejectedValue(
      new Error("This meeting has no enhanced notes to email yet.")
    );

    render(<EmailComposeDialog meetingId="m1" onClose={vi.fn()} />);

    expect(
      await screen.findByText(/no enhanced notes to email yet/)
    ).toBeTruthy();
  });
});
