// The window's Content Security Policy and prototype freeze (src-tauri/tauri.conf.json). The policy
// is what keeps injected markup from running code or loading anything from elsewhere, so it is
// parsed here and held to its rules.

import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

import { describe, expect, it } from "vitest";

/** The directives of a policy, each with its sources (CSP Level 3 serialization). */
function parseCsp(policy: string): Map<string, string[]> {
  const directives = new Map<string, string[]>();
  for (const part of policy.split(";")) {
    const [name, ...sources] = part.trim().split(/\s+/);
    if (name === undefined || name === "") continue;
    const key = name.toLowerCase();
    // The first occurrence of a directive wins; browsers ignore later ones.
    if (!directives.has(key)) directives.set(key, sources);
  }
  return directives;
}

/** A field of a parsed JSON object, `undefined` when there is none. */
function field(value: unknown, key: string): unknown {
  if (typeof value !== "object" || value === null || !(key in value)) return undefined;
  return Object.entries(value).find(([name]) => name === key)?.[1];
}

function readSecurity(): Record<string, unknown> {
  const path = join(import.meta.dirname, "..", "src-tauri", "tauri.conf.json");
  const config: unknown = JSON.parse(readFileSync(path, "utf8"));
  const security = field(field(config, "app"), "security");
  if (typeof security !== "object" || security === null) throw new Error("app.security missing");
  return Object.fromEntries(Object.entries(security));
}

function policy(): Map<string, string[]> {
  const csp = readSecurity()["csp"];
  if (typeof csp !== "string") throw new Error("app.security.csp must be one string");
  return parseCsp(csp);
}

/** The sources a fetch directive falls back to when it is not given (`default-src`). */
function effective(directives: Map<string, string[]>, name: string): string[] {
  return directives.get(name) ?? directives.get("default-src") ?? [];
}

describe("parseCsp", () => {
  it("splits directives and sources and keeps the first of a repeated directive", () => {
    const parsed = parseCsp(" default-src 'self' ;script-src 'self' ; ; script-src * ");
    expect(parsed.get("default-src")).toEqual(["'self'"]);
    expect(parsed.get("script-src")).toEqual(["'self'"]);
    expect([...parsed.keys()]).toEqual(["default-src", "script-src"]);
  });
});

describe("the window's security policy", () => {
  it("allows no frames and no plugins", () => {
    const directives = policy();
    expect(directives.get("frame-src")).toEqual(["'none'"]);
    expect(directives.get("object-src")).toEqual(["'none'"]);
    expect(directives.get("frame-ancestors")).toEqual(["'none'"]);
  });

  it("runs only the app's own scripts: no eval and no inline script anywhere", () => {
    const directives = policy();
    for (const [name, sources] of directives) {
      expect(sources, name).not.toContain("'unsafe-eval'");
      expect(sources, name).not.toContain("'wasm-unsafe-eval'");
    }
    const scripts = effective(directives, "script-src");
    expect(scripts).toEqual(["'self'"]);
    expect(scripts).not.toContain("'unsafe-inline'");
    for (const name of ["script-src-elem", "script-src-attr"]) {
      expect(directives.get(name) ?? [], name).not.toContain("'unsafe-inline'");
    }
  });

  it("styles only from the app's own files; inline styles only as attributes", () => {
    const directives = policy();
    expect(effective(directives, "style-src")).not.toContain("'unsafe-inline'");
    expect(directives.get("style-src-attr")).toEqual(["'unsafe-inline'"]);
  });

  it("reaches nothing over plain http but the IPC host, and no wildcard host", () => {
    for (const [name, sources] of policy()) {
      for (const source of sources) {
        const lower = source.toLowerCase();
        if (lower.startsWith("http:")) {
          expect(lower, name).toBe("http://ipc.localhost");
          expect(name).toBe("connect-src");
        }
        expect(source, name).not.toContain("*");
        expect(lower, name).not.toMatch(/^(ws|wss|blob|filesystem):/u);
        if (lower === "data:") expect(name).toBe("img-src");
      }
    }
    expect(policy().get("connect-src")).toEqual(["ipc:", "http://ipc.localhost"]);
  });

  it("freezes the prototypes and keeps Tauri's nonces for its own inline code", () => {
    const security = readSecurity();
    expect(security["freezePrototype"]).toBe(true);
    expect(security["dangerousDisableAssetCspModification"]).toBeUndefined();
    // No separate, weaker policy for development builds.
    expect(security["devCsp"]).toBeUndefined();
  });
});

