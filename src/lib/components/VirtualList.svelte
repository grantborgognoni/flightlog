<!--
  A fixed-row-height virtual list. Only the rows in view, plus a small
  overscan, are in the DOM.
  The list is one Tab stop: a listbox whose active row is announced through
  aria-activedescendant.
-->
<script lang="ts" generics="T">
  import type { Snippet } from 'svelte';
  import { renderedIndexes } from '#lib/virtual.ts';

  interface Props {
    items: T[];
    rowHeight: number;
    row: Snippet<[T, number]>;
    key: (item: T) => string | number;
    /** The key of the selected row. */
    activeKey?: string | number | null;
    label: string;
    idPrefix: string;
    overscan?: number;
    initialScroll?: number;
    onscroll?: (top: number, atEnd: boolean) => void;
  }

  let {
    items,
    rowHeight,
    row,
    key,
    activeKey = null,
    label,
    idPrefix,
    overscan = 12,
    initialScroll = 0,
    onscroll,
  }: Props = $props();

  let viewport: HTMLDivElement | undefined = $state();
  let scrollTop = $state(0);
  let height = $state(0);

  const activeIndex = $derived(activeKey === null ? -1 : items.findIndex((item) => key(item) === activeKey));
  const visible = $derived(
    renderedIndexes({ count: items.length, rowHeight, scrollTop, height, overscan, active: activeIndex }).map((index) => ({
      item: items[index]!,
      index,
    })),
  );

  $effect(() => {
    if (!viewport) return;
    const el = viewport;
    const ro = new ResizeObserver(() => (height = el.clientHeight));
    ro.observe(el);
    height = el.clientHeight;
    if (initialScroll > 0) {
      el.scrollTop = initialScroll;
      scrollTop = el.scrollTop;
    }
    return () => ro.disconnect();
  });

  function handleScroll() {
    if (!viewport) return;
    scrollTop = viewport.scrollTop;
    onscroll?.(scrollTop, isAtEnd());
  }

  /** Scrolls the row into view, keeping a row of context where possible. */
  export function scrollToIndex(index: number, align: 'nearest' | 'center' = 'nearest') {
    if (!viewport || index < 0) return;
    const top = index * rowHeight;
    const bottom = top + rowHeight;
    if (align === 'center') {
      viewport.scrollTop = Math.max(0, top - viewport.clientHeight / 2 + rowHeight / 2);
    } else if (top < viewport.scrollTop + rowHeight) {
      viewport.scrollTop = Math.max(0, top - rowHeight);
    } else if (bottom > viewport.scrollTop + viewport.clientHeight - rowHeight) {
      viewport.scrollTop = bottom - viewport.clientHeight + rowHeight;
    }
    // Render the new rows now: a window that isn't painting sends no scroll event.
    handleScroll();
  }

  export function scrollToEnd() {
    if (!viewport) return;
    viewport.scrollTop = viewport.scrollHeight;
    handleScroll();
  }

  export function scrollToTop() {
    if (!viewport) return;
    viewport.scrollTop = 0;
    handleScroll();
  }

  export function isAtEnd(): boolean {
    if (!viewport) return true;
    return viewport.scrollTop + viewport.clientHeight >= viewport.scrollHeight - rowHeight;
  }

  export function focus() {
    viewport?.focus();
  }
</script>

<div
  class="viewport"
  bind:this={viewport}
  onscroll={handleScroll}
  role="listbox"
  tabindex="0"
  aria-label={label}
  aria-activedescendant={activeKey !== null ? `${idPrefix}-${activeKey}` : undefined}
>
  <div class="spacer" style:height="{items.length * rowHeight}px">
    {#each visible as v (key(v.item))}
      <div
        class="slot"
        role="option"
        id="{idPrefix}-{key(v.item)}"
        aria-selected={key(v.item) === activeKey}
        style:transform="translateY({v.index * rowHeight}px)"
        style:height="{rowHeight}px"
      >
        {@render row(v.item, v.index)}
      </div>
    {/each}
  </div>
</div>

<style>
  .viewport {
    height: 100%;
    overflow-y: auto;
    overflow-x: hidden;
    position: relative;
    contain: strict;
  }

  .viewport:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
    border-radius: 0;
  }

  .spacer {
    position: relative;
    width: 100%;
  }

  .slot {
    position: absolute;
    top: 0;
    left: 0;
    right: 0;
  }
</style>
