// Calendar days in local time. Days are stepped with `setDate`, never in
// 24-hour steps, because days around a clock change are 23 or 25 hours long.

/** Local midnight at the start of the day that holds `ms`. */
export function startOfDay(ms: number): number {
  const d = new Date(ms);
  d.setHours(0, 0, 0, 0);
  return d.getTime();
}

/** The same local time `n` calendar days later, or earlier for a negative `n`. */
export function addDays(ms: number, n: number): number {
  const d = new Date(ms);
  d.setDate(d.getDate() + n);
  return d.getTime();
}

/** A day as `YYYY-MM-DD`, local time, matching `DayUsage.day`. */
export function dayKey(ms: number): string {
  const d = new Date(ms);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
}

/**
 * Where a range of the last `days` days starts: local midnight `days - 1`
 * days ago. The range holds today and the days before it. Null for all
 * time, which a `days` of 0 means.
 */
export function rangeStart(days: number, now = Date.now()): number | null {
  return days > 0 ? addDays(startOfDay(now), -(days - 1)) : null;
}
