import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { UseUpdaterReturn } from "../useUpdater";
import { UpdateBanner } from "./UpdateBanner";

function makeUpdater(overrides: Partial<UseUpdaterReturn> = {}): UseUpdaterReturn {
  return {
    pending: {
      version: "0.2.0",
      currentVersion: "0.1.0",
      notes: "Adds things.",
      update: {} as never,
    },
    phase: "idle",
    progressPct: null,
    checkError: null,
    installError: null,
    upToDate: false,
    lastCheckedAt: null,
    bannerVisible: true,
    checkNow: vi.fn(async () => {}),
    installNow: vi.fn(async () => {}),
    dismiss: vi.fn(),
    skipVersion: vi.fn(),
    ...overrides,
  } as UseUpdaterReturn;
}

describe("UpdateBanner", () => {
  it("renders nothing when no update is pending", () => {
    const { container } = render(
      <UpdateBanner updater={makeUpdater({ pending: null, bannerVisible: false })} />,
    );
    expect(container.firstChild).toBeNull();
  });

  it("announces the available version and wires install", () => {
    const updater = makeUpdater();
    render(<UpdateBanner updater={updater} />);

    expect(screen.getByText(/Folio v0\.2\.0/)).toBeTruthy();
    expect(screen.getByText(/Adds things\./)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Install & restart" }));
    expect(updater.installNow).toHaveBeenCalledTimes(1);
  });

  it("wires Later to dismiss and Skip to skipVersion", () => {
    const updater = makeUpdater();
    render(<UpdateBanner updater={updater} />);

    fireEvent.click(screen.getByRole("button", { name: "Later" }));
    expect(updater.dismiss).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getByRole("button", { name: "Skip this version" }));
    expect(updater.skipVersion).toHaveBeenCalledTimes(1);
  });

  it("shows download progress and disables actions while installing", () => {
    const updater = makeUpdater({ phase: "downloading", progressPct: 42 });
    render(<UpdateBanner updater={updater} />);

    const button = screen.getByRole("button", { name: "Downloading 42%" });
    expect((button as HTMLButtonElement).disabled).toBe(true);
  });
});
