import { expect, it } from "vitest";

import { createDeleteGuard, DOUBLE_CLICK_MS } from "./deleteGuard";

it("lets no second delete through while one runs or right after it", () => {
  let time = 0;
  const guard = createDeleteGuard(() => time);
  expect(guard.begin()).toBe(true);
  time = 10 * DOUBLE_CLICK_MS;
  expect(guard.begin()).toBe(false);
  guard.end();
  time += DOUBLE_CLICK_MS - 1;
  expect(guard.begin()).toBe(false);
  time += 1;
  expect(guard.begin()).toBe(true);
});
