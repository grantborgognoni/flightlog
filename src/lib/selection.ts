// Selection by id, not by index. Filters, live updates and reloads never
// move the selection to a different row.

import type { TimelineDelta, TimelineRow } from './bindings.ts';

interface Keyed {
  seq: number;
}

/**
 * The visible row closest to `seq`: the row itself if it is visible,
 * otherwise the nearest one by sequence number, preferring the later one.
 */
export function nearestVisible<T extends Keyed>(rows: readonly T[], seq: number | null): number | null {
  if (rows.length === 0) return null;
  if (seq === null) return rows[0]!.seq;
  let best = rows[0]!;
  let bestDist = Infinity;
  for (const r of rows) {
    const d = Math.abs(r.seq - seq);
    if (d < bestDist || (d === bestDist && r.seq > best.seq)) {
      best = r;
      bestDist = d;
    }
  }
  return best.seq;
}

/** The row `delta` steps from `seq`, clamped to the ends of the list. */
export function step<T extends Keyed>(rows: readonly T[], seq: number | null, delta: number): number | null {
  if (rows.length === 0) return null;
  const at = seq === null ? -1 : rows.findIndex((r) => r.seq === seq);
  if (at < 0) return rows[delta >= 0 ? 0 : rows.length - 1]!.seq;
  const next = Math.max(0, Math.min(rows.length - 1, at + delta));
  return rows[next]!.seq;
}

/** Same as `step`, for lists keyed by string id. */
export function stepId<T>(items: readonly T[], id: string | null, delta: number, key: (t: T) => string): string | null {
  if (items.length === 0) return null;
  const at = id === null ? -1 : items.findIndex((t) => key(t) === id);
  if (at < 0) return key(items[delta >= 0 ? 0 : items.length - 1]!);
  return key(items[Math.max(0, Math.min(items.length - 1, at + delta))]!);
}

/**
 * Applies a live update. Changed rows are replaced where they are. Added
 * rows go after the last row of their parent's subtree, or at the end.
 */
export function mergeDelta(rows: readonly TimelineRow[], delta: TimelineDelta): TimelineRow[] {
  const out = rows.slice();
  const changed = new Map(delta.changed.map((r) => [r.seq, r]));
  for (let i = 0; i < out.length; i++) {
    const c = changed.get(out[i]!.seq);
    if (c) out[i] = { ...c, depth: out[i]!.depth };
  }
  const known = new Set(out.map((r) => r.seq));
  for (const row of delta.added) {
    if (known.has(row.seq)) continue;
    known.add(row.seq);
    const parentAt = row.parent_seq === null ? -1 : out.findIndex((r) => r.seq === row.parent_seq);
    if (parentAt < 0) {
      out.push(row);
      continue;
    }
    const parent = out[parentAt]!;
    let end = parentAt + 1;
    while (end < out.length && out[end]!.depth > parent.depth) end++;
    out.splice(end, 0, { ...row, depth: parent.depth + 1 });
  }
  return out;
}
