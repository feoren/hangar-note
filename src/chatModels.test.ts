import { describe, expect, it } from "vitest";

import type { ChatModel, ChatProvider } from "./chatApi";
import {
  effortFor,
  effortSteps,
  elapsedText,
  modelSections,
  pickerBox,
  searchable,
  waitingProviders,
  withIdea,
} from "./chatModels";

const model = (id: string, more: Partial<ChatModel> = {}): ChatModel => ({
  id,
  name: id,
  source: "Ollama",
  place: "local",
  network: false,
  target: "t",
  provider: "ollama",
  recommended: true,
  efforts: [],
  ...more,
});
const cloud = (id: string, more: Partial<ChatModel> = {}) =>
  model(id, { place: "cloud", source: "OpenRouter", provider: "openrouter", ...more });
const provider = (id: string, more: Partial<ChatProvider> = {}): ChatProvider => ({
  id,
  name: id,
  place: "local",
  state: "ready",
  ...more,
});
const PROVIDERS = [
  provider("openrouter", { name: "OpenRouter", place: "cloud" }),
  provider("ollama", { name: "Ollama" }),
];
const PLAIN = { shared: false, pinned: null, query: "" };
const ids = (models: readonly ChatModel[]) => models.map((each) => each.id);
const many = Array.from({ length: 400 }, (_, index) =>
  cloud(`m${String(index)}`, { recommended: false }),
);

describe("the models by provider", () => {
  it("start on this computer and name one place each", () => {
    const sections = modelSections(
      [cloud("c"), model("away", { network: true }), model("here")],
      PROVIDERS,
      PLAIN,
    );
    expect(sections.map(({ name, group }) => [name, group])).toEqual([
      ["Ollama", "here"],
      ["Ollama", "network"],
      ["OpenRouter", "cloud"],
    ]);
  });

  it("show the recommended ones and the one in use, the others behind a button", () => {
    const [section] = modelSections([cloud("top"), ...many], PROVIDERS, {
      ...PLAIN,
      pinned: "m7",
    });
    expect(ids(section?.front ?? [])).toEqual(["top", "m7"]);
    expect(section?.rest).toHaveLength(399);
  });

  it("show a few of a provider that recommends none, and hide no handful", () => {
    expect(modelSections(many, PROVIDERS, PLAIN)[0]?.front).toHaveLength(4);
    const two = [cloud("top"), cloud("a", { recommended: false })];
    expect(modelSections(two, PROVIDERS, PLAIN)[0]).toMatchObject({ front: two, rest: [] });
  });

  it("are found by every word, in the provider's name too", () => {
    const list = [cloud("GPT mini"), cloud("GPT large"), model("gpt-oss"), ...many];
    const found = modelSections(list, PROVIDERS, { ...PLAIN, query: " openrouter gpt " });
    expect(found.map((each) => ids(each.front))).toEqual([["GPT mini", "GPT large"]]);
    expect(modelSections(list, PROVIDERS, { ...PLAIN, query: "nothing" })).toEqual([]);
  });

  it("leave out everything elsewhere for a shared note", () => {
    const list = [cloud("c"), model("away", { network: true }), model("here")];
    const sections = modelSections(list, PROVIDERS, { ...PLAIN, shared: true });
    expect(sections.map((each) => ids(each.front))).toEqual([["here"]]);
    expect(searchable([...many, model("here")], true)).toBe(false);
    expect(searchable(many, false)).toBe(true);
  });

  it("keep their section when the next answer names its provider by another id", () => {
    const first = modelSections([model("a", { provider: "p1" })], [provider("p1")], PLAIN);
    const second = modelSections(
      [model("a", { provider: "p2" })],
      [provider("p2", { name: "p1" })],
      PLAIN,
    );
    expect(second[0]?.key).toBe(first[0]?.key);
    const twins = [model("a", { provider: "p1" }), model("b", { provider: "p2" })];
    const same = [provider("p1", { name: "Local" }), provider("p2", { name: "Local" })];
    expect(new Set(modelSections(twins, same, PLAIN).map((each) => each.key)).size).toBe(2);
  });

  it("use the source as the name of a provider that is not listed", () => {
    expect(modelSections([model("a")], [], PLAIN)[0]?.name).toBe("Ollama");
  });
});

