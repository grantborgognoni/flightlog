import { describe, expect, it } from 'vitest';
import { renderedIndexes } from './virtual.ts';

describe('renderedIndexes', () => {
  const view = { count: 1000, rowHeight: 30, scrollTop: 3000, height: 300, overscan: 2 };

  it('renders the rows in view plus the overscan', () => {
    expect(renderedIndexes({ ...view, active: 105 })).toEqual([98, 99, 100, 101, 102, 103, 104, 105, 106, 107, 108, 109, 110, 111]);
  });

  it('keeps the active row rendered when it scrolls out of view', () => {
    const below = renderedIndexes({ ...view, active: 500 });
    expect(below.at(-1)).toBe(500);
    expect(below).toHaveLength(15);
    expect(renderedIndexes({ ...view, active: 3 })[0]).toBe(3);
  });

  it('ignores an active row that is not in the list', () => {
    expect(renderedIndexes({ ...view, active: -1 })).toHaveLength(14);
    expect(renderedIndexes({ ...view, count: 0, active: -1 })).toEqual([]);
  });
});