function readConfig(name: string): unknown {
  return JSON.parse(readFileSync(join(import.meta.dirname, "..", "src-tauri", name), "utf8"));
}

/** ADR 0003 "Updater rules" and ADR 0014: what the updater may do is fixed in the config. */
describe("the updater", () => {
  const updater = field(field(readConfig("tauri.conf.json"), "plugins"), "updater");

  it("asks GitHub's latest release over HTTPS only, never a weaker transport", () => {
    expect(field(updater, "endpoints")).toEqual([
      "https://github.com/feoren/hangar-note/releases/latest/download/latest.json",
    ]);
    for (const name of [
      "dangerousInsecureTransportProtocol",
      "dangerousAcceptInvalidCerts",
      "dangerousAcceptInvalidHostnames",
    ]) {
      expect(field(updater, name), name).toBeUndefined();
    }
  });

  it("installs only what the release key signed, for the version announced", () => {
    const pubkey = field(updater, "pubkey");
    if (typeof pubkey !== "string") throw new Error("plugins.updater.pubkey missing");
    const decoded = Buffer.from(pubkey, "base64").toString("utf8");
    expect(decoded).toMatch(/^untrusted comment: minisign public key: [0-9A-F]{16}\n/u);
    expect(field(updater, "requireSignedVersion")).toBe(true);
    expect(field(updater, "allowDowngrades")).toBeUndefined();
    expect(field(field(updater, "windows"), "installMode")).toBe("passive");
  });

  it("gives no window an updater permission: the backend's own commands do it", () => {
    for (const name of ["capabilities/hub.json", "capabilities/note.json"]) {
      const permissions = field(readConfig(name), "permissions");
      if (!Array.isArray(permissions)) throw new Error(`${name} has no permissions`);
      for (const permission of permissions) {
        expect(JSON.stringify(permission), name).not.toMatch(/updater/u);
      }
    }
  });
});

/** ADR 0017: the quick search window may search, open one note, close itself and show itself. */
/** The installer starts nothing it fetched itself: Microsoft's WebView2 bootstrapper is inside it. */
describe("the Windows installer", () => {
  it("carries the WebView2 bootstrapper", () => {
    const windows = field(field(readConfig("tauri.conf.json"), "bundle"), "windows");
    expect(field(field(windows, "webviewInstallMode"), "type")).toBe("embedBootstrapper");
  });
});

describe("the quick search window's capability", () => {
  it("grants only its own commands, and only to the window labelled search", () => {
    const capability = readConfig("capabilities/search.json");
    expect(field(capability, "windows")).toEqual(["search"]);
    expect(field(capability, "permissions")).toEqual([
      "allow-search-settings",
      "allow-quick-search",
      "allow-open-search-hit",
      "allow-close-search",
      "allow-window-ready",
    ]);
  });

  it("leaves the other windows without the search's commands and every window without the clipboard", () => {
    for (const name of ["capabilities/hub.json", "capabilities/note.json"]) {
      const permissions = field(readConfig(name), "permissions");
      if (!Array.isArray(permissions)) throw new Error(`${name} has no permissions`);
      for (const command of [
        "quick-search",
        "open-search-hit",
        "close-search",
        "search-settings",
      ]) {
        expect(permissions, name).not.toContain(`allow-${command}`);
      }
    }
    for (const name of [
      "capabilities/hub.json",
      "capabilities/note.json",
      "capabilities/search.json",
    ]) {
      expect(JSON.stringify(field(readConfig(name), "permissions")), name).not.toMatch(
        /clipboard-manager:|global-shortcut:/u,
      );
    }
  });
});

