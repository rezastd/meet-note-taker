import { cleanup } from "@testing-library/react";
import { afterEach } from "vitest";

// jsdom does not implement scrollIntoView; components call it in effects
// to keep chat transcripts pinned to the latest message.
Element.prototype.scrollIntoView = () => {};

afterEach(() => {
  cleanup();
});
