<!--
  The detail pane for one timeline row. Space scrolls it, C copies the
  command or text, Shift+C copies the output, and Left returns to the list.
-->
<script lang="ts">
  import { commands, type EventDetail, type TimelineRow } from '#lib/bindings.ts';
  import { Copier } from '#lib/copy.svelte.ts';
  import { errorText } from '#lib/errors.ts';
  import * as f from '#lib/format.ts';
  import { LEVEL, useKeys } from '#lib/keyboard.svelte.ts';
  import { untrack } from 'svelte';
  import { live } from '#lib/live.svelte.ts';
  import { prefs } from '#lib/prefs.svelte.ts';
  import { isShownHere, mayShow, NONE_SHOWN, showHere } from '#lib/reveal.ts';
  import { BODY_TITLE, isProse, rowBadge, rowIcon, rowTone } from '#lib/rows.ts';
  import { tip } from '#lib/tooltip.svelte.ts';
  import DiffView from './DiffView.svelte';
  import Icon from './Icon.svelte';

  interface Props {
    sessionId: string;
    row: TimelineRow | null;
    start: number | null;
    onopendiff: (callSeq: number) => void;
  }

  let { sessionId, row, start, onopendiff }: Props = $props();
  let detail = $state<EventDetail | null>(null);
  let loading = $state(false);
  let error = $state<string | null>(null);
  let scroller: HTMLDivElement | undefined = $state();
  let wrap = $state(true);
  let showAll = $state(false);
  /** Events revealed one at a time with "Show here", while the global switch stays off. */
  let shownHere = $state(NONE_SHOWN);
  /** The session's log version. A rebuilt log forgets the events shown here. */
  const log = $derived(live.resetAt[sessionId]);
  /** True when `detail` was loaded with secrets shown. */
  let detailRevealed = false;
  const copier = new Copier();

  const MAX_LINES = 2000;

  $effect(() => {
    const seq = row?.seq;
    const reveal = prefs.reveal || (seq !== undefined && isShownHere(shownHere, seq, log));
    if (seq === undefined) {
      detail = null;
      return;
    }
    untrack(() => {
      if (scroller) scroller.scrollTop = 0;
      showAll = false;
      if (!mayShow(detailRevealed, reveal)) detail = null;
    });
    let cancelled = false;
    loading = true;
    // Show the skeleton only for a slow load.
    const slow = setTimeout(() => {
      if (!cancelled) detail = null;
    }, 150);
    commands
      .getEvent(sessionId, seq, reveal)
      .then((d) => {
        if (cancelled) return;
        detail = d;
        detailRevealed = reveal;
        error = null;
      })
      .catch((e) => {
        if (!cancelled) error = errorText(e);
      })
      .finally(() => {
        clearTimeout(slow);
        if (!cancelled) loading = false;
      });
    return () => {
      cancelled = true;
      clearTimeout(slow);
    };
  });

  const output = $derived.by(() => {
    const text = detail?.output;
    if (text == null) return null;
    const lines = text.split('\n');
    const cut = !showAll && lines.length > MAX_LINES;
    const shown = cut ? lines.slice(0, MAX_LINES).join('\n') : text;
    return { text: shown, total: lines.length, cut, numbered: f.numberedLines(shown) };
  });

  const bodyTitle = $derived(!detail ? '' : detail.is_command ? 'Command' : BODY_TITLE[detail.kind]);

  const prose = $derived(!!detail && isProse(detail.kind));

  const status = $derived(row ? rowBadge(row) : null);

  export function focus() {
    scroller?.focus();
  }

  /** True while the detail itself has keyboard focus. */
  export function hasFocus(): boolean {
    return !!scroller && scroller.contains(document.activeElement);
  }

  function line(dir: 1 | -1) {
    scroller?.scrollBy({ top: dir * 40 });
  }

  function page(dir: 1 | -1) {
    scroller?.scrollBy({ top: dir * (scroller.clientHeight - 60), behavior: 'smooth' });
  }

  useKeys({
    id: 'event-panel',
    name: 'Detail',
    level: LEVEL.panel,
    bindings: [
      { keys: ['j', 'down'], label: 'Scroll detail', when: hasFocus, run: () => line(1) },
      { keys: ['k', 'up'], when: hasFocus, run: () => line(-1) },
      { keys: ['space'], label: 'Scroll detail down', run: () => page(1) },
      { keys: ['shift+space'], label: 'Scroll detail up', run: () => page(-1) },
      {
        keys: ['c'],
        label: 'Copy command or text',
        palette: true,
        when: () => !!detail?.body,
        run: () => copier.copy('body', detail?.body ?? ''),
      },
      {
        keys: ['shift+c'],
        label: 'Copy output',
        palette: true,
        when: () => detail?.output != null,
        run: () => copier.copy('out', detail?.output ?? ''),
      },
    ],
  });
