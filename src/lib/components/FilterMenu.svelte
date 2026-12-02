<!--
  A filter menu: a button that opens a list you can type into, with a count
  beside each value. Up and Down move, Enter picks, Esc closes and returns
  focus to the button.
-->
<script lang="ts">
  import { tick } from 'svelte';
  import { matchScore } from '#lib/fuzzy.ts';
  import { isImeKey } from '#lib/keyboard.svelte.ts';
  import { keepFocusIn, Listbox } from '#lib/listbox.svelte.ts';
  import Icon, { type IconName } from './Icon.svelte';

  export interface FilterOption {
    value: string;
    label: string;
    count?: number;
  }

  interface Props {
    label: string;
    icon: IconName;
    options: FilterOption[];
    value: string | null;
    onchange: (v: string | null) => void;
  }

  let { label, icon, options, value, onchange }: Props = $props();
  let open = $state(false);
  let query = $state('');
  let button: HTMLButtonElement | undefined = $state();
  let input: HTMLInputElement | undefined = $state();
  const id = `fm-${Math.random().toString(36).slice(2, 8)}`;

  const current = $derived(options.find((o) => o.value === value) ?? null);
  const items = $derived.by(() => {
    const all: (FilterOption & { any?: boolean })[] = [{ value: '', label: `Any ${label.toLowerCase()}`, any: true }, ...options];
    if (!query.trim()) return all;
    return all
      .map((o) => ({ o, s: matchScore(query, o.label) }))
      .filter((x) => x.s !== null)
      .sort((a, b) => (b.s ?? 0) - (a.s ?? 0))
      .map((x) => x.o);
  });

  const lb = new Listbox(id, () => items.length);

  async function toggle() {
    open = !open;
    if (open) {
      query = '';
      lb.active = Math.max(0, items.findIndex((o) => (o.value || null) === value));
      await tick();
      input?.focus();
    }
  }

  function close(refocus = true) {
    open = false;
    if (refocus) button?.focus();
  }

  function pick(o: FilterOption | undefined) {
    if (!o) return;
    onchange(o.value || null);
    close();
  }

  function onkeydown(e: KeyboardEvent) {
    e.stopPropagation();
    if (isImeKey(e)) return;
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      lb.move(1);
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      lb.move(-1);
    } else if (e.key === 'Enter') {
      e.preventDefault();
      pick(items[lb.active]);
    } else if (e.key === 'Escape') {
      e.preventDefault();
      close();
    } else if (e.key === 'Tab') {
      close(false);
    }
  }

</script>

<div class="wrap">
  <button
    bind:this={button}
    class="trigger"
    class:set={current !== null}
    aria-haspopup="listbox"
    aria-expanded={open}
    onclick={toggle}
    type="button"
  >
    <Icon name={icon} size={13} />
    {#if current}
      <span class="k">{label}</span><span class="v truncate">{current.label}</span>
    {:else}
      <span>{label}</span>
    {/if}
    <Icon name="chevronDown" size={12} />
  </button>
  {#if current}
    <button class="clear" type="button" aria-label="Clear {label.toLowerCase()} filter" onclick={() => onchange(null)}>
      <Icon name="x" size={11} stroke={2} />
    </button>
  {/if}

  {#if open}
    <div class="backdrop" role="presentation" onmousedown={() => close(false)}></div>
    <div class="menu" role="dialog" aria-label="{label} filter" tabindex="-1" onmousedown={keepFocusIn(() => input)}>
      <input
        bind:this={input}
        bind:value={query}
        oninput={() => (lb.active = 0)}
        {onkeydown}
        placeholder="Filter {label.toLowerCase()}…"
        aria-label="Filter {label.toLowerCase()}"
        {...lb.field}
      />
      <div class="list" {...lb.list} aria-label={label}>
        {#each items as o, i (o.value)}
          <div class="opt" class:active={i === lb.active} {...lb.option(i, (o.value || null) === value)} onclick={() => pick(o)}>
            <span class="tick">{#if (o.value || null) === value}<Icon name="check" size={12} stroke={2} />{/if}</span>
            <span class="truncate">{o.label}</span>
            {#if o.count !== undefined}<span class="count num">{o.count}</span>{/if}
          </div>
        {:else}
          <div class="none">No matches</div>
        {/each}
      </div>
    </div>
  {/if}
</div>

<style>
  .wrap {
    position: relative;
    display: inline-flex;
    align-items: center;
  }

  .trigger {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: var(--control-h);
    max-width: 220px;
    padding: 0 var(--s2);
    border: 1px solid transparent;
    border-radius: var(--r);
    background: transparent;
    color: var(--muted);
    font-weight: var(--fw-medium);
    cursor: pointer;
    transition: background var(--dur-fast) var(--ease);
  }

  .trigger:hover,
  .trigger[aria-expanded='true'] {
    background: var(--hover);
    color: var(--text-2);
  }

  .trigger.set {
    background: var(--accent-soft);
    color: var(--text);
    padding-right: 26px;
  }

  .k {
    color: var(--muted);
  }

  .v {
    color: var(--accent);
  }

  .clear {
    position: absolute;
    right: 4px;
    width: 18px;
    height: 18px;
    display: grid;
    place-items: center;
    border: 0;
    border-radius: var(--r-xs);
    background: transparent;
    color: var(--muted);
    cursor: pointer;
  }

  .clear:hover {
    background: var(--hover);
    color: var(--text);
  }

  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 40;
  }

  .menu {
    position: absolute;
    top: calc(100% + 4px);
    left: 0;
    z-index: 41;
    width: 240px;
    background: var(--raised);
    border-radius: var(--r-lg);
    box-shadow: var(--shadow-lg);
    overflow: hidden;
    animation: drop var(--dur-fast) var(--ease);
  }

  input {
    width: 100%;
    height: 34px;
    padding: 0 var(--s3);
    border: 0;
    border-bottom: 1px solid var(--border);
    background: transparent;
    outline: none;
    user-select: text;
  }

  .list {
    max-height: 280px;
    overflow-y: auto;
    padding: 4px;
  }

  .opt {
    display: flex;
    align-items: center;
    gap: var(--s2);
    height: 30px;
    padding: 0 var(--s2);
    border-radius: var(--r-sm);
    cursor: pointer;
    color: var(--text-2);
  }

  .opt.active {
    background: var(--hover);
    color: var(--text);
  }

  .tick {
    width: 12px;
    color: var(--accent);
    display: grid;
  }

  .count {
    margin-left: auto;
    color: var(--muted);
    font-size: var(--fs-sm);
  }

  .none {
    padding: var(--s3);
    color: var(--muted);
    text-align: center;
  }

  @keyframes drop {
    from {
      opacity: 0;
      transform: translateY(-3px);
    }
  }
</style>
