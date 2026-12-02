<script lang="ts">
  import { page } from '$app/state';
  import { tick, untrack } from 'svelte';
  import { commands, type FileEditView, type SessionSummary, type TimelineRow } from '#lib/bindings.ts';
  import DiffReplay from '#lib/components/DiffReplay.svelte';
  import EventPanel from '#lib/components/EventPanel.svelte';
  import Icon from '#lib/components/Icon.svelte';
  import Segmented from '#lib/components/Segmented.svelte';
  import VirtualList from '#lib/components/VirtualList.svelte';
  import * as f from '#lib/format.ts';
  import { useKeys } from '#lib/keyboard.svelte.ts';
  import { live } from '#lib/live.svelte.ts';
  import { back, nav, screenName, setQuery } from '#lib/nav.svelte.ts';
  import { prefs } from '#lib/prefs.svelte.ts';
  import { mayShow } from '#lib/reveal.ts';
  import { outcomeBadge, rowBadge, rowIcon, rowTone } from '#lib/rows.ts';
  import { deleteSession } from '#lib/deletion.ts';
  import { errorText, isMissingSession } from '#lib/errors.ts';
  import { TimelineFeed } from '#lib/feed.ts';
  import { intParam, oneOf } from '#lib/params.ts';
  import { nearestVisible, step } from '#lib/selection.ts';
  import { countShown, isProblem, sameEdits, showRows, type RowFilter } from '#lib/timeline.ts';
  import { tip } from '#lib/tooltip.svelte.ts';

  type Tab = 'timeline' | 'diffs';

  const q = page.url.searchParams;
  const id = q.get('id') ?? '';
  let tab = $state<Tab>(q.get('tab') === 'diffs' ? 'diffs' : 'timeline');
  let selectedSeq = $state<number | null>(intParam(q.get('seq')));
  let editSeq = $state<number | null>(intParam(q.get('edit')));
  let filter = $state<RowFilter>(oneOf(q.get('show'), ['all', 'tools', 'errors'] as const, 'all'));
  let showThinking = $state(q.get('thinking') !== 'off');

  let session = $state<SessionSummary | null>(null);
  let rows = $state<TimelineRow[] | null>(null);
  let edits = $state<FileEditView[] | null>(null);
  let error = $state<string | null>(null);
  /** True when the index no longer has the session, after a delete. */
  let gone = $state(false);
  /** Why the last live update failed. The rows on screen stay. */
  let updateError = $state<string | null>(null);
  let follow = $state(true);
  let newCount = $state(0);
  let arrived = $state<Set<number>>(new Set());
  let list: VirtualList<TimelineRow> | undefined = $state();
  let panel: EventPanel | undefined = $state();

  const from = $derived(nav.stack.at(-1));
  const fromName = $derived(screenName(from?.split('?')[0]));

  /** True when the session, rows and edits on screen were loaded with secrets shown. */
  let loadedRevealed = false;

  const feed = new TimelineFeed(
    {
      full: async () => {
        const reveal = prefs.reveal;
        const [s, r, e] = await Promise.all([
          commands.getSession(id, reveal),
          commands.getTimeline(id, reveal),
          commands.getEdits(id, reveal),
        ]);
        // The feed drops the rows too when the switch changed.
        if (reveal === prefs.reveal) {
          session = s;
          edits = e;
        }
        return r;
      },
      since: async (after) => {
        const reveal = prefs.reveal;
        const [delta, s, e] = await Promise.all([
          commands.getTimelineSince(id, after, reveal),
          commands.getSession(id, reveal),
          commands.getEdits(id, reveal),
        ]);
        if (reveal === prefs.reveal) {
          session = s;
          // Unchanged edits keep their objects. Diffs then doesn't rebuild on every update.
          if (!sameEdits(edits, e)) edits = e;
        }
        return delta;
      },
    },
    (change) => {
      rows = change.rows;
      loadedRevealed = prefs.reveal;
      error = null;
      gone = false;
      if (change.full) return;
      arrived = new Set(change.added);
      if (change.added.length === 0) return;
      if (follow) tick().then(() => list?.scrollToEnd());
      else newCount += countShown(change.rows, change.added, filter, showThinking);
    },
    (err, keptRows) => {
      if (isMissingSession(err)) gone = true;
      else if (keptRows) updateError = errorText(err);
      else error = errorText(err);
    },
    { onok: () => (updateError = null), key: () => String(prefs.reveal) },
  );

  feed.request(true).then(async () => {
    selectedSeq = nearestVisible(visible, selectedSeq);
    if (editSeq === null) editSeq = edits?.[0]?.seq ?? null;
    await tick();
    centerOn(selectedSeq);
  });

  // The reveal switch reloads the text; selection stays. Text loaded with
  // secrets shown goes blank at once when the switch turns off.
  let revealSeen = prefs.reveal;
  $effect(() => {
    if (prefs.reveal === revealSeen) return;
    revealSeen = prefs.reveal;
    untrack(() => {
      if (!mayShow(loadedRevealed, prefs.reveal)) {
        session = null;
        rows = null;
        edits = null;
      }
      feed.request(true);
    });
  });

  // Live updates for this session only. They queue behind any load in
  // flight, and a rewritten log reloads in full.
  let liveSeen = live.updated[id];
  $effect(() => {
    const t = live.updated[id];
    if (t === undefined || t === liveSeen) return;
    liveSeen = t;
    untrack(() => feed.request(live.resetAt[id] === t));
  });

  function onListScroll(_top: number, atEnd: boolean) {
    // Scrolling away from the end stops following; returning to it resumes.
    follow = atEnd;
    if (atEnd) newCount = 0;
  }

  function jumpToNew() {
    follow = true;
    newCount = 0;
    list?.scrollToEnd();
    selectedSeq = visible.at(-1)?.seq ?? selectedSeq;
  }

  const counts = $derived.by(() => {
    const r = rows ?? [];
    return {
      tools: r.filter((x) => x.kind === 'tool' || x.kind === 'agent').length,
      errors: r.filter(isProblem).length,
    };
  });

  const visible = $derived(showRows(rows ?? [], filter, showThinking));

  const selectedRow = $derived(visible.find((r) => r.seq === selectedSeq) ?? null);

  // A filter change keeps the nearest row selected and centred.
  let filterSeen: string | null = null;
  $effect(() => {
    const key = `${filter}${showThinking}`;
    const first = filterSeen === null;
    if (key === filterSeen) return;
    filterSeen = key;
    if (first) return;
    untrack(async () => {
      selectedSeq = nearestVisible(visible, selectedSeq);
      await tick();
      centerOn(selectedSeq);
    });
  });

  // The timeline is rebuilt when it comes back from Diffs. Put the
  // selected row back in the middle instead of at the top.
  let listSeen: typeof list = undefined;
  $effect(() => {
    const l = list;
    if (!l || l === listSeen) return;
    const firstMount = listSeen === undefined;
    listSeen = l;
    if (firstMount && rows === null) return;
    untrack(async () => {
      await tick();
      centerOn(selectedSeq);
    });
  });

  $effect(() => {
    setQuery({
      tab: tab === 'timeline' ? null : tab,
      seq: selectedSeq,
      edit: tab === 'diffs' ? editSeq : null,
      show: filter === 'all' ? null : filter,
      thinking: showThinking ? null : 'off',
    });
  });

  function centerOn(seq: number | null) {
    list?.scrollToIndex(visible.findIndex((x) => x.seq === seq), 'center');
  }

  function select(seq: number | null) {
    selectedSeq = seq;
    list?.scrollToIndex(visible.findIndex((x) => x.seq === seq));
  }

  function nextProblem(dir: 1 | -1) {
    const at = visible.findIndex((r) => r.seq === selectedSeq);
    const n = visible.length;
    for (let i = 1; i <= n; i++) {
      const r = visible[(at + dir * i + n * 2) % n];
      if (r && isProblem(r)) {
        select(r.seq);
        return;
      }
    }
  }

  function openDiffFor(callSeq: number) {
    const edit = edits?.find((e) => e.call_seq === callSeq);
    if (!edit) return;
    editSeq = edit.seq;
    tab = 'diffs';
  }

  async function showInTimeline(callSeq: number) {
    tab = 'timeline';
    if (!visible.some((r) => r.seq === callSeq)) filter = 'all';
    selectedSeq = callSeq;
    await tick();
    centerOn(callSeq);
  }

  const hasEdit = (r: TimelineRow | null) => !!r && (edits ?? []).some((e) => e.call_seq === r.seq);

  useKeys({
    id: 'session',
    name: 'Session',
    bindings: [
      { keys: ['t'], label: 'Timeline', palette: true, run: () => (tab = 'timeline') },
      { keys: ['d'], label: 'Diffs', palette: true, run: () => (tab = 'diffs') },
      { keys: ['esc'], label: 'Back to the timeline', when: () => tab === 'diffs', run: () => (tab = 'timeline') },
      { keys: ['esc'], label: 'Go back', when: () => tab === 'timeline', run: back },
      {
        keys: ['j', 'down'],
        label: 'Next row',
        when: () => tab === 'timeline' && !panel?.hasFocus(),
        run: () => select(step(visible, selectedSeq, 1)),
      },
      {
        keys: ['k', 'up'],
        label: 'Previous row',
        when: () => tab === 'timeline' && !panel?.hasFocus(),
        run: () => select(step(visible, selectedSeq, -1)),
      },
      { keys: ['g g'], label: 'First row', when: () => tab === 'timeline', run: () => select(visible[0]?.seq ?? null) },
      {
        keys: ['shift+g'],
        label: 'Last row',
        when: () => tab === 'timeline',
        run: () => select(visible.at(-1)?.seq ?? null),
      },
      { keys: ['e'], label: 'Next error', palette: true, when: () => tab === 'timeline', run: () => nextProblem(1) },
      { keys: ['shift+e'], label: 'Previous error', when: () => tab === 'timeline', run: () => nextProblem(-1) },
      {
        keys: ['h'],
        label: 'Show or hide thinking',
        palette: true,
        when: () => tab === 'timeline',
        run: () => (showThinking = !showThinking),
      },
      {
        keys: ['enter'],
        label: 'Open in Diffs',
        when: () => tab === 'timeline' && hasEdit(selectedRow),
        run: () => selectedRow && openDiffFor(selectedRow.seq),
      },
      { keys: ['right'], label: 'Move into the detail', when: () => tab === 'timeline', run: () => panel?.focus() },
      { keys: ['left'], label: 'Back to the list', when: () => tab === 'timeline', run: () => list?.focus() },
      { keys: ['mod+backspace'], label: 'Delete session', palette: true, when: () => !!session, run: askDelete },
    ],
  });

  function askDelete() {
    if (session) deleteSession(session.id, session.title);
  }

  const outcome = $derived(session ? outcomeBadge(session.outcome, live.isLive(session.id), session.outcome_detail) : null);

  const totalTokens = $derived(session ? f.sessionTokens(session) : 0);
