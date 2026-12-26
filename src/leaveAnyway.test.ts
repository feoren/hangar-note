import { describe, expect, it } from "vitest";

import { createLeaveAnyway, LEAVE_ANYWAY_MS, leaveStep, WARNING_SEEN_MS } from "./leaveAnyway";

function clock(start = 1_000_000) {
  let now = start;
  return {
    now: () => now,
    advance: (ms: number) => {
      now += ms;
    },
  };
}

describe("createLeaveAnyway", () => {
  it("stays on the first refusal and leaves on a second one within ten seconds", () => {
    const time = clock();
    const guard = createLeaveAnyway(time.now);
    expect(guard.refused()).toBe(false);
    time.advance(LEAVE_ANYWAY_MS - 1);
    expect(guard.refused()).toBe(true);
    // Left: the next note starts over.
    expect(guard.refused()).toBe(false);
  });

  it("counts a try after ten seconds as a first one again", () => {
    const time = clock();
    const guard = createLeaveAnyway(time.now);
    expect(guard.refused()).toBe(false);
    time.advance(LEAVE_ANYWAY_MS);
    expect(guard.refused()).toBe(false);
    time.advance(1);
    expect(guard.refused()).toBe(true);
  });

  it("forgets a refusal once a save worked", () => {
    const time = clock();
    const guard = createLeaveAnyway(time.now);
    expect(guard.refused()).toBe(false);
    guard.reset();
    time.advance(1);
    expect(guard.refused()).toBe(false);
  });

  it("does not count a try that was asked for before the warning could be seen", () => {
    const time = clock();
    const guard = createLeaveAnyway(time.now);
    const asked = time.now();
    time.advance(300);
    expect(guard.refused(asked)).toBe(false);
    // Clicked while the first save was still on its way, and the second click of a double click.
    expect(guard.refused(asked + 200)).toBe(false);
    expect(guard.refused(time.now() + WARNING_SEEN_MS - 1)).toBe(false);
    time.advance(WARNING_SEEN_MS);
    expect(guard.refused(time.now())).toBe(true);
  });

  it("does not leave when the clock went back", () => {
    const time = clock();
    const guard = createLeaveAnyway(time.now);
    expect(guard.refused()).toBe(false);
    time.advance(-1);
    expect(guard.refused()).toBe(false);
  });
});

describe("leaveStep", () => {
  it("leaves once everything is saved and forgets an earlier refusal", () => {
    const time = clock();
    const guard = createLeaveAnyway(time.now);
    expect(leaveStep(false, true, guard)).toBe("stay");
    expect(leaveStep(true, true, guard)).toBe("leave");
    time.advance(1);
    expect(leaveStep(false, true, guard)).toBe("stay");
  });

  it("drops the text only on the person's second try within ten seconds", () => {
    const time = clock();
    const guard = createLeaveAnyway(time.now);
    expect(leaveStep(false, true, guard)).toBe("stay");
    time.advance(LEAVE_ANYWAY_MS - 1);
    expect(leaveStep(false, true, guard)).toBe("drop");
    expect(leaveStep(false, true, guard)).toBe("stay");
  });

  it("never drops for a request, and a request never counts as a first try", () => {
    const time = clock();
    const guard = createLeaveAnyway(time.now);
    expect(leaveStep(false, false, guard)).toBe("stay");
    time.advance(1);
    expect(leaveStep(false, false, guard)).toBe("stay");
    expect(leaveStep(false, true, guard)).toBe("stay");
    time.advance(1);
    expect(leaveStep(false, false, guard)).toBe("stay");
    expect(leaveStep(false, true, guard)).toBe("drop");
  });
});
