// Files attached to private notes (ADR 0065): a note links a copy beside it as
// `[name](files/<hash>/<name>)`. This module holds the rules and the memory of the window: which
// address is an attached file, its Markdown, what a card shows. Drawing is fileCardView.ts, the
// editor's part editorFiles.ts. The backend checks every address again (attachments.rs); nothing
// here decides what may be opened.

/** The largest file a note takes, as the backend's `MAX_FILE_BYTES`. */
export const MAX_FILE_BYTES = 100 * 1024 * 1024;

const PATH = 'files\\/[0-9a-f]{32}\\/[^\\s()<>"]+';
const WHOLE = new RegExp(`^${PATH}$`);
// The label without brackets, as the image links; a `!` before it is no image of a file. The
// address may stand in angle brackets, but only literally: an address written with entities or
// backslashes draws no card, here and in the preview.
const LINK = new RegExp(`(!?)\\[([^[\\]\\n]*)\\]\\((?:<(${PATH})>|(${PATH}))\\)`, "g");

/** The name in an address, decoded; `null` for one that is no plain file name. */
export function fileNameOf(address: string): string | null {
  if (!WHOLE.test(address)) return null;
  const parts = address.split("/");
  if (parts.length !== 3) return null;
  let name: string;
  try {
    name = decodeURIComponent(parts[2] ?? "");
  } catch {
    return null;
  }
  const plain = !/[/\\:\p{Cc}]/u.test(name) && !/^[.\s]|[.\s]$/u.test(name);
  return name !== "" && plain ? name : null;
}

/** Whether `address` names an attached file in the one form that is ever asked for. */
export function isFilePath(address: unknown): address is string {
  return typeof address === "string" && fileNameOf(address) !== null;
}

/** A link to an attached file in a text. */
export interface FileLink {
  from: number;
  to: number;
  path: string;
  name: string;
}

/** Every link to an attached file in `text`, in order. Code is not told apart here. */
export function fileLinks(text: string): FileLink[] {
  if (!text.includes("files/")) return [];
  return Array.from(text.matchAll(LINK)).flatMap((match) => {
    const path = match[3] ?? match[4] ?? "";
    const name = fileNameOf(path);
    if (name === null) return [];
    return [{ from: match.index, to: match.index + match[0].length, path, name }];
  });
}

/** A file the backend attached. */
export interface AttachedFile {
  address: string;
  name: string;
}

/**
 * The Markdown of an attached file. The name holds no bracket (the backend replaces them); a
 * backtick would pair with one further on and take the link apart.
 */
export function fileMarkdown(file: AttachedFile): string {
  return `[${file.name.replace(/[[\]]/g, "").replace(/`/g, "'")}](${file.address})`;
}

/** The type of a file as its card names it: the extension in capitals, `null` without one. */
export function fileType(name: string): string | null {
  const dot = name.lastIndexOf(".");
  const extension = dot > 0 ? name.slice(dot + 1) : "";
  return extension === "" || extension.length > 8 ? null : extension.toUpperCase();
}

/** What a card shows of an attached file. */
export interface FileInfo {
  name: string;
  size: number;
  action: "open" | "show";
}

/** `value` as the backend's answer about a file, else `null`. */
export function parseFileInfo(value: unknown): FileInfo | null {
  if (typeof value !== "object" || value === null) return null;
  if (!("name" in value && "size" in value && "action" in value)) return null;
  const { name, size, action } = value;
  if (typeof name !== "string" || typeof size !== "number") return null;
  return action === "open" || action === "show" ? { name, size, action } : null;
}

/** From this size on, copying takes long enough to be said. */
export const LARGE_FILE_BYTES = 10 * 1024 * 1024;

/** What the person asks for: a click, "Open anyway" or "Show in folder" (attachments.rs). */
export type FileWish = "open" | "anyway" | "show";

/** A file that was not opened: what is said, and the buttons beside it. */
export interface FileRefusal {
  message: "files.changed" | "files.busy";
  actions: { label: "files.openAnyway" | "files.reveal"; run: () => void }[];
}

/** Opens the file at `path`; a changed or busy one is told to `refused`, nothing else happens. */
export function openFile(
  scope: FileScope,
  path: string,
  refused: (refusal: FileRefusal) => void,
  failed: (error: unknown) => void,
  wish: FileWish = "open",
): void {
  scope.open(path, wish).catch((error: unknown) => {
    if (error !== "file-changed" && error !== "file-busy") {
      failed(error);
      return;
    }
    const again = (next: FileWish) => () => {
      openFile(scope, path, refused, failed, next);
    };
    const show = { label: "files.reveal", run: again("show") } as const;
    refused(
      error === "file-busy"
        ? { message: "files.busy", actions: [show] }
        : {
            message: "files.changed",
            actions: [{ label: "files.openAnyway", run: again("anyway") }, show],
          },
    );
  });
}

/** The files of the notes of one scope, as a window reaches them. */
export interface FileScope {
  /** What a card shows, `null` when the file is not there. */
  info: (path: string) => Promise<FileInfo | null>;
  /** Opens the file or shows it in its folder, as the backend decides for this wish. */
  open: (path: string, wish: FileWish) => Promise<void>;
  /** Copies a file dropped into the window. */
  add: (file: File) => Promise<AttachedFile>;
  /** Lets the person choose files in the system's dialog; `copying` once they are chosen. */
  pick: (
    copying: (large: boolean) => void,
  ) => Promise<{ files: AttachedFile[]; failed: string | null }>;
}

/** What a scope needs of the backend. */
export interface FileBackend {
  read: (path: string) => Promise<unknown>;
  open: (path: string, wish: FileWish) => Promise<unknown>;
  add: (name: string, bytes: Uint8Array) => Promise<AttachedFile>;
  pick: (
    copying: (large: boolean) => void,
  ) => Promise<{ files: AttachedFile[]; failed: string | null }>;
}

export function fileScope(backend: FileBackend): FileScope {
  return {
    info: (path) =>
      isFilePath(path) ? backend.read(path).then(parseFileInfo, () => null) : Promise.resolve(null),
    open: async (path, wish) => {
      if (isFilePath(path)) await backend.open(path, wish);
    },
    add: async (file) => {
      // Refused before 100 MB are read into memory for nothing.
      // eslint-disable-next-line @typescript-eslint/only-throw-error -- the backend's error codes
      if (file.size > MAX_FILE_BYTES) throw "file-too-large";
      // A dropped folder cannot be read.
      const bytes = await file.arrayBuffer().catch(() => {
        // eslint-disable-next-line @typescript-eslint/only-throw-error -- the backend's error codes
        throw "file-not-plain";
      });
      return backend.add(file.name, new Uint8Array(bytes));
    },
    pick: (copying) => backend.pick(copying),
  };
}

/** A dropped file that goes into the note as an image (ADR 0038), not as an attachment. */
export function isImageFile(file: { type: string }): boolean {
  return ["image/png", "image/jpeg", "image/gif", "image/webp"].includes(file.type);
}