/** ADR 0018: each window gets only its own part of tidying up and fading. */
describe("arranging and see-through sticky notes", () => {
  const permissionsOf = (name: string): unknown[] => {
    const permissions = field(readConfig(name), "permissions");
    if (!Array.isArray(permissions)) throw new Error(`${name} has no permissions`);
    return permissions;
  };

  it("lets only the notes area arrange the sticky notes", () => {
    expect(permissionsOf("capabilities/hub.json")).toContain("allow-arrange-stickies");
    expect(permissionsOf("capabilities/note.json")).not.toContain("allow-arrange-stickies");
    expect(permissionsOf("capabilities/search.json")).not.toContain("allow-arrange-stickies");
  });

  it("lets only a sticky note roll itself up, with no further window permission", () => {
    expect(permissionsOf("capabilities/note.json")).toContain("allow-set-note-rolled-up");
    expect(permissionsOf("capabilities/note.json")).toContain("allow-note-rolled-up");
    expect(permissionsOf("capabilities/hub.json")).not.toContain("allow-note-rolled-up");
    expect(permissionsOf("capabilities/hub.json")).not.toContain("allow-set-note-rolled-up");
    expect(permissionsOf("capabilities/shared-note.json")).not.toContain(
      "allow-set-note-rolled-up",
    );
    expect(permissionsOf("capabilities/shared-note.json")).toContain("allow-shared-sticky-roll");
    expect(permissionsOf("capabilities/note.json")).not.toContain("allow-shared-sticky-roll");
    expect(permissionsOf("capabilities/note.json")).not.toContain("allow-shared-sticky-rolled");
    expect(permissionsOf("capabilities/shared-note.json")).toContain("allow-shared-sticky-rolled");
  });

  it("lets only a sticky note switch its own see-through, with no further window permission", () => {
    expect(permissionsOf("capabilities/note.json")).toContain("allow-set-note-see-through");
    expect(permissionsOf("capabilities/hub.json")).not.toContain("allow-set-note-see-through");
    const windowPermissions = permissionsOf("capabilities/note.json").filter(
      (permission) => typeof permission === "string" && permission.startsWith("core:window:"),
    );
    expect(windowPermissions).toEqual(["core:window:allow-start-dragging"]);
  });
});

/** ADR 0019: the notes area works with earlier versions; a sticky note may only ask to see its own. */
describe("earlier versions", () => {
  const permissionsOf = (name: string): unknown[] => {
    const permissions = field(readConfig(name), "permissions");
    if (!Array.isArray(permissions)) throw new Error(`${name} has no permissions`);
    return permissions;
  };
  const hubOnly = [
    "allow-list-versions",
    "allow-read-version",
    "allow-restore-version",
    "allow-delete-versions",
    "allow-versions-summary",
    "allow-set-keep-versions",
  ];

  it("lets only the notes area list, read, restore and delete them", () => {
    for (const permission of hubOnly) {
      expect(permissionsOf("capabilities/hub.json")).toContain(permission);
      expect(permissionsOf("capabilities/note.json")).not.toContain(permission);
      expect(permissionsOf("capabilities/search.json")).not.toContain(permission);
    }
  });

  it("lets only a sticky note ask the notes area to show its versions", () => {
    expect(permissionsOf("capabilities/note.json")).toContain("allow-show-versions");
    expect(permissionsOf("capabilities/hub.json")).not.toContain("allow-show-versions");
    expect(permissionsOf("capabilities/search.json")).not.toContain("allow-show-versions");
  });

  it("lets only a sticky note ask the notes area to print its note (ADR 0037)", () => {
    expect(permissionsOf("capabilities/note.json")).toContain("allow-print-sticky");
    for (const other of ["hub", "search", "shared-notes", "shared-note"]) {
      expect(permissionsOf(`capabilities/${other}.json`)).not.toContain("allow-print-sticky");
    }
    // Printing itself is the page's own window.print(): no window may call Tauri's print.
    for (const each of ["hub", "note", "search", "shared-notes", "shared-note"]) {
      expect(
        permissionsOf(`capabilities/${each}.json`).some(
          (permission) =>
            JSON.stringify(permission).includes("print") && permission !== "allow-print-sticky",
        ),
      ).toBe(false);
    }
  });
});

