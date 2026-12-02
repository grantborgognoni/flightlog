<script lang="ts">
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import { untrack } from 'svelte';
  import {
    commands,
    type Outcome,
    type RootStatus,
    type SessionFacets,
    type SessionSort,
    type SessionSummary,
    type SourceKind,
  } from '#lib/bindings.ts';
  import FilterMenu from '#lib/components/FilterMenu.svelte';
  import Icon from '#lib/components/Icon.svelte';
  import VirtualList from '#lib/components/VirtualList.svelte';
  import * as f from '#lib/format.ts';
  import { errorText } from '#lib/errors.ts';
  import { isImeKey, useKeys } from '#lib/keyboard.svelte.ts';
  import { live } from '#lib/live.svelte.ts';
  import { nav, scrollKey, setQuery } from '#lib/nav.svelte.ts';
  import { prefs } from '#lib/prefs.svelte.ts';
  import { stepId } from '#lib/selection.ts';
  import { Latest, OpenWhenLoaded } from '#lib/feed.ts';
  import { fromProjectParam, projectParam } from '#lib/format.ts';
  import { keysOf, msParam, oneOf } from '#lib/params.ts';
  import { OUTCOME_TEXT, outcomeBadge, type Badge } from '#lib/rows.ts';
  import { tip } from '#lib/tooltip.svelte.ts';

  const SOURCES = keysOf<SourceKind>({ claude_code: true, codex: true });
  const SORTS = keysOf<SessionSort>({
    started: true,
    title: true,
    duration: true,
    model: true,
    tokens: true,
    cost: true,
    files: true,
    tests: true,
    outcome: true,
  });

  const q = page.url.searchParams;
  const mountKey = scrollKey();
  let text = $state(q.get('q') ?? '');
  let project = $state<string | null>(q.get('project'));
  let source = $state<SourceKind | null>(oneOf(q.get('agent'), SOURCES, null));
  let outcome = $state<Outcome | null>(oneOf(q.get('outcome'), keysOf(OUTCOME_TEXT), null));
  let model = $state<string | null>(q.get('model'));
  let day = $state<string | null>(q.get('day'));
  let since = $state<number | null>(msParam(q.get('since')));
  let sort = $state<SessionSort>(oneOf(q.get('sort'), SORTS, 'started'));
  let descending = $state(q.get('dir') !== 'asc');
  let selectedId = $state<string | null>(q.get('sel'));

  let sessions = $state<SessionSummary[] | null>(null);
  let facets = $state<SessionFacets | null>(null);
  let sources = $state<RootStatus[] | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);
  let list: VirtualList<SessionSummary> | undefined = $state();
  let field: HTMLInputElement | undefined = $state();

  const filtered = $derived(
    text !== '' ||
      project !== null ||
      source !== null ||
      outcome !== null ||
      model !== null ||
      day !== null ||
      since !== null,
  );
  const filterKey = $derived(JSON.stringify([text, project, source, outcome, model, day, since, sort, descending]));

  /** The filter the rows on screen belong to. */
  let shownKey = $state<string | null>(null);
  const pending = $derived(shownKey !== filterKey);
  /** Enter was pressed in the filter before its results arrived. */
  const opener = new OpenWhenLoaded();
  const latest = new Latest();

  async function load() {
    // Captured now. Typing during the load can't change what this response is for.
    const key = filterKey;
    const token = latest.next();
    busy = true;
    try {
      const filter = {
        text: text || null,
        project: fromProjectParam(project),
        source,
        outcome,
        model,
        day,
        since,
        until: null,
        sort,
        descending,
        limit: 5000,
      };
      const [s, fc] = await Promise.all([commands.listSessions(filter, prefs.reveal), commands.sessionFacets()]);
      // A newer request replaced this one.
      if (!latest.isLatest(token)) return;
      const filterChanged = shownKey !== null && shownKey !== key;
      shownKey = key;
      sessions = s;
      facets = fc;
      error = null;
      if (s.length === 0 && !filtered) sources = await commands.sources();
      // A new filter starts at the top. A live update keeps the selection.
      if (filterChanged || !s.some((x) => x.id === selectedId)) {
        selectedId = s[0]?.id ?? null;
        if (filterChanged) list?.scrollToTop();
      }
      if (opener.take(key, filterKey)) open(s.find((x) => x.id === selectedId));
    } catch (e) {
      if (!latest.isLatest(token)) return;
      error = errorText(e);
      opener.cancel();
    } finally {
      if (latest.isLatest(token)) busy = false;
    }
  }

  // Reload when a filter or the reveal switch changes.
  $effect(() => {
    void filterKey;
    void prefs.reveal;
    const t = setTimeout(load, text ? 140 : 0);
    return () => clearTimeout(t);
  });

  // Live updates, at most once a second.
  let settledSeen = live.settled;
  $effect(() => {
    if (live.settled === settledSeen) return;
    settledSeen = live.settled;
    untrack(load);
  });

  $effect(() => {
    setQuery({
      q: text,
      project,
      agent: source,
      outcome,
      model,
      day,
      since,
      sort: sort === 'started' ? null : sort,
      dir: descending ? null : 'asc',
      sel: selectedId,
    });
  });

  const selectedIndex = $derived(sessions ? sessions.findIndex((s) => s.id === selectedId) : -1);

  function select(id: string | null) {
    selectedId = id;
    const i = sessions?.findIndex((s) => s.id === id) ?? -1;
    list?.scrollToIndex(i);
  }

  function move(delta: number) {
    if (sessions) select(stepId(sessions, selectedId, delta, (s) => s.id));
  }

  function open(s: SessionSummary | undefined) {
    if (s) goto(`/session?id=${encodeURIComponent(s.id)}`);
  }

  function clearFilters() {
    text = '';
    project = null;
    source = null;
    outcome = null;
    model = null;
    day = null;
    since = null;
  }

  function sortBy(key: SessionSort) {
    if (sort === key) descending = !descending;
    else {
      sort = key;
      descending = key !== 'title' && key !== 'model' && key !== 'outcome';
    }
  }

  useKeys({
    id: 'sessions',
    name: 'Sessions',
    bindings: [
      { keys: ['j', 'down'], label: 'Next session', run: () => move(1) },
      { keys: ['k', 'up'], label: 'Previous session', run: () => move(-1) },
      { keys: ['enter', 'o'], label: 'Open session', run: () => open(sessions?.[selectedIndex]) },
      { keys: ['g g'], label: 'First session', run: () => select(sessions?.[0]?.id ?? null) },
      { keys: ['shift+g'], label: 'Last session', run: () => select(sessions?.at(-1)?.id ?? null) },
      { keys: ['/'], label: 'Filter sessions', run: () => field?.focus() },
      { keys: ['x'], label: 'Clear filters', palette: true, when: () => filtered, run: clearFilters },
    ],
  });

  function onFieldKey(e: KeyboardEvent) {
    if (isImeKey(e)) return;
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      move(1);
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      move(-1);
    } else if (e.key === 'Enter') {
      e.preventDefault();
      // Results for what was just typed may still be on their way.
      if (pending) opener.arm(filterKey);
      else open(sessions?.[selectedIndex]);
    } else if (e.key === 'Escape') {
      e.preventDefault();
      if (text) text = '';
      else field?.blur();
    } else {
      return;
    }
    e.stopPropagation();
  }

  // The mouse selects only when it really moves, not when rows scroll under it.
  function onRowPointer(e: MouseEvent, id: string) {
    if (e.movementX !== 0 || e.movementY !== 0) selectedId = id;
  }

  const totals = $derived.by(() => {
    const s = sessions ?? [];
    return {
      tokens: s.reduce((a, x) => a + f.sessionTokens(x), 0),
      cost: s.reduce((a, x) => a + (x.cost_usd ?? 0), 0),
    };
  });

  const columns: { key: SessionSort; label: string; align?: 'r'; tip?: string }[] = [
    { key: 'title', label: 'Session' },
    { key: 'started', label: 'Started' },
    { key: 'duration', label: 'Duration', align: 'r' },
    { key: 'model', label: 'Model' },
    { key: 'tokens', label: 'Tokens', align: 'r', tip: 'Input, output and cache tokens' },
    { key: 'cost', label: 'Cost', align: 'r', tip: 'Estimated from the price table' },
    { key: 'files', label: 'Files', align: 'r' },
    { key: 'tests', label: 'Tests', align: 'r', tip: 'Test runs that passed, of all test runs' },
  ];

  /** A session's ending for the meta line, when it is live, errored or interrupted. */
  function ending(s: SessionSummary): Badge | null {
    const badge = outcomeBadge(s.outcome, live.isLive(s.id), s.outcome_detail);
    return badge.tone ? badge : null;
  }

  const opts = <T extends string>(pairs: [T, number][] | undefined, label: (v: T) => string = (v) => v) =>
    (pairs ?? []).map(([v, n]) => ({ value: v, label: label(v), count: n }));

  function saveScroll(top: number) {
    nav.scroll[scrollKey()] = top;
  }
