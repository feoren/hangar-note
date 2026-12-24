// @vitest-environment happy-dom
// Whether Hangar is installed, as the windows learn it.
import { act, useEffect } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { useHangarInstalled } from "./useHangar";

const installed = vi.hoisted(() => vi.fn<() => Promise<boolean>>());
vi.mock("./api", () => ({ hangarInstalled: installed }));

let root: Root;
let hook: ReturnType<typeof useHangarInstalled>;

function Probe() {
  const answer = useHangarInstalled();
  useEffect(() => {
    hook = answer;
  });
  return null;
}

beforeEach(async () => {
  Reflect.set(globalThis, "IS_REACT_ACT_ENVIRONMENT", true);
  installed.mockResolvedValue(true);
  root = createRoot(document.createElement("div"));
  await act(async () => {
    root.render(<Probe />);
    await Promise.resolve();
  });
});

afterEach(() => {
  act(() => {
    root.unmount();
  });
});

const refresh = () =>
  act(async () => {
    hook.refresh();
    await new Promise((resolve) => setTimeout(resolve, 0));
  });

describe("whether Hangar is installed", () => {
  it("keeps the last known answer when a question fails", async () => {
    expect(hook.installed).toBe(true);
    installed.mockRejectedValueOnce(new Error("busy"));
    await refresh();
    expect(hook.installed).toBe(true);
    installed.mockResolvedValueOnce(false);
    await refresh();
    expect(hook.installed).toBe(false);
  });
});