/**
 * ADR 0016 and 0024: every note's title and the notes linking to one are read by the notes area
 * only; a sticky note, the quick search and the shared notes' windows learn nothing about other
 * notes.
 */
describe("links between notes", () => {
  const permissionsOf = (name: string): unknown[] => {
    const permissions = field(readConfig(name), "permissions");
    if (!Array.isArray(permissions)) throw new Error(`${name} has no permissions`);
    return permissions;
  };
  const hubOnly = ["allow-note-titles", "allow-note-backlinks"];

  it("lets only the notes area read the titles and the notes linking to one", () => {
    expect(field(readConfig("capabilities/hub.json"), "windows")).toEqual(["hub"]);
    for (const permission of hubOnly) {
      expect(permissionsOf("capabilities/hub.json")).toContain(permission);
      for (const name of [
        "capabilities/note.json",
        "capabilities/search.json",
        "capabilities/shared-note.json",
        "capabilities/shared-notes.json",
      ]) {
        expect(permissionsOf(name), name).not.toContain(permission);
      }
    }
  });

  it("names the notes linking here in the notes area's description", () => {
    const description = field(readConfig("capabilities/hub.json"), "description");
    expect(typeof description === "string" ? description : "").toContain(
      "the notes whose links name the open note",
    );
  });
});

/**
 * ADR 0027: the branch a project folder has checked out and that branch's note. The backend reads
 * the folder's git files itself, without a process; only the notes area asks, for a folder it
 * names, so no other window may.
 */
describe("the note of a branch", () => {
  const permissionsOf = (name: string): unknown[] => {
    const permissions = field(readConfig(name), "permissions");
    if (!Array.isArray(permissions)) throw new Error(`${name} has no permissions`);
    return permissions;
  };
  const hubOnly = ["allow-project-branch", "allow-find-branch-note", "allow-create-branch-note"];

  it("lets only the notes area read a project's branch and find or create its note", () => {
    expect(field(readConfig("capabilities/hub.json"), "windows")).toEqual(["hub"]);
    for (const permission of hubOnly) {
      expect(permissionsOf("capabilities/hub.json")).toContain(permission);
      for (const name of [
        "capabilities/note.json",
        "capabilities/search.json",
        "capabilities/shared-note.json",
        "capabilities/shared-notes.json",
      ]) {
        expect(permissionsOf(name), name).not.toContain(permission);
      }
    }
  });

  it("says in the notes area's description that no process runs for it", () => {
    const description = field(readConfig("capabilities/hub.json"), "description");
    expect(typeof description === "string" ? description : "").toContain(
      "the branch a project folder has checked out (read from its git files, no process)",
    );
  });
});

/** ADR 0020: sending to Hangar; a sticky note sends only its own note, the search nothing. */
describe("sending a note to Hangar", () => {
  const permissionsOf = (name: string): unknown[] => {
    const permissions = field(readConfig(name), "permissions");
    if (!Array.isArray(permissions)) throw new Error(`${name} has no permissions`);
    return permissions;
  };
  const shared = ["allow-hangar-installed", "allow-hangar-sessions", "allow-hangar-waiting"];

  it("gives the notes area and the sticky notes the reading commands, the search none", () => {
    for (const permission of shared) {
      expect(permissionsOf("capabilities/hub.json")).toContain(permission);
      expect(permissionsOf("capabilities/note.json")).toContain(permission);
      expect(permissionsOf("capabilities/search.json")).not.toContain(permission);
    }
  });

  it("lets each window send only through its own command", () => {
    expect(permissionsOf("capabilities/hub.json")).toContain("allow-send-note-to-hangar");
    expect(permissionsOf("capabilities/hub.json")).not.toContain("allow-send-sticky-to-hangar");
    expect(permissionsOf("capabilities/note.json")).toContain("allow-send-sticky-to-hangar");
    expect(permissionsOf("capabilities/note.json")).not.toContain("allow-send-note-to-hangar");
    for (const permission of ["allow-send-note-to-hangar", "allow-send-sticky-to-hangar"]) {
      expect(permissionsOf("capabilities/search.json")).not.toContain(permission);
    }
  });
});

