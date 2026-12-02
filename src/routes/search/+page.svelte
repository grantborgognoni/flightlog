<script lang="ts">
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import { onMount, tick, untrack } from 'svelte';
  import { commands, MARK_CLOSE, MARK_OPEN, type SearchHit } from '#lib/bindings.ts';
  import Icon from '#lib/components/Icon.svelte';
  import * as f from '#lib/format.ts';
  import { errorText } from '#lib/errors.ts';
  import { LatestFor, OpenWhenLoaded } from '#lib/feed.ts';
  import { isImeKey, useKeys } from '#lib/keyboard.svelte.ts';
  import { Listbox } from '#lib/listbox.svelte.ts';
  import { live } from '#lib/live.svelte.ts';
  import { setQuery } from '#lib/nav.svelte.ts';
  import { prefs } from '#lib/prefs.svelte.ts';
  import { mayShow } from '#lib/reveal.ts';
  import { isProse, rowIcon } from '#lib/rows.ts';

  /** The most sessions one search shows. */
  const LIMIT = 200;
  let query = $state(page.url.searchParams.get('q') ?? '');
  let hits = $state<SearchHit[] | null>(null);
  /** How many sessions match. More than `hits` holds when the limit cut the list short. */
  let sessionCount = $state(0);
  /** The request the hits answer, from `keyFor`. */
  let hitsFor = $state<string | null>(null);
  /** True when the hits were loaded with secrets shown. */
  let hitsRevealed = $state(false);
  /** The hits on screen. Hits with secrets shown go blank as soon as the switch turns off. */
  const shown = $derived(hits && !mayShow(hitsRevealed, prefs.reveal) ? [] : hits);
  /** The request that failed last. It must not read as still searching. */
  let failedFor = $state<string | null>(null);
  let error = $state<string | null>(null);
  /** The selected result, as "session:seq". It survives new results and Back. */
  let selectedKey = $state<string | null>(page.url.searchParams.get('hit'));
  const keyOf = (h: SearchHit) => `${h.session_id}:${h.seq}`;
  const selected = $derived.by(() => {
    const i = hits?.findIndex((h) => keyOf(h) === selectedKey) ?? -1;
    return i < 0 ? 0 : i;
  });
  const lb = new Listbox('search-results', () => shown?.length ?? 0, {
    index: {
      get: () => selected,
      set: (i) => {
        const h = shown?.[i];
        if (h) selectedKey = keyOf(h);
      },
    },
  });
  let field: HTMLInputElement | undefined = $state();
  let listEl: HTMLElement | undefined = $state();

  onMount(() => field?.focus());

  /** A search request: masked and revealed results for one query are different answers. */
  const keyFor = (q: string, reveal: boolean) => `${reveal ? 'shown' : 'masked'}:${q}`;
  const currentKey = $derived(keyFor(query.trim(), prefs.reveal));
  const pending = $derived(query.trim() !== '' && currentKey !== hitsFor && currentKey !== failedFor);
  const latest = new LatestFor(() => keyFor(query.trim(), prefs.reveal));
  /** Enter was pressed before the results for the query arrived. */
  const opener = new OpenWhenLoaded();

  function run(q: string, reveal: boolean) {
    const key = keyFor(q, reveal);
    const token = latest.next();
    commands
      .searchResults(q, LIMIT, reveal)
      .then(({ hits: h, sessions }) => {
        // A newer search, or a change of query or reveal switch, replaced this one.
        if (!latest.isCurrent(token)) return;
        hits = h;
        sessionCount = sessions;
        hitsFor = key;
        hitsRevealed = reveal;
        failedFor = null;
        error = null;
        if (!h.some((x) => keyOf(x) === selectedKey)) selectedKey = h[0] ? keyOf(h[0]) : null;
        if (opener.take(key, currentKey)) open(h[selected]);
        else tick().then(() => listEl?.querySelector(`[data-i="${selected}"]`)?.scrollIntoView({ block: 'nearest' }));
      })
      .catch((e) => {
        if (!latest.isCurrent(token)) return;
        error = errorText(e);
        failedFor = key;
        opener.cancel();
      });
  }

  $effect(() => {
    const q = query.trim();
    const reveal = prefs.reveal;
    setQuery({ q });
    if (!q) {
      hits = null;
      hitsFor = null;
      return;
    }
    const t = setTimeout(() => run(q, reveal), 140);
    return () => clearTimeout(t);
  });

  $effect(() => {
    setQuery({ hit: selectedKey });
  });

  // Live updates and deletes, at most once a second. The results on screen stay until the new ones arrive.
  let settledSeen = live.settled;
  $effect(() => {
    if (live.settled === settledSeen) return;
    settledSeen = live.settled;
    untrack(() => {
      const q = query.trim();
      if (q) run(q, prefs.reveal);
    });
  });

  /** Splits a snippet on the match markers. */
  function parts(snippet: string): { text: string; hit: boolean }[] {
    const out: { text: string; hit: boolean }[] = [];
    for (const seg of snippet.split(MARK_OPEN)) {
      const [hit = '', rest = ''] = seg.includes(MARK_CLOSE) ? seg.split(MARK_CLOSE) : ['', seg];
      if (hit) out.push({ text: hit, hit: true });
      if (rest) out.push({ text: rest, hit: false });
    }
    return out;
  }

  /** The count beside the field. It says so when the limit cut the list short. */
  function countText(shownCount: number, total: number): string {
    if (shownCount < total) return `Showing ${f.count(shownCount)} of ${f.count(total)} sessions. Refine your search.`;
    return `${f.count(shownCount)} ${shownCount === 1 ? 'session' : 'sessions'}`;
  }

  function open(h: SearchHit | undefined) {
    if (h) goto(`/session?id=${encodeURIComponent(h.session_id)}&seq=${h.seq}`);
  }

  function openSelected() {
    if (!query.trim()) return;
    // Enter while typing opens a result of the query on screen, once it arrives.
    if (pending) opener.arm(currentKey);
    else if (hitsFor === currentKey) open(hits?.[selected]);
  }

  async function move(delta: number) {
    lb.move(delta);
    await tick();
    listEl?.querySelector(`[data-i="${selected}"]`)?.scrollIntoView({ block: 'nearest' });
  }

  useKeys({
    id: 'search',
    name: 'Search',
    bindings: [
      { keys: ['j', 'down'], label: 'Next result', run: () => move(1) },
      { keys: ['k', 'up'], label: 'Previous result', run: () => move(-1) },
      { keys: ['enter', 'o'], label: 'Open result', run: openSelected },
      { keys: ['/'], label: 'Focus the search field', run: () => field?.focus() },
    ],
  });

  function onFieldKey(e: KeyboardEvent) {
    if (isImeKey(e)) return;
    if (e.key === 'ArrowDown') move(1);
    else if (e.key === 'ArrowUp') move(-1);
    else if (e.key === 'Enter') openSelected();
    else if (e.key === 'Escape') {
      if (query) query = '';
      else field?.blur();
    } else return;
    e.preventDefault();
    e.stopPropagation();
  }

  const examples = ['cargo test', 'FAILED', 'race', 'snapshot', '.env'];
