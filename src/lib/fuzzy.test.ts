import { describe, expect, it } from 'vitest';
import { matchScore } from './fuzzy.ts';

describe('matchScore', () => {
  it('matches word prefixes and contiguous runs, not scattered letters', () => {
    expect(matchScore('foot', 'Add footnote support to the parser')).not.toBeNull();
    expect(matchScore('foot', 'TestCompactionKeepsLatest fails about one run in ten')).toBeNull();
    expect(matchScore('note', 'Add footnote support')).not.toBeNull();
  });

  it('needs every word', () => {
    expect(matchScore('dark toggle', 'Add a dark mode toggle')).not.toBeNull();
    expect(matchScore('dark pager', 'Add a dark mode toggle')).toBeNull();
  });

  it('ranks word starts above runs inside words', () => {
    const start = matchScore('note', 'note taking')!;
    const inside = matchScore('note', 'footnote')!;
    expect(start).toBeGreaterThan(inside);
  });
});
