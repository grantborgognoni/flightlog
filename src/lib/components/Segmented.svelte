<!--
  A segmented control: one Tab stop, Left and Right move between options,
  as a radio group does.
-->
<script lang="ts" generics="T extends string | number">
  import { tip } from '#lib/tooltip.svelte.ts';
  import Icon, { type IconName } from './Icon.svelte';

  interface Option {
    value: T;
    label: string;
    icon?: IconName;
    count?: number;
    countTone?: 'err';
    tip?: string;
    keys?: string;
  }

  interface Props {
    options: Option[];
    value: T;
    label: string;
    onchange: (v: T) => void;
  }

  let { options, value, label, onchange }: Props = $props();
  let group: HTMLDivElement | undefined = $state();

  function onkeydown(e: KeyboardEvent) {
    if (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') return;
    e.preventDefault();
    e.stopPropagation();
    const i = options.findIndex((o) => o.value === value);
    const next = options[(i + (e.key === 'ArrowRight' ? 1 : -1) + options.length) % options.length];
    if (!next) return;
    onchange(next.value);
    queueMicrotask(() => group?.querySelector<HTMLButtonElement>('[aria-checked="true"]')?.focus());
  }
</script>

<div class="segmented" role="radiogroup" aria-label={label} bind:this={group} {onkeydown} tabindex="-1">
  {#each options as o (o.value)}
    <button
      type="button"
      role="radio"
      aria-checked={o.value === value}
      tabindex={o.value === value ? 0 : -1}
      class:on={o.value === value}
      onclick={() => onchange(o.value)}
      use:tip={{ text: o.tip ?? o.label, keys: o.keys }}
    >
      {#if o.icon}<Icon name={o.icon} size={13} />{/if}
      {#if o.label}<span>{o.label}</span>{/if}
      {#if o.count !== undefined}<span class="count num" class:err={o.countTone === 'err' && o.count > 0}>{o.count}</span>{/if}
    </button>
  {/each}
</div>

<style>
  .segmented {
    display: inline-flex;
    padding: 2px;
    gap: 2px;
    background: var(--bg-sunken);
    border: 1px solid var(--border);
    border-radius: var(--r);
  }

  button {
    height: 22px;
    padding: 0 var(--s2);
    border: 0;
    background: transparent;
    border-radius: var(--r-sm);
    color: var(--text-2);
    cursor: pointer;
    font-size: var(--fs-sm);
    font-weight: var(--fw-medium);
    display: inline-flex;
    align-items: center;
    gap: 5px;
    transition:
      background var(--dur-fast) var(--ease),
      color var(--dur-fast) var(--ease);
  }

  button:hover {
    color: var(--text);
  }

  button.on {
    background: var(--raised);
    color: var(--text);
    box-shadow: var(--shadow-sm), 0 0 0 1px var(--border);
  }

  .count {
    color: var(--muted);
    font-weight: var(--fw-normal);
  }

  .count.err {
    color: var(--err);
  }
</style>