describe("the providers that are not ready", () => {
  it("say why, without those that are not there", () => {
    const providers = [
      ...PROVIDERS,
      provider("lm", { state: "notRunning" }),
      provider("far", { place: "cloud", state: "notRunning" }),
      provider("openai", { place: "cloud", state: "signIn" }),
      provider("groq", { place: "cloud", state: "checking" }),
      provider("jan", { state: "notInstalled" }),
      provider("codex", { place: "cloud", state: "unsupported" }),
    ];
    const reasons = (shared: boolean) =>
      waitingProviders([cloud("c")], providers, shared).map(({ id, text }) => [id, text]);
    expect(reasons(false)).toEqual([
      ["ollama", "chat.stateNoModels"],
      ["lm", "chat.stateNotRunning"],
      // Nobody starts a cloud provider: it cannot be reached.
      ["far", "chat.stateOffline"],
      ["openai", "chat.stateSignIn"],
      ["groq", "chat.stateChecking"],
    ]);
    expect(reasons(true).map(([id]) => id)).toEqual(["ollama", "lm"]);
  });
});

describe("the level a question goes with", () => {
  const known = model("known", { efforts: ["low", "medium", "max"], defaultEffort: "medium" });
  const unknown = model("unknown", { efforts: ["low", "high", "max"] });

  it("is only one the model takes, with Default where the default is not known", () => {
    expect(effortSteps(known)).toEqual(["low", "medium", "max"]);
    expect(effortSteps(unknown)).toEqual([null, "low", "high", "max"]);
    expect(effortSteps(model("one", { efforts: ["high"] }))).toEqual([]);
  });

  it("is the one chosen, else remembered, else the default, and never a guess", () => {
    expect(effortFor(known, {}, {})).toBe("medium");
    expect(effortFor(known, {}, { known: "low" })).toBe("low");
    expect(effortFor(known, { known: "max" }, { known: "low" })).toBe("max");
    expect(effortFor(known, {}, { known: "xhigh" })).toBe("medium");
    expect(effortFor(unknown, {}, {})).toBeNull();
    expect(effortFor(model("one", { efforts: ["high"] }), {}, { one: "high" })).toBeNull();
  });

  it("goes back to Default over a remembered one", () => {
    expect(effortFor(unknown, { unknown: null }, { unknown: "high" })).toBeNull();
  });
});

describe("the small things", () => {
  it("a suggestion never throws away typed words", () => {
    expect(withIdea("", "Shorter.", ["Shorter.", "Tasks."])).toBe("Shorter.");
    expect(withIdea("Tasks.", "Shorter.", ["Shorter.", "Tasks."])).toBe("Shorter.");
    expect(withIdea("In French", "Shorter.", ["Shorter."])).toBe("In French\nShorter.");
  });

  it("tells the time from the third second on", () => {
    expect(elapsedText(2_900)).toBeNull();
    expect(elapsedText(65_400)).toBe("1:05");
  });

  it("puts the window above its button, or over it in a small note", () => {
    const wide = { width: 1_200, height: 800 };
    expect(pickerBox({ left: 600, top: 740 }, wide, 300, false)).toEqual({
      left: 600,
      bottom: 64,
      width: 380,
      height: 300,
    });
    expect(pickerBox({ left: 1_100, top: 740 }, wide, 300, true)).toMatchObject({
      left: 812,
      height: 380,
    });
    expect(pickerBox({ left: 10, top: 130 }, { width: 200, height: 160 }, 900, true)).toEqual({
      left: 8,
      bottom: 8,
      width: 184,
      height: 144,
    });
  });
});
