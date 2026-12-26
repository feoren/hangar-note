import { describe, expect, it, vi } from "vitest";

import { createPictures } from "./listPictures";

const answer = { mime: "image/png", data: "AAAA" };
const address = "data:image/png;base64,AAAA";
const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

function held() {
  let finish: (value: unknown) => void = () => undefined;
  const load = vi.fn(
    () =>
      new Promise<unknown>((resolve) => {
        finish = resolve;
      }),
  );
  return {
    load,
    finish: (value: unknown = answer) => {
      finish(value);
    },
  };
}

describe("the pictures of the list (ADR 0080)", () => {
  it("fetches three at once and keeps what came", async () => {
    const pictures = createPictures();
    const jobs = ["a", "b", "c", "d"].map((key) => ({ key, ...held() }));
    const seen = vi.fn();
    for (const job of jobs) pictures.want(job, seen);
    expect(jobs.map((job) => job.load.mock.calls.length)).toEqual([1, 1, 1, 0]);
    jobs[0]?.finish();
    await settle();
    expect(seen).toHaveBeenCalledWith(address);
    expect(pictures.known("a")).toBe(address);
    expect(jobs[3]?.load).toHaveBeenCalled();
  });

  it("does not fetch what left sight before its turn, and one note once", async () => {
    const pictures = createPictures();
    const jobs = ["a", "b", "c", "d"].map((key) => ({ key, ...held() }));
    for (const job of jobs.slice(0, 3)) pictures.want(job, vi.fn());
    const late = jobs[3];
    if (late === undefined) throw new Error("job missing");
    pictures.want(late, vi.fn())();
    const again = vi.fn();
    const first = jobs[0];
    if (first === undefined) throw new Error("job missing");
    pictures.want(first, again);
    expect(first.load).toHaveBeenCalledTimes(1);
    first.finish();
    await settle();
    expect(again).toHaveBeenCalledWith(address);
    expect(late.load).not.toHaveBeenCalled();
  });

  it("keeps no failed call, keeps an empty answer, and forgets the oldest", async () => {
    const pictures = createPictures(1);
    pictures.want({ key: "a", load: () => Promise.reject(new Error("no")) }, vi.fn());
    await settle();
    expect(pictures.known("a")).toBeUndefined();
    pictures.want({ key: "b", load: () => Promise.resolve(null) }, vi.fn());
    await settle();
    expect(pictures.known("b")).toBeNull();
    pictures.want({ key: "c", load: () => Promise.resolve(answer) }, vi.fn());
    await settle();
    expect(pictures.known("b")).toBeUndefined();
  });
});
