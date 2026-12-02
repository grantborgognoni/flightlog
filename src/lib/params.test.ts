import { describe, expect, it } from 'vitest';
import { intParam, msParam, oneOf } from './params.ts';
import { shortDate } from './format.ts';

describe('oneOf', () => {
  const SORTS = ['started', 'title', 'cost'] as const;

  it('keeps a known value', () => {
    expect(oneOf('cost', SORTS, 'started')).toBe('cost');
  });

  it('falls back for an unknown, empty or missing value', () => {
    expect(oneOf('rm -rf', SORTS, 'started')).toBe('started');
    expect(oneOf('', SORTS, 'started')).toBe('started');
    expect(oneOf(null, SORTS, null)).toBe(null);
    expect(oneOf('toString', SORTS, null)).toBe(null);
  });
});

describe('msParam', () => {
  it('reads a time in milliseconds', () => {
    expect(msParam('1767225600000')).toBe(1767225600000);
  });

  it('gives null for anything that is not a usable time', () => {
    for (const v of [null, '', 'abc', 'NaN', 'Infinity', '1e400', '1.5x', '9e15']) {
      expect(msParam(v)).toBe(null);
    }
  });

  it('gives null for a fraction', () => {
    expect(msParam('1767225600000.5')).toBe(null);
  });

  it('never hands the date formatter a value it throws on', () => {
    for (const v of ['8.64e15', '-8.64e15', '0', '1767225600000', '1.5', '9e15', 'abc', ' 12 ']) {
      const ms = msParam(v);
      if (ms !== null) expect(() => shortDate(ms)).not.toThrow();
    }
  });
});

describe('intParam', () => {
  it('reads a whole number', () => {
    expect(intParam('0')).toBe(0);
    expect(intParam('42')).toBe(42);
  });

  it('gives null for anything that is not a whole number', () => {
    for (const v of [null, '', ' ', 'abc', '1.5', '-1', '1e3', '0x10', '12abc', 'Infinity', '99999999999999999999']) {
      expect(intParam(v)).toBe(null);
    }
  });
});
