import { beforeEach, describe, expect, it, vi } from "vitest";

const api = vi.hoisted(() => ({
  rememberHub: vi.fn<(memory: string) => Promise<null>>(() => Promise.resolve(null)),
  hubMemory: vi.fn((): Promise<string | null> => Promise.resolve(null)),
}));

vi.mock("./api", () => api);

const {
  freshSession,
  parseSession,
  rememberCommand,
  rememberSession,
  resetSession,
  restoreSession,
  session,
  sessionText,
} = await import("./hubSession");

beforeEach(() => {
  resetSession();
  api.rememberHub.mockClear();
});

describe("the notes area's session", () => {
  it("comes back as it went", () => {
    const value = {
      ...freshSession(),
      scope: { kind: "project" } as const,
      chosen: "C:\\Projekte\\Demo",
      colors: new Set(["sky", "mint"] as const),
      categories: new Set(["c1"]),
      previews: new Set(["general\nabc"]),
      boards: new Set(["general\ndef"]),
      note: { folder: { path: null }, id: "abc" },
    };
    expect(parseSession(sessionText(value))).toEqual(value);
    const project = { ...value, note: { folder: { path: "C:\\Projekte\\Demo" }, id: "x" } };
    expect(parseSession(sessionText(project)).note).toEqual(project.note);
  });

  it("starts fresh from anything missing or malformed", () => {
    expect(parseSession(null)).toEqual(freshSession());
    expect(parseSession("not json")).toEqual(freshSession());
    expect(parseSession("[]")).toEqual(freshSession());
    const odd = parseSession(
      JSON.stringify({
        scope: "elsewhere",
        chosen: 7,
        colors: ["sky", "purple", 3],
        categories: ["", "c".repeat(2000), "ok"],
        note: { folder: { path: 5 }, id: "abc" },
      }),
    );
    expect(odd.scope).toBeNull();
    expect(odd.chosen).toBeNull();
    expect([...odd.colors]).toEqual(["sky"]);
    expect([...odd.categories]).toEqual(["ok"]);
    expect(odd.note).toBeNull();
    expect(parseSession(JSON.stringify({ note: { folder: { path: null } } })).note).toBeNull();
  });

  it("is sent once per change and read back before the first render", async () => {
    session.scope = { kind: "all" };
    rememberSession();
    rememberSession();
    expect(api.rememberHub).toHaveBeenCalledTimes(1);
    const sent = api.rememberHub.mock.calls[0]?.[0] ?? null;
    session.chosen = "/p";
    rememberSession();
    expect(api.rememberHub).toHaveBeenCalledTimes(2);

    const previews = session.previews;
    resetSession();
    api.hubMemory.mockResolvedValueOnce(sent);
    await restoreSession();
    expect(session.scope).toEqual({ kind: "all" });
    expect(session.chosen).toBeNull();
    // The notes area holds the preview set itself; it stays the same object.
    expect(session.previews).toBe(previews);
  });

  it("keeps the last commands, the latest first, and drops what is none", async () => {
    rememberCommand("print");
    rememberCommand("theme");
    rememberCommand("print");
    const sent = api.rememberHub.mock.calls.at(-1)?.[0] ?? null;
    resetSession();
    expect(session.commands).toEqual([]);
    api.hubMemory.mockResolvedValueOnce(sent);
    await restoreSession();
    expect(session.commands).toEqual(["print", "theme"]);
    expect(parseSession('{"commands":[1,"","print",null]}').commands).toEqual(["print"]);
    expect(parseSession('{"commands":"print"}').commands).toEqual([]);
  });

  it("starts fresh without a backend", async () => {
    session.scope = { kind: "team" };
    api.hubMemory.mockRejectedValueOnce(new Error("no backend"));
    await restoreSession();
    expect(session.scope).toBeNull();
  });
});