</script>

<aside class="panel" aria-label="Event detail">
  {#if !row}
    <div class="empty-state">
      <div class="glyph"><Icon name="sessions" /></div>
      <h2>Nothing selected</h2>
      <p>Pick a row, or move with <kbd>j</kbd> and <kbd>k</kbd>.</p>
    </div>
  {:else}
    <header>
      <span class="ic" style:color={rowTone(row.kind, row.status)}><Icon name={rowIcon(row)} size={15} /></span>
      <div class="titles">
        <div class="label">{row.label}</div>
        <div class="meta num">
          <span title={f.fullTime(row.ts)}>{f.offset(row.ts, start)}</span>
          {#if row.duration_ms != null}<span class="sep">·</span><span>took {f.duration(row.duration_ms)}</span>{/if}
          {#if row.depth > 0}<span class="sep">·</span><span>in a subagent</span>{/if}
        </div>
      </div>
      {#if status}<span class="status {status.tone}"><span class="dot"></span>{status.text}</span>{/if}
    </header>

    <div class="scroll" bind:this={scroller} tabindex="-1" role="region" aria-label="Event content">
      {#if error}
        <div class="error-banner"><Icon name="alert" size={14} />{error}</div>
      {:else if !detail}
        <div class="sk">
          <span class="skeleton" style:width="30%"></span>
          <span class="skeleton block"></span>
          <span class="skeleton" style:width="22%"></span>
          <span class="skeleton block tall"></span>
        </div>
      {:else}
        {@const seq = detail.seq}
        <div class="content" class:stale={loading}>
          {#if detail.redacted && !prefs.reveal && !isShownHere(shownHere, seq, log)}
            <div class="note">
              <Icon name="eyeOff" size={14} />
              <span>Likely secrets in this event are masked.</span>
              <button class="btn ghost sm" onclick={() => (shownHere = showHere(shownHere, seq, log))}>Show here</button>
            </div>
          {/if}

          {#if detail.body}
            <section>
              <div class="sec-head">
                <!-- The header already names a lone section. -->
                {#if detail.edits.length > 0 || output}<span>{bodyTitle}</span>{/if}
                <span class="spacer"></span>
                <button class="btn ghost sm" onclick={() => copier.copy('body', detail?.body ?? '')} use:tip={{ text: `Copy ${bodyTitle.toLowerCase()}`, keys: 'c' }}>
                  {copier.text('body', 'Copy')}
                </button>
              </div>
              <pre class="text" class:prose={prose}>{detail.body}</pre>
            </section>
          {/if}

          {#each detail.edits as edit (edit.seq)}
            <section>
              <div class="sec-head">
                <span class="code path truncate" title={edit.path}>{edit.path}</span>
                <span class="num stat">{#if edit.added}<span class="add">+{edit.added}</span>{/if} {#if edit.removed}<span class="del">−{edit.removed}</span>{/if}</span>
                <button class="btn ghost sm" onclick={() => onopendiff(seq)} use:tip={{ text: 'Open in Diffs', keys: 'enter' }}>Open in Diffs</button>
              </div>
              <DiffView {edit} compact context={2} />
            </section>
          {/each}

          {#if output}
            <section>
              <div class="sec-head">
                <span>Output</span>
                {#if detail.exit_code != null && detail.exit_code !== 0}<span class="status err num">exit {detail.exit_code}</span>{/if}
                <span class="spacer"></span>
                <button class="btn ghost sm" onclick={() => (wrap = !wrap)} aria-pressed={!wrap}>{wrap ? 'No wrap' : 'Wrap'}</button>
                <button class="btn ghost sm" onclick={() => copier.copy('out', detail?.output ?? '')} use:tip={{ text: 'Copy output', keys: 'shift+c' }}>
                  {copier.text('out', 'Copy')}
                </button>
              </div>
              {#if output.text.trim()}
                {#if output.numbered}
                  <div class="text output numbered code" class:nowrap={!wrap}>
                    {#each output.numbered as l, i (i)}<div class="nl"><span class="lnum">{l.n}</span><span class="lt">{#each l.text.split(/(?<=[./:@])/) as seg, j (j)}{seg}<wbr />{:else}{' '}{/each}</span></div>{/each}
                  </div>
                {:else}
                  <pre class="text output" class:nowrap={!wrap} class:err={detail.is_error}>{output.text}</pre>
                {/if}
                {#if output.cut}
                  <button class="btn sm more" onclick={() => (showAll = true)}>Show all {f.count(output.total)} lines</button>
                {/if}
              {:else}
                <div class="muted small">No output.</div>
              {/if}
            </section>
          {/if}

          <div class="foot muted num">
            <span>Event {detail.seq} · {f.fullTime(detail.ts)}</span>
            <button class="btn ghost sm" onclick={() => copier.copy('ref', `${sessionId}#${seq}`)}>{copier.text('ref', 'Copy event ID')}</button>
          </div>
        </div>
      {/if}
    </div>
  {/if}
</aside>

<style>
  .panel {
    display: flex;
    flex-direction: column;
    min-height: 0;
    height: 100%;
    background: var(--panel);
    border-left: 1px solid var(--border);
  }

  header {
    display: flex;
    align-items: center;
    gap: var(--s2);
    padding: var(--s3) var(--s4);
    border-bottom: 1px solid var(--border);
    flex: none;
  }

  .ic {
    width: 28px;
    height: 28px;
    border-radius: var(--r);
    display: grid;
    place-items: center;
    background: var(--bg-sunken);
    flex: none;
  }

  .titles {
    min-width: 0;
    flex: 1;
  }

  .label {
    font-weight: var(--fw-bold);
    font-size: var(--fs-base);
  }

  .meta {
    color: var(--muted);
    font-size: var(--fs-xs);
    display: flex;
    gap: 4px;
  }

  .sep {
    color: var(--faint);
  }

  .scroll {
    flex: 1;
    overflow-y: auto;
    padding: var(--s3) var(--s4) var(--s6);
  }

  .scroll:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
    border-radius: 0;
  }

  .content {
    display: flex;
    flex-direction: column;
    gap: var(--s4);
    transition: opacity var(--dur) var(--ease);
  }

  .content.stale {
    opacity: 0.6;
  }

  section {
    display: flex;
    flex-direction: column;
    gap: var(--s1);
    min-width: 0;
  }

  .sec-head {
    display: flex;
    align-items: center;
    gap: var(--s2);
    min-height: 24px;
    font-size: var(--fs-sm);
    font-weight: var(--fw-medium);
    color: var(--muted);
  }

  .sec-head > .btn:last-child {
    margin-left: auto;
  }

  .sec-head .spacer + .btn,
  .sec-head .spacer ~ .btn {
    margin-left: 0;
  }

  .path {
    color: var(--text-2);
    font-weight: var(--fw-medium);
  }

  .stat {
    font-weight: var(--fw-medium);
  }

  pre.text,
  .numbered {
    margin: 0;
    padding: var(--s3);
    border-radius: var(--r);
    background: var(--bg-sunken);
    border: 1px solid var(--border);
    white-space: pre-wrap;
    overflow-wrap: break-word;
    line-height: 1.55;
    max-height: 70vh;
    overflow: auto;
    color: var(--text);
  }

  .numbered {
    padding-left: 0;
    font-size: var(--fs-sm);
  }

  .nl {
    display: grid;
    grid-template-columns: 4.5ch minmax(0, 1fr);
  }

  .lnum {
    padding-right: 1.5ch;
    text-align: right;
    color: var(--faint);
    font-variant-numeric: tabular-nums;
    user-select: none;
  }

  /* Wrapped lines hang under the first line's text. */
  .lt {
    padding-left: 2ch;
    text-indent: -2ch;
  }

  .numbered.nowrap .lt {
    white-space: pre;
  }

  pre.prose {
    font-family: var(--font-ui);
    font-size: var(--fs-base);
    background: transparent;
    border: 0;
    padding: 0;
    max-height: none;
  }

  pre.output.nowrap {
    white-space: pre;
    overflow-wrap: normal;
  }

  pre.output.err {
    border-color: color-mix(in srgb, var(--err) 35%, var(--border));
  }

  .more {
    align-self: flex-start;
  }

  .note {
    display: flex;
    align-items: center;
    gap: var(--s2);
    padding: var(--s1) var(--s1) var(--s1) var(--s3);
    border-radius: var(--r);
    background: var(--warn-soft);
    color: var(--warn);
    font-size: var(--fs-sm);
  }

  .note .btn {
    margin-left: auto;
    color: var(--warn);
  }

  .small {
    font-size: var(--fs-sm);
  }

  .foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: var(--fs-xs);
  }

  .sk {
    display: flex;
    flex-direction: column;
    gap: var(--s3);
  }

  .sk .skeleton {
    height: 10px;
  }

  .sk .block {
    height: 64px;
  }

  .sk .tall {
    height: 140px;
  }
</style>
