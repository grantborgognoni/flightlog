import { describe, expect, it } from 'vitest';
import { isShownHere, mayShow, NONE_SHOWN, showHere } from './reveal.ts';

describe('mayShow', () => {
  it('hides text loaded with secrets shown once the switch turns off', () => {
    expect(mayShow(true, false)).toBe(false);
  });

  it('keeps masked text, and revealed text while the switch stays on', () => {
    expect(mayShow(false, false)).toBe(true);
    expect(mayShow(false, true)).toBe(true);
    expect(mayShow(true, true)).toBe(true);
  });
});

describe('shown here', () => {
  it('keeps the events shown one at a time for one version of the log', () => {
    let s = showHere(NONE_SHOWN, 5, 100);
    s = showHere(s, 7, 100);
    expect(isShownHere(s, 5, 100)).toBe(true);
    expect(isShownHere(s, 7, 100)).toBe(true);
    expect(isShownHere(s, 6, 100)).toBe(false);
  });

  it('forgets them when the log is rebuilt, because the same number can be another event', () => {
    const s = showHere(NONE_SHOWN, 5, undefined);
    expect(isShownHere(s, 5, 200)).toBe(false);
    const after = showHere(s, 9, 200);
    expect(isShownHere(after, 5, 200)).toBe(false);
    expect(isShownHere(after, 9, 200)).toBe(true);
  });
});
