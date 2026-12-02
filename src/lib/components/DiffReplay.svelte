<!--
  A session's file edits in the order they happened, as one scrolling stack
  of diffs with sticky file headers. The rail follows the scroll, and picking
  an edit in the rail scrolls to it.
-->
<script lang="ts">
  import { untrack } from 'svelte';
  import type { FileEditView } from '#lib/bindings.ts';
  import { Copier } from '#lib/copy.svelte.ts';
  import * as f from '#lib/format.ts';
  import { LEVEL, useKeys } from '#lib/keyboard.svelte.ts';
  import { ScrollSpy } from '#lib/scrollspy.ts';
  import { tip } from '#lib/tooltip.svelte.ts';
  import DiffView from './DiffView.svelte';
  import Icon from './Icon.svelte';

  interface Props {
    edits: FileEditView[] | null;
    start: number | null;
    /** The `seq` of the selected edit. */
    selected: number | null;
    onselect: (seq: number) => void;
    onshowintimeline: (callSeq: number) => void;
  }

  let { edits, start, selected, onselect, onshowintimeline }: Props = $props();
  let listEl: HTMLElement | undefined = $state();
  let body: HTMLElement | undefined = $state();
  const copier = new Copier();

  const index = $derived(edits ? Math.max(0, edits.findIndex((e) => e.seq === selected)) : 0);
  const current = $derived(edits?.[index] ?? null);

  // Each edit's place in its file's history, such as "edit 2 of 3 to this file".
  const perFile = $derived.by(() => {
    const totals = new Map<string, number>();
    const nth: number[] = [];
    for (const e of edits ?? []) {
      const n = (totals.get(e.path) ?? 0) + 1;
      totals.set(e.path, n);
      nth.push(n);
    }
    return { totals, nth };
  });

  function split(path: string) {
    const i = path.lastIndexOf('/');
    return i < 0 ? { dir: '', base: path } : { dir: path.slice(0, i + 1), base: path.slice(i + 1) };
  }

  function revealInRail(seq: number) {
    listEl?.querySelector(`[data-seq="${seq}"]`)?.scrollIntoView({ block: 'nearest' });
  }

  function scrollToEdit(seq: number) {
    body?.querySelector<HTMLElement>(`[data-edit="${seq}"]`)?.scrollIntoView({ block: 'start' });
  }

  const spy = new ScrollSpy();

  function go(i: number) {
    if (!edits?.length) return;
    const next = edits[Math.max(0, Math.min(edits.length - 1, i))];
    if (!next) return;
    onselect(next.seq);
    jump(next.seq);
    queueMicrotask(() => revealInRail(next.seq));
  }

  /** Scrolls the stack to an edit and pins it. Scroll events fire before the next frame, so the jump ends there. */
  function jump(seq: number) {
    spy.pin(seq);
    scrollToEdit(seq);
    requestAnimationFrame(() => spy.jumpDone());
  }

  // Scroll spy: the first edit in the top band is the selected one.
  $effect(() => {
    const root = body;
    if (!root || !edits?.length) return;
    const observer = new IntersectionObserver(
      (entries) => {
        const pick = spy.update(
          entries.map((e) => ({ seq: Number((e.target as HTMLElement).dataset.edit), inBand: e.isIntersecting })),
          (untrack(() => edits) ?? []).map((e) => e.seq),
          untrack(() => selected),
        );
        if (pick !== null) {
          onselect(pick);
          revealInRail(pick);
        }
      },
      { root, rootMargin: '0px 0px -85% 0px' },
    );
    for (const el of root.querySelectorAll<HTMLElement>('[data-edit]')) observer.observe(el);
    return () => {
      observer.disconnect();
      spy.clear();
    };
  });

  /** Files this long stay folded until opened. */
  const FOLD_LINES = 300;
  let unfolded = $state<Set<number>>(new Set());
  const lineCount = (e: FileEditView) => e.hunks.reduce((n, h) => n + h.lines.length, 0);

  // Once the stack first renders, bring the selected edit to the top.
  let placed = false;
  $effect(() => {
    if (placed || !body || !current) return;
    placed = true;
    const seq = current.seq;
    untrack(() => {
      jump(seq);
      revealInRail(seq);
    });
  });

  useKeys({
    id: 'diffs',
    name: 'Diffs',
    level: LEVEL.panel,
    bindings: [
      { keys: ['j', 'down', 'right'], label: 'Next edit', run: () => go(index + 1) },
      { keys: ['k', 'up', 'left'], label: 'Previous edit', run: () => go(index - 1) },
      { keys: ['g g'], label: 'First edit', run: () => go(0) },
      { keys: ['shift+g'], label: 'Last edit', run: () => go((edits?.length ?? 1) - 1) },
      {
        keys: ['enter'],
        label: 'Show in timeline',
        palette: true,
        run: () => current?.call_seq != null && onshowintimeline(current.call_seq),
      },
      {
        keys: ['shift+c'],
        label: 'Copy file path',
        palette: true,
        run: () => current && copier.copy(`path-${current.seq}`, current.path),
      },
    ],
  });
