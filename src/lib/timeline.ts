// Which timeline rows the session view shows.

import type { FileEditView, TimelineRow } from './bindings.ts';

/** The session timeline's Show filter. */
export type RowFilter = 'all' | 'tools' | 'errors';

export function isProblem(r: TimelineRow): boolean {
  return r.status === 'error' || r.test === 'fail';
}

function shows(r: TimelineRow, filter: RowFilter, thinking: boolean): boolean {
  if (!thinking && r.kind === 'thinking') return false;
  if (filter === 'tools') return r.kind === 'tool' || r.kind === 'agent';
  if (filter === 'errors') return isProblem(r);
  return true;
}

/** The rows the Show filter and the Thinking switch leave on screen. */
export function showRows(rows: readonly TimelineRow[], filter: RowFilter, thinking: boolean): TimelineRow[] {
  return rows.filter((r) => shows(r, filter, thinking));
}

/** How many of the `added` rows are on screen, for the new-events chip. */
export function countShown(rows: readonly TimelineRow[], added: readonly number[], filter: RowFilter, thinking: boolean): number {
  const ids = new Set(added);
  return rows.filter((r) => ids.has(r.seq) && shows(r, filter, thinking)).length;
}

/** True when both lists hold the same edits in the same order, judged by `seq`. */
export function sameEdits(a: readonly FileEditView[] | null, b: readonly FileEditView[] | null): boolean {
  if (a === null || b === null) return a === b;
  return a.length === b.length && a.every((e, i) => e.seq === b[i]!.seq);
}
