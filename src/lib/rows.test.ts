import { describe, expect, it } from 'vitest';
import { rowBadge } from './rows.ts';

describe('rowBadge', () => {
  it('names test results first, then errors, running and interrupted rows', () => {
    expect(rowBadge({ kind: 'tool', status: 'error', test: 'fail' })).toEqual({ tone: 'err', text: 'Tests failed' });
    expect(rowBadge({ kind: 'tool', status: 'ok', test: 'pass' })).toEqual({ tone: 'ok', text: 'Tests passed' });
    expect(rowBadge({ kind: 'tool', status: 'error', test: null })).toEqual({ tone: 'err', text: 'Failed' });
    expect(rowBadge({ kind: 'notice', status: 'error', test: null })).toEqual({ tone: 'err', text: 'Error' });
    expect(rowBadge({ kind: 'tool', status: 'pending', test: null })).toEqual({ tone: 'live', text: 'Running' });
    expect(rowBadge({ kind: 'notice', status: 'interrupted', test: null })).toEqual({ tone: 'warn', text: 'Interrupted' });
    expect(rowBadge({ kind: 'tool', status: 'ok', test: null })).toBe(null);
  });
});
