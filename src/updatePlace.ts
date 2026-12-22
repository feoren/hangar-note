// Where the one "Update" button stands (UpdatePillButton.tsx, ADR 0040): in the sidebar's head
// beside the app's name while the sidebar shows, else at the top right of the notes, before the
// look switch. Both places draw the button and only the one named here shows it, so there are never
// two. NotesArea.tsx knows whether the sidebar shows and provides the place.

import { createContext } from "react";

export type UpdatePlace = "sidebar" | "notes";

export const UpdatePlaceContext = createContext<UpdatePlace>("notes");
