// How a note of an earlier question stands now (ADR 0070). A note gone from its folder is either
// in the trash or locked away; where that cannot be told, it counts as locked, the careful side.

import { listTrash, readNote, storageError } from "./api";
import type { NoteLook } from "./askController";

export const lookAtNote: NoteLook = async (source) => {
  const folder = { path: source.path };
  try {
    await readNote(folder, source.id);
    return "here";
  } catch (error) {
    // A read that failed for another reason says nothing about the note.
    if (storageError(error) !== "not-found") return "here";
  }
  try {
    const trash = await listTrash(folder);
    return trash.some((row) => row.id === source.id) ? "deleted" : "locked";
  } catch {
    return "locked";
  }
};
