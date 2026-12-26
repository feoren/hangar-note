// @vitest-environment happy-dom
import { act } from "react";
import { createRoot } from "react-dom/client";
import { afterEach, describe, expect, it, vi } from "vitest";

const read = vi.hoisted(() => vi.fn<() => Promise<unknown>>());
vi.mock("./api", () => ({ readNoteThumbnail: read }));

import { NotePicture } from "./NotePicture";

Reflect.set(globalThis, "IS_REACT_ACT_ENVIRONMENT", true);

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("the picture of a row (ADR 0080)", () => {
  it("is fetched only once its place comes near sight", async () => {
    let report: (intersecting: boolean) => void = () => undefined;
    vi.stubGlobal(
      "IntersectionObserver",
      class {
        constructor(callback: (entries: { isIntersecting: boolean }[]) => void) {
          report = (isIntersecting) => {
            callback([{ isIntersecting }]);
          };
        }
        observe() {}
        disconnect() {}
      },
    );
    read.mockResolvedValue({ mime: "image/png", data: "AAAA" });
    const container = document.createElement("div");
    const root = createRoot(container);
    const note = {
      folder: { path: null },
      folderKey: "general",
      id: "one",
      updatedAt: 1,
      picture: "assets/a.png",
    };
    await act(async () => {
      root.render(<NotePicture note={note} className="note-picture" />);
      await Promise.resolve();
    });
    expect(read).not.toHaveBeenCalled();
    expect(container.querySelector(".note-picture")).not.toBeNull();
    await act(async () => {
      report(true);
      await new Promise((resolve) => setTimeout(resolve, 0));
    });
    expect(read).toHaveBeenCalledTimes(1);
    expect(container.querySelector("img")?.getAttribute("src")).toBe("data:image/png;base64,AAAA");
    await act(async () => {
      root.unmount();
      await Promise.resolve();
    });
  });

  it.each(["list-wrap", "paper-board"])(
    "counts from the %s that scrolls, not the window",
    (name) => {
      let seen: Element | Document | null | undefined;
      vi.stubGlobal(
        "IntersectionObserver",
        class {
          constructor(_: unknown, options: IntersectionObserverInit) {
            seen = options.root;
          }
          observe() {}
          disconnect() {}
        },
      );
      const container = document.createElement("div");
      container.className = name;
      const inside = container.appendChild(document.createElement("div"));
      const root = createRoot(inside);
      const note = {
        folder: { path: null },
        folderKey: "general",
        id: "two",
        updatedAt: 2,
        picture: "assets/b.png",
      };
      act(() => {
        root.render(<NotePicture note={note} className="note-picture" />);
      });
      expect(seen).toBe(container);
      act(() => {
        root.unmount();
      });
    },
  );
});