/** ADR 0021 and 0022, "Sticky notes and sending": a shared note on the desktop has its own minimal
 * capability; it reaches only its own note through the backend, never a private note's commands. */
describe("shared notes on the desktop", () => {
  const permissionsOf = (name: string): unknown[] => {
    const permissions = field(readConfig(name), "permissions");
    if (!Array.isArray(permissions)) throw new Error(`${name} has no permissions`);
    return permissions;
  };
  const stickyOnly = [
    "allow-shared-sticky-status",
    "allow-shared-sticky-read",
    "allow-shared-sticky-save",
    "allow-shared-sticky-rename",
    "allow-shared-sticky-set-look",
    "allow-shared-sticky-roll",
    "allow-shared-sticky-rolled",
    "allow-shared-sticky-close",
    "allow-send-shared-sticky-to-hangar",
  ];

  const chat = ["models", "start", "next", "cancel", "consent", "start-hangar"].map(
    (name) => `allow-chat-${name}`,
  );

  it("gives the chat's commands to the windows with a note, never to the quick search", () => {
    for (const name of ["hub", "note", "shared-note"]) {
      expect(permissionsOf(`capabilities/${name}.json`), name).toEqual(
        expect.arrayContaining(chat),
      );
    }
    for (const permission of chat) {
      expect(permissionsOf("capabilities/search.json")).not.toContain(permission);
    }
    // Withdrawing agreements belongs to the settings of the notes area.
    expect(permissionsOf("capabilities/hub.json")).toContain("allow-chat-reset-consents");
    for (const name of ["note", "shared-note", "search"]) {
      expect(permissionsOf(`capabilities/${name}.json`), name).not.toContain(
        "allow-chat-reset-consents",
      );
    }
  });

  it("grants exactly what a shared sticky note needs, to its windows only", () => {
    const capability = readConfig("capabilities/shared-note.json");
    expect(field(capability, "windows")).toEqual(["shared-note-*"]);
    expect(permissionsOf("capabilities/shared-note.json")).toEqual([
      "core:event:allow-listen",
      "core:event:allow-unlisten",
      "core:window:allow-start-dragging",
      ...stickyOnly,
      "allow-note-flushed",
      // The picker's one command (ADR 0041); changing and removing stay with the notes area.
      "allow-add-own-color",
      "allow-set-note-text-size",
      "allow-copy-text",
      "allow-open-hub",
      "allow-get-settings",
      "allow-window-ready",
      "allow-hangar-installed",
      "allow-hangar-sessions",
      "allow-hangar-waiting",
      // The chat in the note (ADR 0050): the backend takes the note from the window.
      ...chat,
      // Reading the text snippets (ADR 0072); changing them stays with the notes area.
      "allow-list-snippets",
    ]);
  });

  it("keeps its commands from every other window and the notes area's from it", () => {
    for (const name of [
      "capabilities/hub.json",
      "capabilities/note.json",
      "capabilities/search.json",
      "capabilities/shared-notes.json",
    ]) {
      for (const permission of stickyOnly) {
        expect(permissionsOf(name), name).not.toContain(permission);
      }
    }
    const own = permissionsOf("capabilities/shared-note.json");
    for (const permission of [
      "allow-shared-read",
      "allow-shared-save",
      "allow-shared-status",
      "allow-shared-to-desktop",
      "allow-send-shared-to-hangar",
      "allow-get-sticky",
      "allow-write-sticky",
      "allow-delete-note",
      "allow-send-sticky-to-hangar",
    ]) {
      expect(own).not.toContain(permission);
    }
  });

  it("lets only the notes area list, open and bring back a shared note's earlier versions", () => {
    for (const permission of [
      "allow-shared-versions",
      "allow-shared-read-version",
      "allow-shared-restore-version",
    ]) {
      expect(permissionsOf("capabilities/shared-notes.json")).toContain(permission);
      for (const name of [
        "capabilities/hub.json",
        "capabilities/note.json",
        "capabilities/search.json",
        "capabilities/shared-note.json",
      ]) {
        expect(permissionsOf(name), name).not.toContain(permission);
      }
    }
  });

  it("lets only the notes area read the Team level's overview and say that it shows", () => {
    for (const permission of ["allow-shared-team-overview", "allow-shared-team-level"]) {
      expect(field(readConfig("capabilities/shared-notes.json"), "windows")).toEqual(["hub"]);
      expect(permissionsOf("capabilities/shared-notes.json")).toContain(permission);
      for (const name of [
        "capabilities/hub.json",
        "capabilities/note.json",
        "capabilities/search.json",
        "capabilities/shared-note.json",
      ]) {
        expect(permissionsOf(name), name).not.toContain(permission);
      }
    }
  });

  it("lets only the notes area put a shared note onto the desktop or send one by its key", () => {
    for (const permission of ["allow-shared-to-desktop", "allow-send-shared-to-hangar"]) {
      expect(field(readConfig("capabilities/shared-notes.json"), "windows")).toEqual(["hub"]);
      expect(permissionsOf("capabilities/shared-notes.json")).toContain(permission);
      expect(permissionsOf("capabilities/note.json")).not.toContain(permission);
      expect(permissionsOf("capabilities/search.json")).not.toContain(permission);
    }
  });
});

