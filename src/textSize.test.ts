import { describe, expect, it } from "vitest";

import { stepSize, TEXT_SIZES, wheelSteps } from "./textSize";

describe("stepSize", () => {
  it("goes through the fixed steps and stops at both ends", () => {
    const up = TEXT_SIZES.map((size) => stepSize(size, 1));
    expect(up).toEqual([...TEXT_SIZES.slice(1), 250]);
    const down = TEXT_SIZES.map((size) => stepSize(size, -1));
    expect(down).toEqual([70, ...TEXT_SIZES.slice(0, -1)]);
  });
});

describe("wheelSteps", () => {
  it("takes one step per notch, however far it reports", () => {
    const turn = wheelSteps();
    expect([turn(-100, 0, 0), turn(-120, 0, 10), turn(300, 0, 20)]).toEqual([1, 1, -1]);
    expect(turn(3, 1, 1000)).toBe(-1);
  });

  it("adds up the small events of a touchpad", () => {
    const turn = wheelSteps();
    const steps = Array.from({ length: 30 }, (_, at) => turn(-5, 0, at * 10));
    expect(steps.filter((step) => step === 1)).toHaveLength(3);
    expect(steps.filter((step) => step === -1)).toHaveLength(0);
  });

  it("starts anew after a pause or a change of direction", () => {
    const turn = wheelSteps();
    expect([turn(-40, 0, 0), turn(-40, 0, 1000), turn(40, 0, 1010)]).toEqual([0, 0, 0]);
  });
});
