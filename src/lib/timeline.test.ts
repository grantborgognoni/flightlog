import { describe, expect, it } from 'vitest';
import type { FileEditView, TimelineRow } from './bindings.ts';
import { countShown, sameEdits, showRows } from './timeline.ts';

function row(seq: number, kind: TimelineRow['kind'], status: TimelineRow['status'] = 'ok'): TimelineRow {
  return {
    seq,
    depth: 0,
    parent_seq: null,
    kind,
    ts: null,
    duration_ms: null,
    label: kind,
    text: '',
    status,
    test: null,
    agent_id: null,
    diff_added: 0,
    diff_removed: 0,
  };
}

describe('showRows', () => {
  const rows = [row(1, 'prompt'), row(2, 'thinking'), row(3, 'tool'), row(4, 'tool', 'error'), row(5, 'agent')];

  it('applies the Show filter and the Thinking switch', () => {
    expect(showRows(rows, 'all', true).map((r) => r.seq)).toEqual([1, 2, 3, 4, 5]);
    expect(showRows(rows, 'all', false).map((r) => r.seq)).toEqual([1, 3, 4, 5]);
    expect(showRows(rows, 'tools', true).map((r) => r.seq)).toEqual([3, 4, 5]);
    expect(showRows(rows, 'errors', true).map((r) => r.seq)).toEqual([4]);
  });
});

describe('countShown', () => {
  it('counts only new rows that the current filter shows', () => {
    const rows = [row(1, 'prompt'), row(2, 'thinking'), row(3, 'tool'), row(4, 'assistant'), row(5, 'tool', 'error')];
    expect(countShown(rows, [2, 3, 4, 5], 'errors', true)).toBe(1);
    expect(countShown(rows, [2, 3, 4, 5], 'tools', true)).toBe(2);
    expect(countShown(rows, [2, 3, 4, 5], 'all', false)).toBe(3);
  });
});

describe('sameEdits', () => {
  const edit = (seq: number) => ({ seq }) as FileEditView;

  it('is true for the same edits, even as new objects', () => {
    expect(sameEdits([edit(1), edit(4)], [edit(1), edit(4)])).toBe(true);
    expect(sameEdits(null, null)).toBe(true);
  });

  it('is false when an edit is added, removed or replaced', () => {
    expect(sameEdits([edit(1)], [edit(1), edit(4)])).toBe(false);
    expect(sameEdits([edit(1), edit(4)], [edit(1)])).toBe(false);
    expect(sameEdits([edit(1), edit(4)], [edit(1), edit(5)])).toBe(false);
    expect(sameEdits(null, [])).toBe(false);
  });
});
