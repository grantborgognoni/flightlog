// Reading view state from URL query values, which anyone can edit.

/** `value` when it is one of `allowed`, otherwise `fallback`. */
export function oneOf<T extends string, F>(value: string | null, allowed: readonly T[], fallback: F): T | F {
  return (allowed as readonly string[]).includes(value ?? '') ? (value as T) : fallback;
}

/** Latest time a `Date` can hold, in Unix milliseconds. */
const MAX_DATE_MS = 8.64e15;

/** A time in whole Unix milliseconds, or null when the value isn't one a `Date` can hold. */
export function msParam(value: string | null): number | null {
  if (value === null || value.trim() === '') return null;
  const n = Number(value);
  return Number.isInteger(n) && Math.abs(n) <= MAX_DATE_MS ? n : null;
}

/** A whole number of zero or more, written in plain digits, or null. */
export function intParam(value: string | null): number | null {
  if (value === null || !/^\d+$/.test(value)) return null;
  const n = Number(value);
  return Number.isSafeInteger(n) ? n : null;
}

/** The keys of an exhaustive record. A list of allowed values built this way can't miss one. */
export function keysOf<T extends string>(record: Record<T, unknown>): T[] {
  return Object.keys(record) as T[];
}
