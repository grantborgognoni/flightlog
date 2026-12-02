import { describe, expect, it } from 'vitest';
import { errorText, isMissingSession } from './errors.ts';

describe('errorText', () => {
  it('reads the message of a command error or an Error', () => {
    expect(errorText({ message: 'index is busy' })).toBe('index is busy');
    expect(errorText(new Error('boom'))).toBe('boom');
  });

  it('turns anything else into a string', () => {
    expect(errorText('plain')).toBe('plain');
    expect(errorText(null)).toBe('null');
    expect(errorText({ message: 42 })).toBe('[object Object]');
  });
});

describe('isMissingSession', () => {
  it('is true only for the error a deleted session gives', () => {
    expect(isMissingSession({ message: 'no session with id abc-123' })).toBe(true);
    expect(isMissingSession({ message: 'database error: locked' })).toBe(false);
    expect(isMissingSession(new Error('no session with id x'))).toBe(true);
    expect(isMissingSession(null)).toBe(false);
  });
});