</script>

<div class="page">
  <header class="page-head" data-tauri-drag-region>
    <button class="btn ghost icon back" onclick={back} aria-label="Back to {fromName}" use:tip={{ text: `Back to ${fromName}`, keys: 'esc' }}>
      <Icon name="chevronLeft" size={15} />
    </button>
    <div class="crumbs" data-tauri-drag-region>
      <button class="crumb" onclick={back}>{fromName}</button>
      <span class="slash">/</span>
      {#if session}
        <h1 class="truncate" title={session.title}>{session.title}</h1>
        {#if outcome?.tone}
          <span class="status {outcome.tone}"><span class="dot" class:pulse={outcome.tone === 'live'}></span>{outcome.text}</span>
        {:else if outcome}
          <span class="status">{outcome.text}</span>
        {/if}
      {:else if !gone}
        <span class="skeleton" style:width="260px" style:height="12px"></span>
      {/if}
    </div>
    <span class="spacer" data-tauri-drag-region></span>
    <Segmented
      label="View"
      value={tab}
      onchange={(v) => (tab = v)}
      options={[
        { value: 'timeline', label: 'Timeline', icon: 'sessions', count: rows?.length, keys: 't' },
        { value: 'diffs', label: 'Diffs', icon: 'diff', count: edits?.length, keys: 'd' },
      ]}
    />
    <button
      class="btn ghost icon"
      onclick={askDelete}
      disabled={!session || gone}
      aria-label="Delete session"
      use:tip={{ text: 'Delete session', keys: 'mod+backspace' }}
    >
      <Icon name="trash" size={15} />
    </button>
  </header>

  {#if session && !gone}
    <div class="facts num">
      <span class="fact" title={session.cwd ?? ''}><Icon name="folder" size={12} />{session.project}</span>
      {#if session.git_branch}<span class="fact"><Icon name="branch" size={12} /><span class="code">{session.git_branch}</span></span>{/if}
      <span class="fact" title={session.model ?? ''}>
        <Icon name={session.source === 'codex' ? 'terminal' : 'assistant'} size={12} />{f.modelName(session.model)}
        <span class="muted">· {f.agentName(session.source)} {session.format_version ?? ''}</span>
      </span>
      <span class="fact" title={f.fullTime(session.started_at)}>
        <Icon name="clock" size={12} />{f.when(session.started_at, live.today)}{#if session.started_at && session.ended_at}<span class="muted">&nbsp;for {f.duration(session.ended_at - session.started_at)}</span>{/if}
      </span>
      <span
        class="fact"
        use:tip={{
          text: `${f.count(session.input_tokens)} input · ${f.count(session.output_tokens)} output · ${f.count(session.cache_read_tokens)} cache read · ${f.count(session.cache_write_tokens)} cache write`,
        }}
      >
        <Icon name="usage" size={12} />{f.tokens(totalTokens)} tokens
      </span>
      <span class="fact" use:tip={{ text: 'Estimated from the price table' }}><Icon name="receipt" size={12} />{f.cost(session.cost_usd)} estimated</span>
      {#if session.test_pass + session.test_fail > 0}
        <span class="fact">
          <Icon name="beaker" size={12} />{session.test_pass} of {session.test_pass + session.test_fail} test runs passed
        </span>
      {/if}
    </div>
  {/if}

  {#if updateError && !error && !gone}
    <div class="update-note" role="status">
      <Icon name="alert" size={13} />Couldn't get new events: {updateError}
      <button class="btn ghost sm" onclick={() => feed.request()}>Retry</button>
    </div>
  {/if}
  {#if gone}
    <div class="empty-state">
      <div class="glyph"><Icon name="trash" /></div>
      <h2>This session was deleted</h2>
      <p>Flightlog no longer has its events.</p>
    </div>
  {:else if error}
    <div class="error-banner">
      <Icon name="alert" size={14} />Couldn't load this session: {error}
      <button class="btn ghost sm" onclick={() => feed.request()}>Retry</button>
    </div>
  {:else if tab === 'timeline'}
    <div class="split">
      <section class="timeline">
        <div class="tl-bar">
          <Segmented
            label="Show"
            value={filter}
            onchange={(v) => (filter = v)}
            options={[
              { value: 'all', label: 'All' },
              { value: 'tools', label: 'Tools', count: counts.tools, tip: 'Only tool calls' },
              { value: 'errors', label: 'Errors', count: counts.errors, countTone: 'err', tip: 'Only errors and failed tests' },
            ]}
          />
          <label class="check" use:tip={{ text: showThinking ? 'Hide thinking' : 'Show thinking', keys: 'h' }}>
            <input type="checkbox" bind:checked={showThinking} onchange={(e) => e.currentTarget.blur()} />Thinking
          </label>
        </div>

        <div class="rows">
          {#if rows === null}
            {#each Array(18) as _, i (i)}
              <div class="row sk">
                <span class="skeleton" style:width="34px" style:height="8px"></span>
                <span class="skeleton" style:width="14px" style:height="14px"></span>
                <span class="skeleton" style:width="{30 + ((i * 23) % 50)}%" style:height="9px"></span>
              </div>
            {/each}
          {:else if visible.length === 0}
            <div class="empty-state">
              <div class="glyph"><Icon name={filter === 'errors' ? 'check' : 'sessions'} /></div>
              <h2>{filter === 'errors' ? 'No errors' : 'Nothing to show'}</h2>
              <p>
                {filter === 'errors'
                  ? 'Every tool call and test run in this session succeeded.'
                  : 'This session has no events of this kind.'}
              </p>
            </div>
          {:else}
            <VirtualList
              items={visible}
              rowHeight={30}
              key={(r) => r.seq}
              activeKey={selectedSeq}
              bind:this={list}
              label="Timeline"
              idPrefix="row"
              onscroll={onListScroll}
            >
              {#snippet row(r)}
                {@const badge = rowBadge(r)}
                <div
                  class="row k-{r.kind}"
                  class:selected={r.seq === selectedSeq}
                  class:error={isProblem(r)}
                  class:arrived={arrived.has(r.seq)}
                  role="presentation"
                  onclick={() => (selectedSeq = r.seq)}
                  ondblclick={() => hasEdit(r) && openDiffFor(r.seq)}
                >
                  <span class="time num" title={f.fullTime(r.ts)}>{f.offset(r.ts, session?.started_at)}</span>
                  <span class="indent" style:width="{r.depth * 18}px">
                    {#each Array(r.depth) as _, d (d)}<span class="guide" style:left="{d * 18 + 7}px"></span>{/each}
                  </span>
                  <span class="kind-ic" style:color={rowTone(r.kind, r.status)}><Icon name={rowIcon(r)} size={14} /></span>
                  <span class="label">{r.label}</span>
                  {#if r.kind === 'tool'}
                    <span class="text truncate code">{r.text}</span>
                  {:else}
                    <span class="text truncate">
                      {#each f.inlineCode(r.text) as part, i (i)}{#if part.code}<code class="ic">{part.text}</code>{:else}{part.text}{/if}{/each}
                    </span>
                  {/if}
                  {#if r.diff_added + r.diff_removed > 0}
                    <span class="diffstat num">{#if r.diff_added}<span class="add">+{r.diff_added}</span>{/if}{#if r.diff_removed}<span class="del">−{r.diff_removed}</span>{/if}</span>
                  {/if}
                  {#if badge}<span class="status {badge.tone}"><span class="dot" class:pulse={badge.tone === 'live'}></span>{badge.text}</span>{/if}
                  <span class="dur num">{f.duration(r.duration_ms)}</span>
                </div>
              {/snippet}
            </VirtualList>
            {#if newCount > 0}
              <button class="new-chip" onclick={jumpToNew}>
                {newCount} new {newCount === 1 ? 'event' : 'events'}<Icon name="arrowDown" size={13} />
              </button>
            {/if}
          {/if}
        </div>
        <footer class="hints">
          <span><kbd>j</kbd><kbd>k</kbd> move</span>
          <span><kbd>e</kbd> next error</span>
          <span><kbd>h</kbd> thinking</span>
          <span><kbd>→</kbd> detail</span>
          <span><kbd>t</kbd><kbd>d</kbd> tabs</span>
          <span><kbd>⇧</kbd><kbd>g</kbd> last</span>
          <span><kbd>?</kbd> all</span>
        </footer>
      </section>
      <EventPanel
        bind:this={panel}
        sessionId={id}
        row={selectedRow}
        start={session?.started_at ?? null}
        onopendiff={openDiffFor}
      />
    </div>
  {:else}
    <div class="diffs">
      <DiffReplay
        {edits}
        start={session?.started_at ?? null}
        selected={editSeq}
        onselect={(s) => (editSeq = s)}
        onshowintimeline={showInTimeline}
      />
    </div>
    <footer class="hints diff-hints">
      <span><kbd>j</kbd><kbd>k</kbd> next and previous edit</span>
      <span><kbd>↵</kbd> show in timeline</span>
      <span><kbd>t</kbd><kbd>d</kbd> tabs</span>
      <span><kbd>esc</kbd> timeline</span>
      <span><kbd>?</kbd> all</span>
    </footer>
  {/if}
</div>

<style>
  .back {
    margin-left: -6px;
  }

  .crumbs {
    display: flex;
    align-items: center;
    gap: var(--s2);
    min-width: 0;
  }

  .crumb {
    border: 0;
    background: transparent;
    padding: 0;
    color: var(--muted);
    font-weight: var(--fw-medium);
    font-size: var(--fs-md);
    cursor: pointer;
  }

  .crumb:hover {
    color: var(--text);
  }

  .slash {
    color: var(--faint);
  }

  .crumbs h1 {
    flex: 0 1 auto;
  }

  .crumbs .status {
    margin-left: var(--s1);
  }

  .update-note {
    display: flex;
    align-items: center;
    gap: var(--s2);
    padding: var(--s1) var(--s4);
    border-bottom: 1px solid var(--border);
    color: var(--warn);
    font-size: var(--fs-sm);
    flex: none;
  }

  .facts {
    display: flex;
    flex-wrap: wrap;
    gap: var(--s1) var(--s5);
    padding: 0 var(--s4) var(--s3);
    border-bottom: 1px solid var(--border);
    color: var(--text-2);
    font-size: var(--fs-sm);
    flex: none;
  }

  .fact {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    white-space: nowrap;
  }

  .fact :global(.icon) {
    color: var(--muted);
  }

  .split {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template-columns: minmax(0, 1fr) clamp(380px, 38%, 560px);
  }

  .timeline {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }

  .tl-bar {
    display: flex;
    align-items: center;
    gap: var(--s3);
    padding: var(--s2) var(--s4);
    flex: none;
  }

  .rows {
    position: relative;
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }

  .row {
    display: flex;
    align-items: center;
    gap: var(--s2);
    height: 30px;
    padding: 0 var(--s4) 0 var(--s3);
    cursor: pointer;
    border-left: 2px solid transparent;
    transition: background var(--dur-fast) var(--ease);
  }

  .row:hover {
    background: var(--hover);
  }

  .row.selected {
    background: var(--selected);
    border-left-color: var(--accent);
  }

  .row.error:not(.selected) {
    background: color-mix(in srgb, var(--err-soft) 70%, transparent);
  }

  .row.arrived {
    animation: arrive 1.2s var(--ease);
  }

  .row.sk {
    cursor: default;
  }

  .time {
    width: 52px;
    flex: none;
    color: var(--faint);
    font-size: var(--fs-xs);
    text-align: right;
    font-family: var(--font-mono);
  }

  .indent {
    position: relative;
    height: 30px;
    flex: none;
  }

  .guide {
    position: absolute;
    top: 0;
    bottom: 0;
    width: 1px;
    background: color-mix(in srgb, var(--agent) 40%, transparent);
  }

  .kind-ic {
    flex: none;
    display: grid;
  }

  .label {
    width: 72px;
    flex: none;
    font-weight: var(--fw-medium);
    font-size: var(--fs-sm);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .k-thinking .label,
  .k-thinking .text {
    color: var(--muted);
    font-style: italic;
  }

  .k-prompt .label {
    color: var(--accent);
  }

  .k-prompt .text {
    color: var(--text);
    font-weight: var(--fw-medium);
  }

  .text {
    flex: 1;
    color: var(--text-2);
  }

  .ic {
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
    color: var(--text-2);
  }

  .text.code {
    font-size: var(--fs-xs);
  }

  .diffstat {
    display: flex;
    gap: 4px;
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
  }

  .row .status {
    font-size: var(--fs-xs);
  }

  .dur {
    width: 56px;
    flex: none;
    text-align: right;
    font-size: var(--fs-xs);
    color: var(--muted);
  }

  .new-chip {
    position: absolute;
    bottom: var(--s3);
    left: 50%;
    transform: translateX(-50%);
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 28px;
    padding: 0 var(--s3);
    border: 0;
    border-radius: 14px;
    background: var(--accent);
    color: var(--accent-text);
    font-weight: var(--fw-medium);
    box-shadow: var(--shadow-lg);
    cursor: pointer;
    animation: chip-in var(--dur) var(--ease);
  }

  .hints {
    border-top: 1px solid var(--divider);
  }

  .diffs {
    flex: 1;
    min-height: 0;
  }

  @keyframes chip-in {
    from {
      opacity: 0;
      transform: translate(-50%, 6px);
    }
  }
</style>