</script>

<div class="page">
  <header class="page-head" data-tauri-drag-region>
    <h1>Sessions</h1>
    {#if sessions}<span class="muted num">{f.count(sessions.length)}</span>{/if}
    <span class="spacer" data-tauri-drag-region></span>
    {#if sessions && sessions.length > 0}
      <span class="summary num">
        <span>{f.tokens(totals.tokens)} tokens</span>
        <span class="sep">·</span>
        <span use:tip={{ text: 'Estimated from the price table' }}>{f.cost(totals.cost)} estimated</span>
      </span>
    {/if}
  </header>

  <div class="toolbar">
    <label class="search-field grow">
      <Icon name="search" size={14} />
      <input
        class="input"
        placeholder="Filter by title, prompt, project or model"
        bind:value={text}
        bind:this={field}
        onkeydown={onFieldKey}
        spellcheck="false"
        aria-label="Filter sessions"
      />
      <span class="field-end">{#if !text}<kbd>/</kbd>{/if}</span>
    </label>
    <FilterMenu
      label="Project"
      icon="folder"
      options={(facets?.projects ?? []).map(([v, n]) => ({ value: projectParam(v), label: v || 'No project', count: n }))}
      value={project}
      onchange={(v) => (project = v)}
    />
    <FilterMenu
      label="Agent"
      icon="terminal"
      options={opts(facets?.sources, f.agentName)}
      value={source}
      onchange={(v) => (source = v as SourceKind | null)}
    />
    <FilterMenu label="Model" icon="assistant" options={opts(facets?.models, f.modelName)} value={model} onchange={(v) => (model = v)} />
    <FilterMenu
      label="Outcome"
      icon="check"
      options={opts(facets?.outcomes, (v) => OUTCOME_TEXT[v])}
      value={outcome}
      onchange={(v) => (outcome = v as Outcome | null)}
    />
    {#if day}
      <button class="btn sm day" onclick={() => (day = null)} aria-label="Clear day filter">
        <Icon name="clock" size={12} />{day}<Icon name="x" size={11} stroke={2} />
      </button>
    {/if}
    {#if since !== null}
      <button class="btn sm day" onclick={() => (since = null)} aria-label="Clear date range filter">
        <Icon name="clock" size={12} />Since {f.shortDate(since)}<Icon name="x" size={11} stroke={2} />
      </button>
    {/if}
    {#if filtered}
      <button class="btn ghost sm" onclick={clearFilters} use:tip={{ text: 'Clear all filters', keys: 'x' }}>Clear</button>
    {/if}
  </div>

  {#if error}
    <div class="error-banner"><Icon name="alert" size={14} />Couldn't load sessions: {error}</div>
  {/if}

  <div class="table" class:busy={busy && sessions !== null}>
    {#if busy && sessions !== null}<div class="busy-line"></div>{/if}
    {#if !(sessions?.length === 0 && !filtered)}
      <div class="thead" role="table" aria-label="Sort sessions">
        <div class="thr" role="row">
          {#each columns as c (c.key)}
            <div role="columnheader" class="thc" aria-sort={sort === c.key ? (descending ? 'descending' : 'ascending') : 'none'}>
              <button
                class="th"
                class:r={c.align === 'r'}
                class:on={sort === c.key}
                onclick={() => sortBy(c.key)}
                use:tip={{ text: c.tip ?? `Sort by ${c.label.toLowerCase()}`, placement: 'top' }}
              >
                <span class="lbl">
                  {c.label}
                  {#if sort === c.key}<span class="caret" aria-hidden="true">{descending ? '↓' : '↑'}</span>{/if}
                </span>
              </button>
            </div>
          {/each}
        </div>
      </div>
    {/if}

    <div class="tbody">
      {#if sessions === null}
        {#each Array(10) as _, i (i)}
          <div class="row sk">
            <div class="cell-main">
              <span class="skeleton" style:width="{55 + ((i * 17) % 35)}%"></span>
              <span class="skeleton sm" style:width="30%"></span>
            </div>
            {#each Array(7) as __, j (j)}<span class="skeleton cellsk"></span>{/each}
          </div>
        {/each}
      {:else if sessions.length === 0}
        {#if filtered}
          <div class="empty-state">
            <div class="glyph"><Icon name="search" /></div>
            <h2>No sessions match</h2>
            <p>Try fewer words, or clear the filters.</p>
            <button class="btn" onclick={clearFilters}>Clear filters</button>
          </div>
        {:else if live.indexing}
          <div class="empty-state">
            <div class="glyph"><Icon name="sessions" /></div>
            <h2>Reading your session logs</h2>
            <p>Sessions appear here as they are indexed.</p>
          </div>
        {:else}
          {@const unreadable = (sources ?? []).filter((s) => s.status.state === 'unreadable')}
          <div class="empty-state" class:error={unreadable.length > 0}>
            <div class="glyph"><Icon name={unreadable.length ? 'alert' : 'sessions'} /></div>
            {#if unreadable.length}
              <h2>Can't read your session logs</h2>
              {#each unreadable as s (s.source)}
                <p>Can't read <code>{s.path}</code>: {s.status.state === 'unreadable' ? s.status.error : ''}</p>
              {/each}
            {:else}
              <h2>No sessions yet</h2>
              <p>Run Claude Code or Codex, and its sessions appear here as they are written.</p>
            {/if}
            <ul class="sources">
              {#each sources ?? [] as s (s.source)}
                <li>
                  <span>{f.agentName(s.source)}</span>
                  <code class="truncate">{s.path ?? 'not set'}</code>
                  <span class="muted">
                    {#if s.status.state === 'found'}{s.status.files} files
                    {:else if s.status.state === 'missing'}not found
                    {:else}unreadable{/if}
                  </span>
                </li>
              {/each}
            </ul>
          </div>
        {/if}
      {:else}
        <VirtualList
          items={sessions}
          rowHeight={48}
          key={(s) => s.id}
          activeKey={selectedId}
          bind:this={list}
          label="Sessions"
          idPrefix="session"
          initialScroll={nav.scroll[mountKey] ?? 0}
          onscroll={saveScroll}
        >
          {#snippet row(s)}
            {@const tests = s.test_pass + s.test_fail}
            {@const end = ending(s)}
            <div
              class="row"
              class:selected={s.id === selectedId}
              onclick={() => {
                selectedId = s.id;
                open(s);
              }}
              onmousemove={(e) => onRowPointer(e, s.id)}
              role="presentation"
            >
              <div class="cell-main">
                <span class="title truncate" title={s.title}>{s.title}</span>
                <span class="sub truncate">
                  <span>{s.project || 'No project'}</span>
                  {#if s.git_branch}<span class="sep">·</span><span class="mono br">{s.git_branch}</span>{/if}
                  {#if s.subagents > 0}<span class="sep">·</span>{s.subagents} subagent{s.subagents === 1 ? '' : 's'}{/if}
                  {#if end}
                    <span class="sep">·</span>
                    <span class="status {end.tone}" use:tip={{ text: end.why }}>
                      <span class="dot" class:pulse={end.tone === 'live'}></span>{end.text}
                    </span>
                  {/if}
                </span>
              </div>
              <span class="cell muted truncate" title={f.fullTime(s.started_at)}>{f.when(s.started_at, live.today)}</span>
              <span class="cell r num muted">{s.started_at && s.ended_at ? f.duration(s.ended_at - s.started_at) : ''}</span>
              <span class="cell model truncate" title="{s.model ?? ''} · {f.agentName(s.source)} {s.format_version ?? ''}">
                <Icon name={s.source === 'codex' ? 'terminal' : 'assistant'} size={12} />
                {f.modelName(s.model)}
              </span>
              <span class="cell r num">{f.tokens(f.sessionTokens(s))}</span>
              <span class="cell r num">{f.cost(s.cost_usd)}</span>
              <span class="cell r num muted">{s.files_touched || ''}</span>
              <span
                class="cell r num tests"
                title={tests > 0 ? `${s.test_pass} of ${tests} test runs passed` : undefined}
              >
                {#if tests > 0}
                  {s.test_pass}/{tests}{#if s.test_fail > 0}<span class="fail">{s.test_fail}✕</span>{/if}
                {/if}
              </span>
            </div>
          {/snippet}
        </VirtualList>
      {/if}
    </div>
  </div>

  <footer class="hints" class:gone={sessions?.length === 0 && !filtered}>
    <span><kbd>j</kbd><kbd>k</kbd> move</span>
    <span><kbd>↵</kbd> open</span>
    <span><kbd>/</kbd> filter</span>
    <span><kbd>?</kbd> all shortcuts</span>
  </footer>
</div>

<style>
  .summary {
    display: flex;
    gap: var(--s1);
    color: var(--text-2);
    font-size: var(--fs-sm);
  }

  .sep {
    color: var(--faint);
    margin: 0 1px;
  }

  .grow {
    flex: 1;
    max-width: 340px;
  }

  .day {
    gap: 4px;
  }

  .table {
    --cols: minmax(300px, 1fr) 130px 72px 120px 68px 64px 44px 64px;
    position: relative;
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    margin: 0 var(--s4);
    border: 1px solid var(--border);
    border-radius: var(--r-lg);
    background: var(--panel);
    box-shadow: var(--shadow-sm);
    overflow: hidden;
  }

  .table.busy .tbody {
    opacity: 0.7;
    transition: opacity var(--dur) var(--ease);
  }

  .thead {
    display: grid;
    grid-template-columns: var(--cols);
    gap: var(--s3);
    align-items: center;
    height: 32px;
    /* The body's scrollbar takes 8px. The header leaves the same room. */
    padding: 0 calc(var(--s4) + 8px) 0 var(--s4);
    border-bottom: 1px solid var(--border);
    background: var(--bg-sunken);
    flex: none;
  }

  .thr {
    display: contents;
  }

  .thc {
    display: flex;
    min-width: 0;
  }

  .th {
    flex: 1;
    display: inline-flex;
    align-items: center;
    min-width: 0;
    height: 24px;
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--muted);
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    cursor: pointer;
    text-align: left;
  }

  .th.r {
    justify-content: flex-end;
  }

  .th:hover,
  .th.on {
    color: var(--text);
  }

  /* The caret hangs outside the label. Labels line up with their values. */
  .lbl {
    position: relative;
  }

  .caret {
    position: absolute;
    left: calc(100% + 3px);
    color: var(--accent);
  }

  .th.r .caret {
    left: auto;
    right: calc(100% + 3px);
  }

  .tbody {
    position: relative;
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }

  /* A full row's height of fade. The last row never shows cut through. */
  .tbody::after {
    content: '';
    position: absolute;
    left: 0;
    right: 8px;
    bottom: 0;
    height: 48px;
    background: linear-gradient(to bottom, transparent, var(--panel) 85%);
    pointer-events: none;
  }

  .hints.gone {
    visibility: hidden;
  }

  .row {
    display: grid;
    grid-template-columns: var(--cols);
    gap: var(--s3);
    align-items: center;
    height: 48px;
    padding: 0 var(--s4);
    border-bottom: 1px solid var(--divider);
    cursor: pointer;
    transition: background var(--dur-fast) var(--ease);
  }

  .row.selected {
    background: var(--hover);
    box-shadow: inset 2px 0 0 var(--accent);
  }

  .row:active {
    background: var(--active);
  }

  .cell-main {
    display: flex;
    flex-direction: column;
    min-width: 0;
    gap: 1px;
  }

  .title {
    font-weight: var(--fw-medium);
    color: var(--text);
  }

  .sub {
    display: flex;
    align-items: center;
    gap: 5px;
    color: var(--muted);
    font-size: var(--fs-sm);
  }

  .br {
    font-size: var(--fs-xs);
  }

  .cell {
    min-width: 0;
    font-size: var(--fs-sm);
  }

  .r {
    text-align: right;
  }

  .model {
    display: flex;
    align-items: center;
    gap: 5px;
    color: var(--text-2);
  }

  .model :global(.icon) {
    color: var(--muted);
  }

  .tests {
    color: var(--text-2);
    white-space: nowrap;
  }

  .fail {
    margin-left: 4px;
    color: var(--err);
  }

  .sk {
    cursor: default;
  }

  .sk .skeleton {
    height: 10px;
  }

  .sk .cell-main {
    gap: 7px;
  }

  .sk .sm {
    height: 8px;
  }

  .cellsk {
    width: 70%;
  }

  .sources {
    list-style: none;
    margin: var(--s3) 0 0;
    padding: 0;
    width: 100%;
    text-align: left;
    border: 1px solid var(--border);
    border-radius: var(--r);
  }

  .sources li {
    display: grid;
    grid-template-columns: 90px minmax(0, 1fr) auto;
    gap: var(--s2);
    align-items: center;
    padding: var(--s2) var(--s3);
    font-size: var(--fs-sm);
    color: var(--text-2);
  }

  .sources li + li {
    border-top: 1px solid var(--divider);
  }
</style>
