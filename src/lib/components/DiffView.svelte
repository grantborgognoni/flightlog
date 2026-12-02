<!--
  Unified diff for one file edit, with old and new line numbers. Long runs
  of unchanged lines collapse into a row that expands on click.
-->
<script lang="ts">
  import type { FileEditView } from '#lib/bindings.ts';

  interface Props {
    edit: FileEditView;
    compact?: boolean;
    /** Unchanged lines kept around each change before the rest collapse. */
    context?: number;
  }

  let { edit, compact = false, context = 4 }: Props = $props();
  let expanded = $state<Set<string>>(new Set());

  type Line = { kind: 'context' | 'add' | 'remove'; text: string; old: string; new: string; hang: number };

  /** Columns of leading whitespace, with tabs to the next multiple of four. */
  function indentOf(text: string): number {
    let n = 0;
    for (const ch of text) {
      if (ch === ' ') n++;
      else if (ch === '\t') n += 4 - (n % 4);
      else break;
    }
    return n;
  }
  type Block = { type: 'lines'; lines: Line[] } | { type: 'gap'; id: string; lines: Line[] };

  // Codex patches carry no line numbers. Their hunks start at 0.
  const numbered = $derived(edit.hunks.some((h) => h.old_start > 0 || h.new_start > 0));

  const hunks = $derived(
    edit.hunks.map((h, hi) => {
      let o = h.old_start;
      let n = h.new_start;
      const lines: Line[] = h.lines.map((l) => {
        const row: Line = {
          kind: l.kind,
          text: l.text,
          old: l.kind === 'add' || !numbered ? '' : String(o),
          new: l.kind === 'remove' || !numbered ? '' : String(n),
          hang: indentOf(l.text) + 2,
        };
        if (l.kind !== 'add') o++;
        if (l.kind !== 'remove') n++;
        return row;
      });
      return { header: numbered ? `@@ -${h.old_start} +${h.new_start} @@` : null, blocks: collapse(lines, hi) };
    }),
  );

  function collapse(lines: Line[], hunk: number): Block[] {
    const changed = lines.map((l) => l.kind !== 'context');
    const keep = lines.map((_, i) => {
      for (let d = -context; d <= context; d++) if (changed[i + d]) return true;
      return false;
    });
    const blocks: Block[] = [];
    let i = 0;
    while (i < lines.length) {
      const k = keep[i];
      let j = i;
      while (j < lines.length && keep[j] === k) j++;
      const run = lines.slice(i, j);
      // A short hidden run isn't worth a row of its own.
      if (k || run.length <= 3) blocks.push({ type: 'lines', lines: run });
      else blocks.push({ type: 'gap', id: `${hunk}-${i}`, lines: run });
      i = j;
    }
    return blocks;
  }

  function expand(id: string) {
    expanded = new Set([...expanded, id]);
  }
</script>

<div class="diff code" class:compact>
  {#each hunks as h, hi (hi)}
    {#if h.header && hunks.length > 1}<div class="hunk-head">{h.header}</div>{/if}
    {#each h.blocks as b, bi (bi)}
      {#if b.type === 'gap' && !expanded.has(b.id)}
        <button class="gap" onclick={() => expand(b.id)}>
          <span>⋯</span>
          <span>{b.lines.length} unchanged lines</span>
        </button>
      {:else}
        {#each b.lines as l, li (li)}
          <div class="line {l.kind}">
            <span class="ln">{l.old}</span>
            <span class="ln">{l.new}</span>
            <span class="sign">{l.kind === 'add' ? '+' : l.kind === 'remove' ? '−' : ''}</span>
            <span class="text" style:--hang="{l.hang}ch">{l.text || ' '}</span>
          </div>
        {/each}
      {/if}
    {/each}
  {:else}
    <div class="no-hunks">{edit.op === 'delete' ? 'File deleted.' : 'No line changes recorded.'}</div>
  {/each}
</div>

<style>
  .diff {
    font-size: var(--fs-sm);
    line-height: 20px;
    border: 1px solid var(--border);
    border-radius: var(--r);
    overflow: auto;
    background: var(--panel);
    user-select: text;
  }

  .hunk-head {
    padding: 2px var(--s3);
    background: var(--bg-sunken);
    color: var(--muted);
    border-top: 1px solid var(--divider);
    border-bottom: 1px solid var(--divider);
    font-size: var(--fs-xs);
  }

  .hunk-head:first-child {
    border-top: 0;
  }

  .line {
    display: grid;
    grid-template-columns: 44px 44px 18px minmax(0, 1fr);
  }

  .compact .line {
    grid-template-columns: 36px 36px 16px 1fr;
  }

  .ln {
    text-align: right;
    padding-right: var(--s2);
    color: var(--faint);
    font-variant-numeric: tabular-nums;
    user-select: none;
  }

  .sign {
    color: var(--muted);
    user-select: none;
    text-align: center;
  }

  /* Long lines wrap, and the continuation hangs two columns past the code's own indent. */
  .text {
    white-space: pre-wrap;
    overflow-wrap: break-word;
    tab-size: 4;
    padding: 0 var(--s4) 0 var(--hang, 2ch);
    text-indent: calc(-1 * var(--hang, 2ch));
    color: var(--text);
  }

  .line.add {
    background: var(--add-bg);
  }

  .line.add .ln {
    background: var(--add-gutter);
    color: var(--add-text);
  }

  .line.add .sign,
  .line.add .text {
    color: var(--add-text);
  }

  .line.remove {
    background: var(--del-bg);
  }

  .line.remove .ln {
    background: var(--del-gutter);
    color: var(--del-text);
  }

  .line.remove .sign,
  .line.remove .text {
    color: var(--del-text);
  }

  .gap {
    display: flex;
    align-items: center;
    gap: var(--s2);
    width: 100%;
    height: 26px;
    padding: 0 var(--s3);
    border: 0;
    border-top: 1px solid var(--divider);
    border-bottom: 1px solid var(--divider);
    background: var(--bg-sunken);
    color: var(--muted);
    font-family: var(--font-ui);
    font-size: var(--fs-xs);
    cursor: pointer;
    text-align: left;
  }

  .gap:hover {
    color: var(--text);
    background: var(--hover);
  }

  .no-hunks {
    padding: var(--s3);
    color: var(--muted);
    font-family: var(--font-ui);
  }
</style>