</script>

{#if edits === null}
  <div class="replay">
    <div class="list">
      {#each Array(6) as _, i (i)}<div class="sk-item"><span class="skeleton" style:width="{50 + i * 7}%"></span></div>{/each}
    </div>
    <div class="stack"><span class="skeleton big"></span></div>
  </div>
{:else if edits.length === 0}
  <div class="empty-state">
    <div class="glyph"><Icon name="diff" /></div>
    <h2>No file edits</h2>
    <p>This session read files and ran commands but didn't change any files.</p>
  </div>
{:else}
  <div class="replay">
    <nav class="list" bind:this={listEl} aria-label="File edits">
      {#each edits as e, i (e.seq)}
        {@const p = split(e.path)}
        <button class="item" class:on={i === index} data-seq={e.seq} onclick={() => go(i)} aria-current={i === index}>
          <span class="names">
            <span class="base truncate">{p.base}</span>
            <span class="dir truncate">{p.dir || './'}</span>
          </span>
          <span class="meta">
            <span class="stat num"><span class="add">+{e.added}</span><span class="del">−{e.removed}</span></span>
            <span class="when num">{f.offset(e.ts, start).replace(/^\+/, '')}</span>
          </span>
        </button>
      {/each}
    </nav>

    <div
      class="stack"
      bind:this={body}
      onscroll={() => spy.scrolled()}
      onwheel={() => spy.release()}
      ontouchstart={() => spy.release()}
      onpointerdown={() => spy.release()}
      onkeydown={() => spy.release()}
      role="presentation"
    >
      {#each edits as e, i (e.seq)}
        <section class="edit" data-edit={e.seq} aria-label={e.path}>
          <header>
            <div class="path">
              <span class="code truncate selectable" title={e.path}>{e.path}</span>
              <span class="op">{e.op === 'create' ? 'Created' : e.op === 'delete' ? 'Deleted' : 'Modified'}</span>
              {#if (perFile.totals.get(e.path) ?? 0) > 1}
                <span class="muted small">edit {perFile.nth[i]} of {perFile.totals.get(e.path)} to this file</span>
              {/if}
              {#if e.agent_id}<span class="muted small">by a subagent</span>{/if}
            </div>
            <div class="nav">
              <button class="btn ghost sm" onclick={() => copier.copy(`path-${e.seq}`, e.path)}>
                {copier.text(`path-${e.seq}`, 'Copy path')}
              </button>
              {#if e.call_seq != null}
                {@const callSeq = e.call_seq}
                <button
                  class="btn ghost sm"
                  onclick={() => onshowintimeline(callSeq)}
                  use:tip={i === index ? { text: 'Show in timeline', keys: 'enter' } : { text: 'Show in timeline' }}
                >
                  Show in timeline
                </button>
              {/if}
            </div>
          </header>
          <div class="body">
            {#if lineCount(e) > FOLD_LINES && !unfolded.has(e.seq)}
              <button class="fold" onclick={() => (unfolded = new Set([...unfolded, e.seq]))}>
                <Icon name="diff" size={14} />Show {f.count(lineCount(e))} lines
                <span class="muted">+{e.added} −{e.removed}</span>
              </button>
            {:else}
              <DiffView edit={e} />
            {/if}
          </div>
        </section>
      {/each}
      <div class="tail"></div>
    </div>
  </div>
{/if}

<style>
  .replay {
    display: grid;
    grid-template-columns: 248px 1fr;
    height: 100%;
    min-height: 0;
  }

  .list {
    overflow-y: auto;
    padding: var(--s2);
    border-right: 1px solid var(--border);
    background: var(--panel);
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .item {
    display: flex;
    align-items: center;
    gap: var(--s2);
    padding: var(--s1) var(--s2);
    border: 0;
    border-radius: var(--r);
    background: transparent;
    text-align: left;
    cursor: pointer;
    transition: background var(--dur-fast) var(--ease);
  }

  .item:hover {
    background: var(--hover);
  }

  .item.on {
    background: var(--selected);
  }

  .names {
    display: flex;
    flex-direction: column;
    min-width: 0;
    flex: 1;
  }

  .base {
    font-weight: var(--fw-medium);
    font-size: var(--fs-sm);
  }

  .dir {
    color: var(--muted);
    font-size: var(--fs-xs);
    font-family: var(--font-mono);
  }

  .meta {
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 1px;
  }

  .stat {
    display: flex;
    gap: 4px;
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
  }

  .when {
    font-size: var(--fs-xs);
    color: var(--muted);
  }

  .stack {
    position: relative;
    min-width: 0;
    min-height: 0;
    overflow-y: auto;
  }

  /* Off-screen sections skip layout and paint until they scroll near. */
  .edit {
    content-visibility: auto;
    contain-intrinsic-size: auto 400px;
  }

  .edit + .edit {
    border-top: 1px solid var(--border);
  }

  .fold {
    display: flex;
    align-items: center;
    gap: var(--s2);
    width: 100%;
    height: 40px;
    padding: 0 var(--s3);
    border: 1px dashed var(--border-strong);
    border-radius: var(--r);
    background: var(--bg-sunken);
    color: var(--text-2);
    font-size: var(--fs-sm);
    cursor: pointer;
  }

  .fold:hover {
    color: var(--text);
    background: var(--hover);
  }

  header {
    position: sticky;
    top: 0;
    z-index: 1;
    display: flex;
    align-items: center;
    gap: var(--s3);
    height: 44px;
    padding: 0 var(--s4);
    border-bottom: 1px solid var(--divider);
    background: color-mix(in srgb, var(--bg) 92%, transparent);
    backdrop-filter: blur(8px);
  }

  .body {
    padding: var(--s3) var(--s4) var(--s4);
  }

  /* Room for the last edit to scroll up to the top. */
  .tail {
    height: 40vh;
  }

  .path {
    display: flex;
    align-items: center;
    gap: var(--s2);
    min-width: 0;
    flex: 1;
  }

  .path .code {
    font-size: var(--fs-base);
    font-weight: var(--fw-medium);
  }

  .op {
    font-size: var(--fs-xs);
    color: var(--muted);
    border: 1px solid var(--border);
    border-radius: var(--r-xs);
    padding: 0 5px;
  }

  .nav {
    display: flex;
    align-items: center;
    gap: var(--s1);
  }

  .small {
    font-size: var(--fs-sm);
    white-space: nowrap;
  }

  .sk-item {
    padding: var(--s2);
  }

  .sk-item .skeleton {
    height: 12px;
  }

  .big {
    height: 240px;
    margin: var(--s4);
  }

</style>