</script>

<div class="page">
  <header class="page-head" data-tauri-drag-region>
    <h1>Search</h1>
    <span class="muted">Prompts, replies, tool calls, output and edits, across every session</span>
  </header>

  <div class="bar">
    <label class="big-field">
      <Icon name="search" size={16} />
      <input
        bind:this={field}
        bind:value={query}
        onkeydown={onFieldKey}
        placeholder="Search everything"
        aria-label="Search sessions"
        {...lb.field}
      />
      {#if pending && query.trim()}<span class="spin" aria-label="Searching"></span>{/if}
      {#if hits && hitsFor === currentKey}<span class="muted num small">{countText(hits.length, sessionCount)}</span>{/if}
    </label>
  </div>

  {#if error}
    <div class="error-banner"><Icon name="alert" size={14} />{error}</div>
  {/if}

  <div
    class="results"
    class:stale={shown !== null && hitsFor !== currentKey}
    bind:this={listEl}
    id={lb.id}
    role="listbox"
    tabindex="0"
    aria-label="Results"
    aria-activedescendant={lb.activeId}
  >
    {#if shown === null}
      <div class="empty-state">
        <div class="glyph"><Icon name="search" /></div>
        <h2>Search every session</h2>
        <p>Every word must match.</p>
        <div class="examples">
          {#each examples as ex (ex)}
            <button class="chip" tabindex="-1" onclick={() => (query = ex)}>{ex}</button>
          {/each}
        </div>
      </div>
    {:else if shown.length === 0 && hitsFor === currentKey}
      <div class="empty-state">
        <div class="glyph"><Icon name="search" /></div>
        <h2>No matches for “{query.trim()}”</h2>
        <p>Try fewer words.</p>
      </div>
    {:else}
      {#each shown as h, i (h.session_id)}
        <div class="hit" class:on={i === selected} data-i={i} {...lb.option(i)} onclick={() => open(h)}>
          <span class="ic"><Icon name={rowIcon(h)} size={14} /></span>
          <span class="body">
            <span class="top">
              <span class="title truncate">{h.title || 'Untitled session'}</span>
              <span class="kind">{h.label}</span>
              <span class="spacer"></span>
              <span class="where muted">{h.project}</span>
              <span class="muted num when">{f.when(h.ts, live.today)}</span>
            </span>
            <span class="snippet" class:code={!isProse(h.kind)}>
              {#each parts(h.snippet) as p, pi (pi)}{#if p.hit}<mark>{p.text}</mark>{:else}{p.text}{/if}{/each}
            </span>
            {#if h.more > 0}<span class="more">+{h.more} more {h.more === 1 ? 'match' : 'matches'} in this session</span>{/if}
          </span>
        </div>
      {/each}
    {/if}
  </div>
</div>

<style>
  .bar {
    padding: 0 var(--s4) var(--s3);
    flex: none;
  }

  .big-field {
    display: flex;
    align-items: center;
    gap: var(--s2);
    height: 40px;
    padding: 0 var(--s3);
    border: 1px solid var(--border-strong);
    border-radius: var(--r-lg);
    background: var(--panel);
    box-shadow: var(--shadow-sm);
    color: var(--muted);
  }

  .big-field:focus-within {
    border-color: var(--accent);
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }

  .big-field input {
    flex: 1;
    border: 0;
    outline: none;
    background: transparent;
    font-size: var(--fs-md);
    color: var(--text);
    user-select: text;
  }

  .spin {
    width: 13px;
    height: 13px;
    border: 1.5px solid var(--muted);
    border-right-color: transparent;
    border-radius: 50%;
    animation: spin 0.7s linear infinite;
  }

  .small {
    font-size: var(--fs-sm);
    white-space: nowrap;
  }

  .results {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 0 var(--s3) var(--s6);
    display: flex;
    flex-direction: column;
    transition: opacity var(--dur) var(--ease);
  }

  .results.stale {
    opacity: 0.6;
  }

  .results:focus-visible {
    outline-offset: -2px;
  }

  .hit {
    display: flex;
    gap: var(--s3);
    padding: var(--s2) var(--s3);
    border-radius: var(--r);
    cursor: pointer;
    transition: background var(--dur-fast) var(--ease);
  }

  .hit.on {
    background: var(--hover);
  }

  .hit:active {
    background: var(--active);
  }

  .ic {
    display: grid;
    color: var(--muted);
    flex: none;
    padding-top: 2px;
  }

  .body {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    flex: 1;
  }

  .top {
    display: flex;
    align-items: center;
    gap: var(--s2);
    min-width: 0;
  }

  .title {
    font-weight: var(--fw-medium);
  }

  .kind {
    font-size: var(--fs-xs);
    color: var(--muted);
    white-space: nowrap;
  }

  .where,
  .when {
    font-size: var(--fs-sm);
    white-space: nowrap;
  }

  .when {
    width: 130px;
    text-align: right;
  }

  .snippet {
    color: var(--text-2);
    font-size: var(--fs-sm);
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    overflow-wrap: anywhere;
  }

  .snippet.code {
    font-size: var(--fs-xs);
  }

  .more {
    font-size: var(--fs-xs);
    color: var(--muted);
  }

  .examples {
    display: flex;
    gap: var(--s1);
    flex-wrap: wrap;
    justify-content: center;
    margin-top: var(--s2);
  }

  .chip {
    height: 26px;
    padding: 0 var(--s3);
    border-radius: 13px;
    border: 1px solid var(--border-strong);
    background: var(--panel);
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
    cursor: pointer;
    color: var(--text-2);
  }

  .chip:hover {
    background: var(--hover);
    color: var(--text);
  }

  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
