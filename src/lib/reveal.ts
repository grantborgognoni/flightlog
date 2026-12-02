// The reveal switch and text already on screen.

/**
 * True when text loaded with the switch at `loadedRevealed` may stay on
 * screen while it is `revealNow`. Masked text may stay while its reload
 * runs. Revealed text goes the moment the switch turns off.
 */
export function mayShow(loadedRevealed: boolean, revealNow: boolean): boolean {
  return revealNow || !loadedRevealed;
}

/**
 * Events shown one at a time with "Show here" while the switch stays off.
 * They belong to one version of the session's log: `log` is when it was
 * last rebuilt from the start, or undefined when it never was.
 */
export interface ShownHere {
  log: number | undefined;
  seqs: ReadonlySet<number>;
}

export const NONE_SHOWN: ShownHere = { log: undefined, seqs: new Set() };

/** Adds an event. A rebuilt log starts the set again. */
export function showHere(shown: ShownHere, seq: number, log: number | undefined): ShownHere {
  const kept = shown.log === log ? shown.seqs : [];
  return { log, seqs: new Set([...kept, seq]) };
}

/** True when the event was shown here in the log's current version. */
export function isShownHere(shown: ShownHere, seq: number, log: number | undefined): boolean {
  return shown.log === log && shown.seqs.has(seq);
}
