import { describe, expect, it } from 'vitest';
import type { TimelineDelta, TimelineRow } from './bindings.ts';
import fixture from './fixtures/timeline-delta.json';
import { mergeDelta, nearestVisible, step, stepId } from './selection.ts';

function row(seq: number, depth = 0, parent_seq: number | null = null): TimelineRow {
  return {
    seq,
    depth,
    parent_seq,
    kind: 'tool',
    ts: null,
    duration_ms: null,
    label: 'Bash',
    text: `row ${seq}`,
    status: 'ok',
    test: null,
    agent_id: depth > 0 ? 'a1' : null,
    diff_added: 0,
    diff_removed: 0,
  };
}

describe('nearestVisible', () => {
  const rows = [row(2), row(5), row(9)];
  it('keeps a visible selection', () => expect(nearestVisible(rows, 5)).toBe(5));
  it('snaps a hidden selection to the closest row', () => {
    expect(nearestVisible(rows, 4)).toBe(5);
    expect(nearestVisible(rows, 8)).toBe(9);
  });
  it('prefers the later row on a tie', () => expect(nearestVisible(rows, 7)).toBe(9));
  it('picks the first row with no selection, and null with no rows', () => {
    expect(nearestVisible(rows, null)).toBe(2);
    expect(nearestVisible([], 3)).toBeNull();
  });
});

describe('step', () => {
  const rows = [row(2), row(5), row(9)];
  it('moves by id and clamps at the ends', () => {
    expect(step(rows, 5, 1)).toBe(9);
    expect(step(rows, 9, 1)).toBe(9);
    expect(step(rows, 2, -1)).toBe(2);
    expect(step(rows, 2, 99)).toBe(9);
  });
  it('starts from an end when the selection is gone', () => {
    expect(step(rows, 7, 1)).toBe(2);
    expect(step(rows, null, -1)).toBe(9);
  });
  it('works on string ids', () => {
    const items = [{ id: 'a' }, { id: 'b' }];
    expect(stepId(items, 'a', 1, (x) => x.id)).toBe('b');
    expect(stepId(items, 'zzz', 1, (x) => x.id)).toBe('a');
  });
});

describe('mergeDelta', () => {
  it('appends main-thread rows and replaces changed ones in place', () => {
    const rows = [row(1), { ...row(2), status: 'pending' as const }];
    const out = mergeDelta(rows, { added: [row(3)], changed: [row(2)], last_seq: 3 });
    expect(out.map((r) => r.seq)).toEqual([1, 2, 3]);
    expect(out[1]!.status).toBe('ok');
  });

  it('inserts subagent rows after the end of their parent subtree', () => {
    const rows = [row(1), row(2), row(3, 1, 2), row(4, 1, 2), row(6)];
    const out = mergeDelta(rows, { added: [row(7, 1, 2), row(8)], changed: [], last_seq: 8 });
    expect(out.map((r) => r.seq)).toEqual([1, 2, 3, 4, 7, 6, 8]);
    expect(out[4]!.depth).toBe(1);
  });

  it('takes depth from the parent already on screen', () => {
    const rows = [row(1), row(2, 1, 1)];
    const out = mergeDelta(rows, { added: [row(3, 0, 2)], changed: [], last_seq: 3 });
    expect(out.find((r) => r.seq === 3)!.depth).toBe(2);
  });

  it('ignores rows it already has', () => {
    const out = mergeDelta([row(1)], { added: [row(1), row(2)], changed: [], last_seq: 2 });
    expect(out.map((r) => r.seq)).toEqual([1, 2]);
  });

  // Written by the Rust test `live_delta_fixture_is_current` from a real index.
  it('turns the timeline before a live update into the timeline after it', () => {
    const { before, delta, after } = fixture as unknown as {
      before: TimelineRow[];
      delta: TimelineDelta;
      after: TimelineRow[];
    };
    expect(delta.added.length).toBeGreaterThan(0);
    expect(delta.changed.length).toBeGreaterThan(0);
    const merged = mergeDelta(before, delta);
    expect(merged.map((r) => [r.seq, r.depth])).toEqual(after.map((r) => [r.seq, r.depth]));
    expect(merged).toEqual(after);
  });
});