/** ADR 0026: the third-party notices ship beside the program and only the notes area reads them. */
describe("the third-party notices", () => {
  const permissionsOf = (name: string): unknown[] => {
    const permissions = field(readConfig(name), "permissions");
    if (!Array.isArray(permissions)) throw new Error(`${name} has no permissions`);
    return permissions;
  };

  it("are a resource of the installer under their own name", () => {
    const resources = field(field(readConfig("tauri.conf.json"), "bundle"), "resources");
    expect(resources).toEqual({ "../THIRD_PARTY_NOTICES.md": "THIRD_PARTY_NOTICES.md" });
  });

  it("are read by the notes area only", () => {
    expect(permissionsOf("capabilities/hub.json")).toContain("allow-third-party-notices");
    for (const name of [
      "capabilities/note.json",
      "capabilities/search.json",
      "capabilities/shared-note.json",
      "capabilities/shared-notes.json",
    ]) {
      expect(permissionsOf(name), name).not.toContain("allow-third-party-notices");
    }
  });
});

/**
 * ADR 0028: a sticky note switches only its own "only with the active project"; the notes area
 * only reads which sticky notes are hidden. No window gets a new window permission for it.
 */
describe("sticky notes shown only with their project", () => {
  const permissionsOf = (name: string): unknown[] => {
    const permissions = field(readConfig(name), "permissions");
    if (!Array.isArray(permissions)) throw new Error(`${name} has no permissions`);
    return permissions;
  };
  const others = (keep: string) =>
    [
      "capabilities/hub.json",
      "capabilities/note.json",
      "capabilities/search.json",
      "capabilities/shared-note.json",
      "capabilities/shared-notes.json",
    ].filter((name) => name !== keep);

  it("lets only a private sticky note switch the option", () => {
    expect(field(readConfig("capabilities/note.json"), "windows")).toEqual(["note-*"]);
    expect(permissionsOf("capabilities/note.json")).toContain("allow-set-note-project-only");
    for (const name of others("capabilities/note.json")) {
      expect(permissionsOf(name), name).not.toContain("allow-set-note-project-only");
    }
  });

  it("lets only the notes area read which sticky notes are hidden", () => {
    expect(permissionsOf("capabilities/hub.json")).toContain("allow-hidden-stickies");
    for (const name of others("capabilities/hub.json")) {
      expect(permissionsOf(name), name).not.toContain("allow-hidden-stickies");
    }
  });

  it("lets a sticky note pin only itself and the notes area only unpin (ADR 0052)", () => {
    for (const permission of ["allow-open-programs", "allow-set-note-program"]) {
      expect(permissionsOf("capabilities/note.json")).toContain(permission);
      for (const name of others("capabilities/note.json")) {
        expect(permissionsOf(name), name).not.toContain(permission);
      }
    }
    expect(permissionsOf("capabilities/hub.json")).toContain("allow-show-note-always");
  });

  it("gives each window only its own command for the text in images (ADR 0051)", () => {
    expect(permissionsOf("capabilities/note.json")).toContain("allow-read-sticky-image-text");
    expect(permissionsOf("capabilities/note.json")).not.toContain("allow-read-note-image-text");
    expect(permissionsOf("capabilities/hub.json")).toContain("allow-read-note-image-text");
    for (const name of ["capabilities/search.json", "capabilities/shared-note.json"]) {
      expect(JSON.stringify(permissionsOf(name)), name).not.toContain("image-text");
    }
  });

  it("adds no window permission to the sticky note", () => {
    const windowPermissions = permissionsOf("capabilities/note.json").filter(
      (permission) => typeof permission === "string" && permission.startsWith("core:window:"),
    );
    expect(windowPermissions).toEqual(["core:window:allow-start-dragging"]);
  });
});

