// The answers behind the "Team" level (ADR 0022, "Team level"): while the level shows, every
// project folder of the sidebar is asked for its shared notes with the read-only
// `shared_team_overview`, at most TEAM_PARALLEL at once, and
// the answers are kept here, so the level renders from them and never asks on a render. Asked
// again when the level shows, when the folders change, when Hangar's team state changed
// (`team-changed`), when another program changed a folder's shared notes (`shared-changed`) and,
// as every team area does, when the window gets the focus back. While the level is hidden nothing
// is asked; the answers stay, so showing it again shows them at once and then the fresh ones.
// While it shows a team's folder, the backend keeps Hangar's team poll running
// (`shared_team_level`), so `team-changed` reaches the level for as long as it shows.
//
// Which folders, how an answer reads and what the level shows live in teamOverview.ts.

import { useCallback, useEffect, useRef, useState } from "react";

import type { Translate } from "./i18n";
import { onSharedChanged, onTeamChanged, sharedTeamLevel, sharedTeamOverview } from "./sharedApi";
import {
  askTeamFolder,
  runLimited,
  TEAM_PARALLEL,
  teamStateOf,
  type TeamAnswers,
  type TeamAsk,
  type TeamCandidate,
  type TeamFolderShown,
  type TeamState,
} from "./teamOverview";

export interface TeamLevelOptions {
  /** Whether the level shows now; only then is anything asked. */
  shown: boolean;
  /** The project folders of the sidebar, in its order (teamOverview.ts `teamCandidates`). */
  candidates: readonly TeamCandidate[];
  t: Translate;
}

export function useTeamLevel({ shown, candidates, t }: TeamLevelOptions): TeamState {
  const [answers, setAnswers] = useState<TeamAnswers>(() => new Map());
  const latest = useRef({ shown, candidates, t });
  useEffect(() => {
    latest.current = { shown, candidates, t };
  });
  /** Folder keys waiting to be asked; a question while a round runs waits for the next round. */
  const queue = useRef(new Set<string>());
  const running = useRef(false);

  const pump = useCallback(async () => {
    if (running.current) return;
    running.current = true;
    try {
      while (queue.current.size > 0) {
        const keys = new Set(queue.current);
        queue.current.clear();
        const { candidates: now, t: say } = latest.current;
        const asked = now.filter((candidate) => keys.has(candidate.folderKey));
        const ask: TeamAsk = {
          overview: (key) => sharedTeamOverview(key, say("notes.untitled")),
        };
        const shown = await runLimited(asked, TEAM_PARALLEL, (candidate) =>
          askTeamFolder(candidate.folderKey, ask),
        );
        // One update per round, so the folders do not move while their answers come in.
        setAnswers((old) => {
          const next = new Map<string, TeamFolderShown | null>(old);
          asked.forEach((candidate, index) => next.set(candidate.folderKey, shown[index] ?? null));
          return next;
        });
      }
    } finally {
      running.current = false;
    }
  }, []);

  /** Asks the folders `keys` (every folder without), only while the level shows. */
  const ask = useCallback(
    (keys?: readonly string[]) => {
      if (!latest.current.shown) return;
      const all = latest.current.candidates.map((candidate) => candidate.folderKey);
      for (const key of keys ?? all) queue.current.add(key);
      void pump();
    },
    [pump],
  );

  // Shown, or the folders changed while it shows: every folder again.
  const folderKeys = candidates.map((candidate) => candidate.folderKey).join(" ");
  useEffect(() => {
    if (shown) ask();
  }, [shown, folderKeys, ask]);

  useEffect(() => {
    const stopTeam = onTeamChanged(() => {
      ask();
    }).catch(() => null);
    const stopShared = onSharedChanged((key) => {
      if (latest.current.candidates.some((candidate) => candidate.folderKey === key)) ask([key]);
    }).catch(() => null);
    const again = () => {
      ask();
    };
    window.addEventListener("focus", again);
    return () => {
      window.removeEventListener("focus", again);
      void stopTeam.then((unlisten) => unlisten?.());
      void stopShared.then((unlisten) => unlisten?.());
    };
  }, [ask]);

  const state = teamStateOf(candidates, answers);
  // Told on every change and once at the start (a reloaded window leaves no stale "shown"), and
  // "not shown" when the notes area goes.
  const following = shown && state.kind === "folders";
  useEffect(() => {
    tellLevel(following);
  }, [following]);
  useEffect(
    () => () => {
      tellLevel(false);
    },
    [],
  );

  return state;
}

/** Tells the backend whether the level shows a team's folder; a failure only ends the poll sooner. */
function tellLevel(shown: boolean) {
  sharedTeamLevel(shown).catch(() => null);
}
