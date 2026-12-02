<script lang="ts">
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import { untrack } from 'svelte';
  import { commands, type NamedUsage, type TokenTotals, type UsageReport } from '#lib/bindings.ts';
  import Icon from '#lib/components/Icon.svelte';
  import Segmented from '#lib/components/Segmented.svelte';
  import StackedBars, { type ChartDay } from '#lib/components/StackedBars.svelte';
  import * as f from '#lib/format.ts';
  import { useKeys } from '#lib/keyboard.svelte.ts';
  import { live } from '#lib/live.svelte.ts';
  import { setQuery } from '#lib/nav.svelte.ts';
  import { addDays, dayKey, rangeStart, startOfDay } from '#lib/days.ts';
  import { errorText } from '#lib/errors.ts';
  import { Latest } from '#lib/feed.ts';
  import { keysOf, oneOf } from '#lib/params.ts';

  /** Days back from today, or 0 for all time. */
  const RANGES = { '7': 7, '30': 30, '90': 90, '0': 0 } as const;
  type Range = (typeof RANGES)[keyof typeof RANGES];
  type Metric = 'cost' | 'tokens';

  const q = page.url.searchParams;
  let range = $state<Range>(RANGES[oneOf(q.get('range'), keysOf(RANGES), '30')]);
  let metric = $state<Metric>(oneOf(q.get('measure'), ['cost', 'tokens'] as const, 'cost'));
  /** The last report that loaded, and the range it covers. */
  let loaded = $state<{ range: Range; report: UsageReport } | null>(null);
  /** The report for the range on screen. Another range's report never shows under this one. */
  const report = $derived(loaded?.range === range ? loaded.report : null);
  /** Models by all-time cost. A model keeps its color slot across ranges. */
  let order = $state<string[]>([]);
  let error = $state<string | null>(null);
  let chart: StackedBars | undefined = $state();

  // Reload on a range change, at midnight, and at most once a second while
  // logs change. A response for a range that is no longer selected is dropped.
  const latest = new Latest();
  $effect(() => {
    void live.settled;
    const today = live.today;
    const r = range;
    const token = latest.next();
    const known = untrack(() => order);
    commands
      .usageReport(rangeStart(r, today))
      .then(async (a) => {
        // The all-time report is fetched again only when a model has no color slot yet.
        const fresh = a.by_model.some((m) => !known.includes(m.name));
        const all = fresh ? (r === 0 ? a : await commands.usageReport(null)) : null;
        if (!latest.isLatest(token)) return;
        if (all) order = all.by_model.map((m) => m.name);
        loaded = { range: r, report: a };
        error = null;
      })
      .catch((e) => latest.isLatest(token) && (error = errorText(e)));
  });

  $effect(() => {
    setQuery({ range: range === 30 ? null : range, measure: metric === 'cost' ? null : metric });
  });

  const SERIES = ['var(--series-1)', 'var(--series-2)', 'var(--series-3)', 'var(--series-4)', 'var(--series-5)'];

  function colorOf(model: string): string {
    const i = order.indexOf(model);
    return i >= 0 && i < SERIES.length ? SERIES[i]! : 'var(--series-other)';
  }

  const value = (t: TokenTotals) => (metric === 'cost' ? (t.cost_usd ?? 0) : f.totalTokens(t));
  const fmt = (v: number) => (metric === 'cost' ? f.cost(v) : f.tokens(v));

  /** Every day in the range, including days with no sessions. */
  const days = $derived.by((): ChartDay[] => {
    if (!report) return [];
    const byDay = new Map(report.days.map((d) => [d.day, d]));
    const first = report.days[0]?.day;
    if (!first) return [];
    const end = Date.now();
    const start = rangeStart(range, end) ?? startOfDay(new Date(`${first}T00:00:00`).getTime());
    const out = [];
    for (let d = start; d <= end; d = addDays(d, 1)) {
      const key = dayKey(d);
      out.push({ key, start: d, data: byDay.get(key) ?? null });
    }
    return out;
  });

  const sessionsCount = $derived(report ? report.by_project.reduce((a, p) => a + p.sessions, 0) : 0);

  function share(n: NamedUsage, list: NamedUsage[]): number {
    const sum = list.reduce((a, x) => a + value(x.totals), 0);
    return sum > 0 ? value(n.totals) / sum : 0;
  }

  /** Opens Sessions filtered to what was clicked, within the range on screen. */
  function openSessions(params: Record<string, string>) {
    const scoped = { ...params };
    const since = rangeStart(range);
    if (since !== null && !params.day) scoped.since = String(since);
    goto(`/?${new URLSearchParams(scoped)}`);
  }

  useKeys({
    id: 'usage',
    name: 'Usage',
    bindings: [
      { keys: ['1'], label: 'Last 7 days', palette: true, run: () => (range = 7) },
      { keys: ['2'], label: 'Last 30 days', palette: true, run: () => (range = 30) },
      { keys: ['3'], label: 'Last 90 days', palette: true, run: () => (range = 90) },
      { keys: ['4'], label: 'All time', palette: true, run: () => (range = 0) },
      { keys: ['m'], label: 'Switch between cost and tokens', palette: true, run: () => (metric = metric === 'cost' ? 'tokens' : 'cost') },
      { keys: ['c'], label: 'Focus the chart', run: () => chart?.focus() },
    ],
  });