/**
 * ADR 0029: only the notes area imports a folder of Markdown files. The folder dialog is the
 * backend's own, so no window gets a dialog or file system permission for it. Every capability
 * file in the folder counts, also one added later.
 */
describe("importing notes from a Markdown folder", () => {
  const folder = join(import.meta.dirname, "..", "src-tauri", "capabilities");
  const capabilities = readdirSync(folder)
    .filter((name) => name.endsWith(".json"))
    .map((name) => `capabilities/${name}`);
  const permissionsOf = (name: string): unknown[] => {
    const permissions = field(readConfig(name), "permissions");
    if (!Array.isArray(permissions)) throw new Error(`${name} has no permissions`);
    return permissions;
  };
  /** A permission as a string, or as an object with its `identifier` (scoped permissions). */
  const identifiers = (name: string): string[] =>
    permissionsOf(name).flatMap((permission) => {
      if (typeof permission === "string") return [permission];
      const identifier = field(permission, "identifier");
      return typeof identifier === "string" ? [identifier] : [];
    });
  const commands = ["allow-import-preview", "allow-import-run", "allow-import-cancel"];

  it("reads every capability file", () => {
    expect(capabilities).toContain("capabilities/hub.json");
    expect(capabilities.length).toBeGreaterThanOrEqual(5);
  });

  it("lets only the notes area prepare, run and stop an import", () => {
    for (const command of commands) {
      expect(identifiers("capabilities/hub.json")).toContain(command);
      for (const name of capabilities.filter((each) => each !== "capabilities/hub.json")) {
        expect(identifiers(name), name).not.toContain(command);
      }
    }
  });

  it("grants no window a dialog or file system permission, as a string or an object", () => {
    for (const name of capabilities) {
      const plugins = identifiers(name).filter(
        (identifier) => identifier.startsWith("dialog:") || identifier.startsWith("fs:"),
      );
      expect(plugins, name).toEqual([]);
    }
  });
});

/** ADR 0043: tabs are the windows' own affair; a sticky note names only its own group's tabs. */
describe("sticky notes as tabs", () => {
  const permissionsOf = (name: string): unknown[] => {
    const permissions = field(readConfig(name), "permissions");
    if (!Array.isArray(permissions)) throw new Error(`${name} has no permissions`);
    return permissions;
  };
  const sticky = [
    "allow-note-tabs",
    "allow-activate-tab",
    "allow-move-tab",
    "allow-close-tab",
    "allow-close-tabs",
    "allow-detach-tab",
  ];
  const all = ["hub", "note", "search", "shared-note", "shared-notes"];

  it("gives the tab commands to private sticky notes only", () => {
    for (const permission of sticky) {
      for (const name of all) {
        const permissions = permissionsOf(`capabilities/${name}.json`);
        expect(permissions.includes(permission), name).toBe(name === "note");
      }
    }
  });

  it("lets only the notes area attach a note as a tab", () => {
    for (const name of all) {
      const permissions = permissionsOf(`capabilities/${name}.json`);
      expect(permissions.includes("allow-attach-tab"), name).toBe(name === "hub");
    }
  });
});

