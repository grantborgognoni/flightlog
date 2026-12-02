<!--
  A bar per day, stacked by model. Hover or Left and Right pick a day; a click
  or Enter opens it.
-->
<script lang="ts" module>
  import type { DayUsage } from '#lib/bindings.ts';

  export interface ChartDay {
    /** `YYYY-MM-DD`, local time. */
    key: string;
    /** Local midnight at the start of the day. */
    start: number;
    data: DayUsage | null;
  }
</script>

<script lang="ts">
  import type { TokenTotals } from '#lib/bindings.ts';
  import { modelName, shortDate } from '#lib/format.ts';

  interface Props {
    days: ChartDay[];
    loading: boolean;
    /** What the bars measure, for screen readers. */
    label: string;
    value: (t: TokenTotals) => number;
    format: (v: number) => string;
    colorOf: (model: string) => string;
    /** Models in stacking order, bottom first. */
    order: string[];
    onopen: (day: string) => void;
  }

  let { days, loading, label, value, format, colorOf, order, onopen }: Props = $props();

  let width = $state(800);
  let chartH = $state(260);
  let hover = $state<number | null>(null);
  let focused = $state<number | null>(null);
  let chartEl: HTMLDivElement | undefined = $state();

  export function focus() {
    chartEl?.focus();
  }

  const pad = { top: 12, right: 8, bottom: 26, left: 56 };
  const max = $derived(Math.max(...days.map((d) => (d.data ? value(d.data.totals) : 0)), 0));

  function niceMax(m: number): number {
    if (m <= 0) return 1;
    const p = 10 ** Math.floor(Math.log10(m));
    // Each step divides into four round ticks.
    for (const s of [1, 1.2, 1.6, 2, 3, 4, 6, 8, 10]) if (m <= s * p) return s * p;
    return 10 * p;
  }

  const yMax = $derived(niceMax(max));
  const ticks = $derived([0, 0.25, 0.5, 0.75, 1].map((t) => t * yMax));
  const plotW = $derived(Math.max(100, width - pad.left - pad.right));
  const step = $derived(days.length ? plotW / days.length : 0);
  const barW = $derived(Math.max(3, Math.min(30, step * 0.64)));
  const y = (v: number) => pad.top + (chartH - pad.top - pad.bottom) * (1 - v / yMax);
  const labelEvery = $derived(Math.max(1, Math.ceil(days.length / 8)));

  function segments(d: ChartDay) {
    if (!d.data) return [];
    let acc = 0;
    // Each model sits at the same height every day.
    const models = [...d.data.by_model].sort((a, b) => order.indexOf(a.name) - order.indexOf(b.name));
    return models
      .map((m) => {
        const v = value(m.totals);
        const seg = { name: m.name, v, y0: y(acc), y1: y(acc + v) };
        acc += v;
        return seg;
      })
      .filter((s) => s.v > 0);
  }

  /** A bar segment. Only the top of the bar is rounded. */
  function segPath(x: number, w: number, top: number, bottom: number, round: boolean): string {
    const h = bottom - top;
    if (h <= 0) return '';
    const r = round ? Math.min(3, w / 2, h) : 0;
    return `M${x},${bottom}V${top + r}Q${x},${top} ${x + r},${top}H${x + w - r}Q${x + w},${top} ${x + w},${top + r}V${bottom}Z`;
  }

  const shown = $derived(hover ?? focused);
  const hovered = $derived(shown !== null ? days[shown] : null);

  function onKey(e: KeyboardEvent) {
    if (!days.length) return;
    if (e.key === 'ArrowRight' || e.key === 'ArrowLeft') {
      e.preventDefault();
      e.stopPropagation();
      const at = focused ?? days.length - 1;
      focused = Math.max(0, Math.min(days.length - 1, at + (e.key === 'ArrowRight' ? 1 : -1)));
    } else if (e.key === 'Enter' && focused !== null && days[focused]?.data) {
      e.preventDefault();
      e.stopPropagation();
      onopen(days[focused]!.key);
    }
  }
</script>

<div
  class="chart"
  bind:clientWidth={width}
  bind:clientHeight={chartH}
  bind:this={chartEl}
  role="slider"
  tabindex="0"
  aria-label="{label}. Left and Right move between days; Enter opens that day's sessions."
  aria-valuemin={0}
  aria-valuemax={Math.max(0, days.length - 1)}
  aria-valuenow={focused ?? days.length - 1}
  aria-valuetext={hovered ? `${shortDate(hovered.start)}: ${format(hovered.data ? value(hovered.data.totals) : 0)}` : undefined}
  onkeydown={onKey}
  onfocus={() => (focused ??= days.length - 1)}
  onblur={() => (focused = null)}