</script>

<div class="page">
  <header class="page-head" data-tauri-drag-region>
    <h1>Usage</h1>
    <span class="spacer" data-tauri-drag-region></span>
    <Segmented
      label="Measure"
      value={metric}
      onchange={(v) => (metric = v)}
      options={[
        { value: 'cost', label: 'Cost', keys: 'm' },
        { value: 'tokens', label: 'Tokens', keys: 'm' },
      ]}
    />
    <Segmented
      label="Range"
      value={range}
      onchange={(v) => (range = v)}
      options={[
        { value: 7, label: '7 days', keys: '1' },
        { value: 30, label: '30 days', keys: '2' },
        { value: 90, label: '90 days', keys: '3' },
        { value: 0, label: 'All time', keys: '4' },
      ]}
    />
  </header>

  <div class="scroll">
    {#if error}
      <div class="error-banner"><Icon name="alert" size={14} />{error}</div>
    {/if}

    <div class="kpis">
      <div class="kpi">
        <span class="k-label">Estimated cost</span>
        {#if report}<span class="k-value num">{f.cost(report.totals.cost_usd)}</span>{:else}<span class="skeleton kv"></span>{/if}
        <span class="k-sub">Prices as of {report?.prices_as_of ?? '…'}</span>
      </div>
      <div class="kpi">
        <span class="k-label">Tokens, including cache</span>
        {#if report}<span class="k-value num">{f.tokens(f.totalTokens(report.totals))}</span>{:else}<span class="skeleton kv"></span>{/if}
        <span class="k-sub num">
          {#if report}{f.tokens(report.totals.cache_read)} cached · {f.tokens(report.totals.cache_write)} written · {f.tokens(report.totals.output)} out{/if}
        </span>
      </div>
      <div class="kpi">
        <span class="k-label">Cache hit share</span>
        {#if report}<span class="k-value num">{f.percent(report.cache_hit_share)}</span>{:else}<span class="skeleton kv"></span>{/if}
        <span class="k-sub">of prompt tokens read from cache</span>
      </div>
      <div class="kpi">
        <span class="k-label">Sessions</span>
        {#if report}<span class="k-value num">{f.count(sessionsCount)}</span>{:else}<span class="skeleton kv"></span>{/if}
        <span class="k-sub">{report ? `${report.by_project.length} projects` : ''}</span>
      </div>
    </div>

    <section class="card chart-card">
      <div class="card-head">
        <h2>{metric === 'cost' ? 'Estimated cost' : 'Tokens'} per day</h2>
        <div class="legend">
          {#each (report?.by_model ?? []).slice(0, 6) as m (m.name)}
            <span class="lg" title={m.name}><span class="sw" style:background={colorOf(m.name)}></span>{f.modelName(m.name)}</span>
          {/each}
        </div>
      </div>
      <StackedBars
        bind:this={chart}
        {days}
        loading={!report}
        label="{metric === 'cost' ? 'Estimated cost' : 'Tokens'} per day"
        {value}
        format={fmt}
        {colorOf}
        {order}
        onopen={(day) => openSessions({ day })}
      />
    </section>

    <div class="tables">
      {#each [{ title: 'By project', rows: report?.by_project ?? [], kind: 'project' }, { title: 'By model', rows: report?.by_model ?? [], kind: 'model' }] as t (t.title)}
        <section class="card">
          <div class="card-head"><h2>{t.title}</h2></div>
          <div class="tbl">
            <div class="tr th">
              <span>Name</span><span class="r">Sessions</span><span class="r">Tokens</span><span class="r">Cache hit</span>
              <span class="r">Est. cost</span><span>Share</span>
            </div>
            {#each t.rows as n (n.name)}
              {@const sh = share(n, t.rows)}
              <button
                class="tr link"
                onclick={() => openSessions(t.kind === 'model' ? { model: n.name } : { project: f.projectParam(n.name) })}
                title="Show these sessions"
              >
                <span class="name truncate" title={n.name}>
                  {#if t.kind === 'model'}<span class="sw" style:background={colorOf(n.name)}></span>{f.modelName(n.name)}{:else}{n.name || 'unknown'}{/if}
                </span>
                <span class="r num muted">{n.sessions}</span>
                <span class="r num">{f.tokens(f.totalTokens(n.totals))}</span>
                <span class="r num muted">{f.percent(n.totals.cache_read / Math.max(1, n.totals.input + n.totals.cache_read + n.totals.cache_write))}</span>
                <span class="r num strong">{f.cost(n.totals.cost_usd)}</span>
                <span class="share" title="{f.percent(sh)} of the {metric === 'cost' ? 'estimated cost' : 'tokens'}">
                  <span class="bar"><span style:width="{sh < 0.005 ? 0 : Math.max(sh * 100, 2)}%"></span></span>
                  <span class="num muted">{f.percent(sh)}</span>
                </span>
              </button>
            {:else}
              {#if report}
                <div class="tr muted"><span>No usage in this range.</span></div>
              {:else}
                {#each Array(3) as _, i (i)}<div class="tr"><span class="skeleton" style:height="10px" style:width="60%"></span></div>{/each}
              {/if}
            {/each}
          </div>
        </section>
      {/each}
    </div>

    <p class="note">Share is each row's part of the {metric === 'cost' ? 'estimated cost' : 'tokens'} in this range.</p>

    {#if report && report.unpriced_models.length > 0}
      <p class="foot muted">No price for {report.unpriced_models.join(', ')}. Their tokens are counted but add nothing to the cost.</p>
    {/if}
    <p class="foot muted">
      Cost is an estimate. Logs record tokens, not charges, so Flightlog multiplies them by the prices in <code>prices.toml</code>
      (as of {report?.prices_as_of ?? '…'}). Plans with included usage pay differently.
    </p>
  </div>
</div>

<style>
  .scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 0 var(--s4) var(--s6);
    display: flex;
    flex-direction: column;
    gap: var(--s4);
  }

  .kpis {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    border-top: 1px solid var(--border);
    border-bottom: 1px solid var(--border);
    flex: none;
  }

  .kpi {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: var(--s3) var(--s4);
    min-width: 0;
  }

  .kpi + .kpi {
    border-left: 1px solid var(--border);
  }

  .k-label {
    color: var(--muted);
    font-size: var(--fs-sm);
    font-weight: var(--fw-medium);
  }

  .k-value {
    font-size: var(--fs-xl);
    font-weight: var(--fw-bold);
    letter-spacing: -0.02em;
    line-height: 1.2;
  }

  .k-sub {
    color: var(--muted);
    font-size: var(--fs-xs);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .kv {
    height: 28px;
    width: 60%;
    margin: 3px 0;
  }

  .card {
    border: 1px solid var(--border);
    border-radius: var(--r-lg);
    background: var(--panel);
    box-shadow: var(--shadow-sm);
    padding: var(--s3) var(--s4) var(--s4);
    min-width: 0;
  }

  .chart-card {
    flex: none;
    display: flex;
    flex-direction: column;
  }

  .card-head {
    display: flex;
    align-items: center;
    gap: var(--s3);
    margin-bottom: var(--s2);
  }

  .card-head h2 {
    margin: 0;
    font-size: var(--fs-base);
    font-weight: var(--fw-bold);
  }

  .legend {
    margin-left: auto;
    display: flex;
    flex-wrap: wrap;
    gap: var(--s1) var(--s3);
    font-size: var(--fs-xs);
    color: var(--text-2);
  }

  .lg {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }

  .tables {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--s4);
    align-items: stretch;
    flex: none;
  }

  .tbl {
    display: flex;
    flex-direction: column;
  }

  .tr {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 60px 64px 64px 72px 96px;
    gap: var(--s2);
    align-items: center;
    height: 34px;
    padding: 0 var(--s2);
    border: 0;
    border-bottom: 1px solid var(--divider);
    background: transparent;
    font-size: var(--fs-sm);
    text-align: left;
    color: inherit;
  }

  .tr.link {
    cursor: pointer;
    border-radius: var(--r-xs);
  }

  .share {
    display: flex;
    align-items: center;
    gap: var(--s2);
    font-size: var(--fs-xs);
  }

  .bar {
    flex: 1;
    height: 6px;
    border-radius: 3px;
    background: var(--bg-sunken);
    overflow: hidden;
  }

  .bar span {
    display: block;
    height: 100%;
    border-radius: 3px;
    background: var(--muted);
  }

  .share .num {
    width: 4ch;
    text-align: right;
  }

  .tr.link:hover {
    background-color: var(--hover);
  }

  .tr:last-child {
    border-bottom: 0;
  }

  .th {
    height: 28px;
    color: var(--muted);
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    border-bottom-color: var(--border);
  }

  .name {
    display: flex;
    align-items: center;
    gap: var(--s2);
    font-weight: var(--fw-medium);
  }

  .r {
    text-align: right;
  }

  .strong {
    font-weight: var(--fw-medium);
  }

  .note {
    margin: var(--s2) 0 0;
    font-size: var(--fs-xs);
    color: var(--muted);
  }

  .foot {
    margin: 0;
    font-size: var(--fs-xs);
    max-width: 760px;
  }
</style>
