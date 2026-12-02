import { describe, expect, it } from 'vitest';
import { ScrollSpy } from './scrollspy.ts';

const order = [10, 20, 30, 40];

describe('ScrollSpy', () => {
  it('selects the first edit in the band as the user scrolls', () => {
    const spy = new ScrollSpy();
    expect(spy.update([{ seq: 10, inBand: true }], order, 10)).toBe(null);
    expect(
      spy.update(
        [
          { seq: 10, inBand: false },
          { seq: 20, inBand: true },
        ],
        order,
        10,
      ),
    ).toBe(20);
  });

  it('leaves the selection alone while a jump scrolls to its edit', () => {
    const spy = new ScrollSpy();
    spy.update([{ seq: 10, inBand: true }], order, 10);
    // Shift+G picks the last edit, which is too short to reach the band. An earlier one stays in it.
    spy.pin(40);
    expect(
      spy.update(
        [
          { seq: 10, inBand: false },
          { seq: 30, inBand: true },
        ],
        order,
        40,
      ),
    ).toBe(null);
  });

  it('follows the scroll again once the user scrolls by hand', () => {
    const spy = new ScrollSpy();
    spy.pin(40);
    expect(spy.update([{ seq: 30, inBand: true }], order, 40)).toBe(null);
    spy.release();
    expect(
      spy.update(
        [
          { seq: 30, inBand: false },
          { seq: 20, inBand: true },
        ],
        order,
        40,
      ),
    ).toBe(20);
  });
});

describe('ScrollSpy scroll events', () => {
  it('keeps a jump pinned through its own scroll, and releases on a scroll the user makes', () => {
    const spy = new ScrollSpy();
    spy.pin(40);
    // The jump's own scroll, such as `scrollIntoView`, fires a scroll event.
    spy.scrolled();
    expect(spy.update([{ seq: 30, inBand: true }], order, 40)).toBe(null);
    spy.jumpDone();
    // Dragging the scrollbar fires only scroll events.
    spy.scrolled();
    expect(spy.update([{ seq: 30, inBand: true }], order, 40)).toBe(30);
  });
});