>
  {#if loading}
    <div class="skeleton fill"></div>
  {:else if days.length === 0}
    <div class="empty-state"><p>No usage in this range.</p></div>
  {:else}
    <svg {width} height={chartH} onmouseleave={() => (hover = null)} role="presentation">
      {#each ticks as t, i (i)}
        <line class="grid" class:base={i === 0} x1={pad.left} x2={width - pad.right} y1={y(t)} y2={y(t)} />
        <text class="axis" x={pad.left - 8} y={y(t) + 3.5} text-anchor="end">{format(t)}</text>
      {/each}
      {#each days as d, i (d.key)}
        {@const x = pad.left + i * step + (step - barW) / 2}
        {@const segs = segments(d)}
        <g class="col" class:dim={shown !== null && shown !== i}>
          {#each segs as s, si (s.name)}
            <path d={segPath(x, barW, s.y1, s.y0, si === segs.length - 1)} fill={colorOf(s.name)} />
          {/each}
        </g>
        {#if focused === i}
          <rect class="focus-ring" x={x - 3} y={pad.top - 3} width={barW + 6} height={chartH - pad.top - pad.bottom + 6} rx="4" />
        {/if}
        {#if i % labelEvery === 0}
          <text class="axis" x={x + barW / 2} y={chartH - 8} text-anchor="middle">{shortDate(d.start)}</text>
        {/if}
        <rect
          class="hit"
          class:clickable={!!d.data}
          x={pad.left + i * step}
          y={pad.top}
          width={step}
          height={chartH - pad.top - pad.bottom}
          role="presentation"
          onmouseenter={() => (hover = i)}
          onclick={() => d.data && onopen(d.key)}
        />
      {/each}
    </svg>
    {#if hovered}
      {@const hx = pad.left + (shown ?? 0) * step + step / 2}
      <div class="tip" style:left="{Math.min(Math.max(hx, 120), width - 120)}px">
        <div class="tip-head">{shortDate(hovered.start)}<span class="num">{format(hovered.data ? value(hovered.data.totals) : 0)}</span></div>
        {#each [...(hovered.data?.by_model ?? [])].sort((a, b) => value(b.totals) - value(a.totals)) as m (m.name)}
          <div class="tip-row">
            <span class="sw" style:background={colorOf(m.name)}></span><span class="truncate">{modelName(m.name)}</span>
            <span class="num">{format(value(m.totals))}</span>
          </div>
        {:else}
          <div class="tip-row muted">No sessions</div>
        {/each}
        {#if hovered.data}<div class="tip-foot">Click or press Enter for that day's sessions</div>{/if}
      </div>
    {/if}
  {/if}
</div>

<style>
  /* A fixed height keeps the axis labels inside the card. */
  .chart {
    position: relative;
    height: 280px;
    border-radius: var(--r);
  }

  .chart:focus-visible {
    outline-offset: 4px;
  }

  .fill {
    height: 100%;
    min-height: 240px;
  }

  svg {
    position: absolute;
    inset: 0;
    display: block;
    overflow: visible;
  }

  .grid {
    stroke: var(--divider);
    stroke-width: 1;
  }

  .grid.base {
    stroke: var(--border-strong);
  }

  .axis {
    fill: var(--muted);
    font-size: 11px;
    font-family: var(--font-ui);
    font-variant-numeric: tabular-nums;
  }

  .col {
    transition: opacity var(--dur-fast) var(--ease);
  }

  .col.dim {
    opacity: 0.45;
  }

  .focus-ring {
    fill: none;
    stroke: var(--accent);
    stroke-width: 2;
  }

  .hit {
    fill: transparent;
  }

  .hit.clickable {
    cursor: pointer;
  }

  .tip {
    position: absolute;
    top: 0;
    transform: translateX(-50%);
    min-width: 220px;
    padding: var(--s2) var(--s3);
    border-radius: var(--r);
    background: var(--raised);
    box-shadow: var(--shadow-lg);
    font-size: var(--fs-sm);
    pointer-events: none;
    z-index: 5;
  }

  .tip-head {
    display: flex;
    justify-content: space-between;
    font-weight: var(--fw-bold);
    margin-bottom: 4px;
  }

  .tip-row {
    display: flex;
    align-items: center;
    gap: var(--s2);
    color: var(--text-2);
  }

  .tip-row .num {
    margin-left: auto;
    color: var(--text);
  }

  .tip-foot {
    margin-top: 6px;
    font-size: var(--fs-xs);
    color: var(--muted);
  }
</style>
