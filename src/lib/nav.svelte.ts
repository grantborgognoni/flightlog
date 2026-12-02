// Where the user came from, how to go back, and view state kept in the URL.

import { goto, replaceState } from '$app/navigation';
import { page } from '$app/state';

class Nav {
  /** Paths of the screens behind the current one, for Back. */
  stack = $state<string[]>([]);
  /** Scroll positions by `scrollKey`, restored on return. */
  scroll: Record<string, number> = {};
}

export const nav = new Nav();

let replacing = false;
/** The history entries this window has seen, as paths, and which one is current. */
let entries: string[] = [];
let at = -1;

/** Makes the next navigation replace the current history entry, as `goto` with `replaceState` does. */
export function replaceNext() {
  replacing = true;
}

const pathOf = (url: URL) => url.pathname + url.search;

/**
 * Records a navigation. Call from the layout's afterNavigate. `delta` is the
 * number of steps a Back or Forward moved: negative for Back.
 */
export function recordNavigation(type: string, from: URL | null, to: URL | null, delta?: number) {
  const target = to ? pathOf(to) : null;
  // The entry being left may have view state written to its URL since it opened.
  if (from && at >= 0) entries[at] = pathOf(from);
  if (type === 'enter') {
    replacing = false;
    entries = target ? [target] : [];
    at = entries.length - 1;
  } else if (type === 'popstate') {
    at = Math.min(entries.length, Math.max(0, at + (delta || -1)));
    if (target) entries[at] = target;
  } else if (replacing) {
    replacing = false;
    if (target) entries[Math.max(0, at)] = target;
    at = Math.max(0, at);
  } else if (type === 'link' || type === 'goto' || type === 'form') {
    entries = entries.slice(0, at + 1);
    if (target) entries.push(target);
    at = entries.length - 1;
  }
  nav.stack = entries.slice(0, Math.max(0, at));
}

/** Goes back in history when there is somewhere to go, otherwise home. */
export function back() {
  if (nav.stack.length > 0) history.back();
  else goto('/');
}

/** The screen a path belongs to, for breadcrumbs. */
export function screenName(path: string | undefined): string {
  if (!path) return 'Sessions';
  if (path.startsWith('/search')) return 'Search';
  if (path.startsWith('/usage')) return 'Usage';
  return 'Sessions';
}

/** Query keys that move with the selection. They don't split one view's scroll memory. */
const SELECTION_KEYS = ['sel', 'seq', 'hit'];

/** The key a view's scroll position is kept under: its URL, minus the selection. */
export function scrollKey(url: Pick<URL, 'pathname' | 'search'> = page.url): string {
  const params = new URLSearchParams(url.search);
  for (const k of SELECTION_KEYS) params.delete(k);
  params.sort();
  return `${url.pathname}?${params}`;
}

let pending: Record<string, string | null> = {};
/** The path the pending writes belong to. */
let pendingPath: string | null = null;
let timer: ReturnType<typeof setTimeout> | null = null;

/**
 * Writes view state into the query string without a navigation. Back,
 * reloads and links keep it. Writes are batched because WebKit limits how
 * often `history.replaceState` may run and throws past the limit, and
 * selection changes on every key press. A write belongs to the path it was
 * made on: if the route changes before it lands, it is dropped.
 */
export function setQuery(updates: Record<string, string | number | null | undefined>) {
  const path = location.pathname;
  if (pendingPath !== null && pendingPath !== path) discardQuery();
  pendingPath = path;
  for (const [k, v] of Object.entries(updates)) {
    pending[k] = v === undefined || v === null || v === '' ? null : String(v);
  }
  timer ??= setTimeout(flushQuery, 120);
}

/** Writes pending query updates now. The layout calls it before a navigation. */
export function flushQuery() {
  const path = pendingPath;
  const updates = pending;
  discardQuery();
  if (path === null || location.pathname !== path) return;
  const url = new URL(location.href);
  for (const [k, v] of Object.entries(updates)) {
    if (v === null) url.searchParams.delete(k);
    else url.searchParams.set(k, v);
  }
  if (url.href !== location.href) replaceState(url, page.state);
}

/** Drops pending query updates, for a Back or Forward that already left their page. */
export function discardQuery() {
  if (timer) clearTimeout(timer);
  timer = null;
  pending = {};
  pendingPath = null;
}
