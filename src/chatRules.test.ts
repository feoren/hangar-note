import { describe, expect, it } from "vitest";

import type { ChatModel } from "./chatApi";
import { allowed, destinationOf, groupOf, lostText, pickModel, startProblem } from "./chatRules";
import { createTranslator } from "./i18n";

const model = (id: string, more: Partial<ChatModel> = {}): ChatModel => ({
  id,
  name: id,
  source: "Ollama",
  place: "local",
  network: false,
  target: `t-${id}`,
  provider: "ollama",
  recommended: true,
  efforts: [],
  ...more,
});

const NONE = {
  images: 0,
  links: 0,
  tasks: 0,
  ticks: 0,
  code: 0,
  shrunk: false,
  added: [],
  more: 0,
};
const cloud = model("cloud", { place: "cloud" });
const away = model("away", { network: true, fit: "good" });
const slow = model("slow", { fit: "slower" });
const good = model("good", { fit: "good" });
const huge = model("huge", { fit: "tooLarge" });

describe("the model to start with", () => {
  it("is the best fitting one on this computer", () => {
    expect(pickModel([cloud, away, huge, slow, good], null, null, false)).toBe("good");
  });

  it("is never one elsewhere without a choice", () => {
    expect(pickModel([cloud, away, huge], null, null, false)).toBeNull();
  });

  it("is the one chosen last, where the note allows it", () => {
    expect(pickModel([good, cloud], null, "cloud", false)).toBe("cloud");
    expect(pickModel([good, cloud], null, "cloud", true)).toBe("good");
    expect(pickModel([good, slow], "slow", "good", false)).toBe("slow");
  });

  it("falls back from a model that went to this computer or to none", () => {
    expect(pickModel([cloud, good], "gone", "cloud", false)).toBe("good");
    expect(pickModel([cloud, away], "gone", "cloud", false)).toBeNull();
    // Chosen last and not offered any more, as when Hangar leaves Claude out: never another cloud.
    expect(pickModel([cloud, good], null, "left-out", false)).toBe("good");
    expect(pickModel([cloud, away], null, "left-out", false)).toBeNull();
  });

  it("keeps a conversation with its destination", () => {
    expect(destinationOf(good)).toBe(destinationOf(slow));
    expect(destinationOf(away)).not.toBe(destinationOf({ ...away, target: "other" }));
    expect(destinationOf(cloud)).not.toBe("here");
  });

  it("names a model on another computer as such", () => {
    expect(groupOf(away)).toBe("network");
    expect(allowed(away, true)).toBe(false);
  });
});

describe("what the person is told", () => {
  const t = createTranslator("en");

  it("tells a used-up limit from a busy Hangar", () => {
    expect(startProblem({ status: "busy", retryMs: 60_000 })).toEqual({ key: "chat.busyLimit" });
    expect(startProblem({ status: "busy", retryMs: null })).toEqual({ key: "chat.busy" });
  });

  it("lists code blocks and a text that shrank", () => {
    expect(lostText(t, { ...NONE, code: 1, shrunk: true })).toBe(
      "Missing in the proposal: Code blocks: 1\nThe proposal is less than half as long.",
    );
  });

  it("lists what a proposal would lose", () => {
    expect(lostText(t, { ...NONE, images: 1, tasks: 2 })).toBe(
      "Missing in the proposal: images: 1, tasks: 2",
    );
    expect(lostText(t, NONE)).toBeNull();
  });
});
