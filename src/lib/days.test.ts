import { describe, expect, it, vi } from 'vitest';

// US clocks went forward on 2026-03-08 and back on 2026-11-01. The zone is
// set before the modules load, because a date formatter keeps the zone it
// was made in.
vi.stubEnv('TZ', 'America/New_York');
const { addDays, dayKey, rangeStart, startOfDay } = await import('./days.ts');
const { when } = await import('./format.ts');

const local = (y: number, m: number, d: number, h = 0, min = 0) => new Date(y, m - 1, d, h, min).getTime();

describe('day boundaries', () => {
  it('runs in a zone with clock changes', () => {
    expect(new Date(2026, 2, 7).getTimezoneOffset()).toBe(300);
    expect(new Date(2026, 2, 9).getTimezoneOffset()).toBe(240);
  });

  it('finds local midnight', () => {
    expect(startOfDay(local(2026, 3, 8, 15, 30))).toBe(local(2026, 3, 8));
  });

  it('steps whole calendar days across a clock change', () => {
    expect(addDays(local(2026, 3, 9), -1)).toBe(local(2026, 3, 8));
    expect(addDays(local(2026, 3, 9), -2)).toBe(local(2026, 3, 7));
    expect(addDays(local(2026, 11, 2), -1)).toBe(local(2026, 11, 1));
    expect(dayKey(addDays(local(2026, 11, 2), -1))).toBe('2026-11-01');
  });

  it('starts a range of N days at local midnight N - 1 days ago', () => {
    const now = local(2026, 3, 10, 0, 30);
    expect(rangeStart(7, now)).toBe(local(2026, 3, 4));
    expect(rangeStart(1, now)).toBe(local(2026, 3, 10));
    expect(rangeStart(0, now)).toBe(null);
    // Counting back in 24-hour steps would land on the wrong day here.
    const after = local(2026, 11, 2, 0, 30);
    expect(rangeStart(2, after)).toBe(local(2026, 11, 1));
  });
});

describe('when', () => {
  it('calls the day before yesterday by its date, the day after clocks go forward', () => {
    const now = local(2026, 3, 9, 9);
    expect(when(local(2026, 3, 8, 0, 30), now)).toMatch(/^Yesterday/);
    // 23:30 on March 7 is within 24 hours of midnight on March 9, because March 8 was 23 hours long.
    expect(when(local(2026, 3, 7, 23, 30), now)).toMatch(/^Mar 7/);
  });
});
