// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const replaceState = vi.fn((url: URL) => history.replaceState(null, '', url));
vi.mock('$app/navigation', () => ({ goto: vi.fn(), replaceState: (url: URL) => replaceState(url) }));
vi.mock('$app/state', () => ({ page: { state: {}, url: new URL('http://localhost/') } }));

const { discardQuery, flushQuery, nav, recordNavigation, replaceNext, scrollKey, setQuery } = await import(
  './nav.svelte.ts'
);

describe('setQuery', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    history.replaceState(null, '', '/');
    replaceState.mockClear();
  });
  afterEach(() => {
    discardQuery();
    vi.useRealTimers();
  });

  it('batches writes onto the current URL', () => {
    setQuery({ q: 'ttl', sel: 'a' });
    setQuery({ sel: 'b' });
    expect(replaceState).not.toHaveBeenCalled();
    vi.advanceTimersByTime(200);
    expect(replaceState).toHaveBeenCalledOnce();
    expect(location.search).toBe('?q=ttl&sel=b');
  });

  it('drops a write when the route changes before it lands', () => {
    setQuery({ q: 'ttl', sel: 'a' });
    // The user opens a session before the batch is written.
    history.pushState(null, '', '/session?id=s1');
    vi.advanceTimersByTime(200);
    expect(replaceState).not.toHaveBeenCalled();
    expect(location.search).toBe('?id=s1');
  });

  it('starts a new batch for the new route instead of mixing keys', () => {
    setQuery({ q: 'ttl' });
    history.pushState(null, '', '/session?id=s1');
    setQuery({ seq: 12 });
    vi.advanceTimersByTime(200);
    expect(location.pathname).toBe('/session');
    expect(location.search).toBe('?id=s1&seq=12');
  });

  it('writes pending state before a navigation leaves the page', () => {
    setQuery({ sel: 'b' });
    flushQuery();
    expect(location.search).toBe('?sel=b');
  });
});

describe('scrollKey', () => {
  it('ignores the selection but not the filters', () => {
    const a = scrollKey(new URL('http://localhost/?project=x&sel=1'));
    const b = scrollKey(new URL('http://localhost/?sel=2&project=x'));
    const c = scrollKey(new URL('http://localhost/?project=y&sel=1'));
    expect(a).toBe(b);
    expect(a).not.toBe(c);
  });
});

describe('recordNavigation', () => {
  const u = (path: string) => new URL(`http://localhost${path}`);
  /** Records a navigation from one path to another. */
  const go = (type: string, from: string | null, to: string, delta?: number) =>
    recordNavigation(type, from ? u(from) : null, u(to), delta);

  beforeEach(() => go('enter', null, '/'));

  it('keeps the screens behind the current one', () => {
    go('link', '/', '/search?q=x');
    go('goto', '/search?q=x', '/session?id=a');
    expect(nav.stack).toEqual(['/', '/search?q=x']);
  });

  it('goes back one screen on Back and forward again on Forward', () => {
    go('link', '/', '/search');
    go('goto', '/search', '/session?id=a');
    go('popstate', '/session?id=a', '/search', -1);
    expect(nav.stack).toEqual(['/']);
    go('popstate', '/search', '/session?id=a', 1);
    expect(nav.stack).toEqual(['/', '/search']);
  });

  it('follows a jump of several steps', () => {
    go('link', '/', '/search');
    go('goto', '/search', '/usage');
    go('goto', '/usage', '/session?id=a');
    go('popstate', '/session?id=a', '/', -3);
    expect(nav.stack).toEqual([]);
    go('popstate', '/', '/usage', 2);
    expect(nav.stack).toEqual(['/', '/search']);
  });

  it('drops the forward screens when a new screen opens after Back', () => {
    go('link', '/', '/search');
    go('goto', '/search', '/session?id=a');
    go('popstate', '/session?id=a', '/search', -1);
    go('goto', '/search', '/usage');
    expect(nav.stack).toEqual(['/', '/search']);
  });

  it('does not push a navigation that replaces the current entry', () => {
    replaceNext();
    go('goto', '/', '/usage');
    expect(nav.stack).toEqual([]);
    go('link', '/usage', '/search');
    expect(nav.stack).toEqual(['/usage']);
  });

  it('keeps view state written to the URL of the screen it leaves', () => {
    go('link', '/', '/search');
    go('goto', '/search?q=ttl', '/session?id=a');
    expect(nav.stack).toEqual(['/', '/search?q=ttl']);
  });
});