describe("dictation (ADR 0049)", () => {
  // The microphone is opened by the backend alone: no page may ever ask for it or the camera.
  it("denies the windows the microphone and the camera", () => {
    expect(field(readSecurity()["headers"], "Permissions-Policy")).toBe("microphone=(), camera=()");
  });

  const permissionsOf = (name: string): unknown[] => {
    const permissions = field(readConfig(name), "permissions");
    return Array.isArray(permissions) ? permissions : [];
  };

  it("lets every note window that dictates record, and only the notes area set it up", () => {
    expect(field(readConfig("capabilities/dictation.json"), "windows")).toEqual([
      "hub",
      "note-*",
      "shared-note-*",
    ]);
    // A locked note on the desktop never dictates (ADR 0053).
    expect(permissionsOf("capabilities/dictation.json")).toEqual(
      ["prefs", "start", "stop", "cancel", "take"].map((name) => `allow-dictation-${name}`),
    );
    expect(field(readConfig("capabilities/dictation-settings.json"), "windows")).toEqual(["hub"]);
    expect(permissionsOf("capabilities/dictation-settings.json")).toEqual([
      "allow-set-dictation-prefs",
      "allow-dictation-status",
      "allow-dictation-install-model",
      "allow-dictation-cancel-install",
      "allow-dictation-remove-model",
    ]);
  });
});

describe("text snippets, clean up and show again later (ADR 0072 to 0074)", () => {
  const files = () =>
    readdirSync(join(import.meta.dirname, "..", "src-tauri", "capabilities"))
      .filter((file) => file.endsWith(".json"))
      .map((file) => `capabilities/${file}`);
  const holders = (permission: string) =>
    files()
      .filter((file) =>
        JSON.stringify(field(readConfig(file), "permissions")).includes(`"${permission}"`),
      )
      .sort();

  it("lets only the notes area change anything", () => {
    for (const command of [
      "create-snippet",
      "update-snippet",
      "delete-snippet",
      "restore-snippet",
      "set-note-snooze",
      "see-note-snooze",
      "cleanup-scan",
      "cleanup-cancel",
      "cleanup-delete",
    ]) {
      expect(holders(`allow-${command}`), command).toEqual(["capabilities/hub.json"]);
    }
  });

  it("lets the windows that write notes read the snippets, and no other", () => {
    expect(holders("allow-list-snippets")).toEqual([
      "capabilities/hub.json",
      "capabilities/locked-note.json",
      "capabilities/note.json",
      "capabilities/shared-note.json",
    ]);
  });
});

/** ADR 0075 and 0076: splitting, merging and the titles turned down. */
describe("the commands of splitting, merging and link suggestions", () => {
  it("are granted to the notes area and to no other window", () => {
    const commands = [
      "split-note",
      "merge-notes",
      "undo-restructure",
      "ignore-link-title",
      "reset-ignored-links",
    ].map((command) => `allow-${command}`);
    const folder = new URL("../src-tauri/capabilities/", import.meta.url);
    for (const name of readdirSync(folder)) {
      const granted = JSON.stringify(field(readConfig(`capabilities/${name}`), "permissions"));
      for (const command of commands) {
        if (name === "hub.json") expect(granted, command).toContain(command);
        else expect(granted, `${name} ${command}`).not.toContain(command);
      }
    }
  });
});

describe("the capabilities", () => {
  const dir = join(import.meta.dirname, "..", "src-tauri", "capabilities");

  it.each(["allow-set-note-symbol", "allow-read-note-thumbnail"])(
    "gives %s to the notes area alone",
    (permission) => {
      const holders = readdirSync(dir).filter((file) =>
        readFileSync(join(dir, file), "utf8").includes(`"${permission}"`),
      );
      expect(holders).toEqual(["hub.json"]);
    },
  );
});
