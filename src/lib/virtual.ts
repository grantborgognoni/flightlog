// Which rows a fixed-row-height virtual list puts in the DOM.

export interface Viewport {
  count: number;
  rowHeight: number;
  scrollTop: number;
  height: number;
  overscan: number;
  /** The index of the active row, or -1. */
  active: number;
}

/**
 * The rows in view plus the overscan, in order. The active row is always
 * included: `aria-activedescendant` must never name a row that isn't there.
 */
export function renderedIndexes(v: Viewport): number[] {
  const start = Math.max(0, Math.floor(v.scrollTop / v.rowHeight) - v.overscan);
  const end = Math.min(v.count, Math.ceil((v.scrollTop + v.height) / v.rowHeight) + v.overscan);
  const out: number[] = [];
  for (let i = start; i < end; i++) out.push(i);
  if (v.active >= 0 && v.active < v.count && (v.active < start || v.active >= end)) {
    if (v.active < start) out.unshift(v.active);
    else out.push(v.active);
  }
  return out;
}
