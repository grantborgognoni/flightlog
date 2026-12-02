<!-- The app's single tooltip. It measures itself and stays inside the window. -->
<script lang="ts">
  import { keyCaps } from '#lib/keyboard.svelte.ts';
  import { tipState } from '#lib/tooltip.svelte.ts';

  let el: HTMLDivElement | undefined = $state();
  let pos = $state({ left: 0, top: 0 });

  const GAP = 6;
  const EDGE = 8;

  $effect(() => {
    if (!tipState.visible || !el || !tipState.anchor) return;
    void tipState.text;
    const a = tipState.anchor;
    const w = el.offsetWidth;
    const h = el.offsetHeight;
    let left: number;
    let top: number;
    switch (tipState.placement) {
      case 'right':
        left = a.right + GAP;
        top = a.top + a.height / 2 - h / 2;
        break;
      case 'left':
        left = a.left - GAP - w;
        top = a.top + a.height / 2 - h / 2;
        break;
      case 'top':
        left = a.left + a.width / 2 - w / 2;
        top = a.top - GAP - h;
        break;
      default:
        left = a.left + a.width / 2 - w / 2;
        top = a.bottom + GAP;
    }
    // Flip below or above when there is no room, then clamp to the window.
    if (top + h > window.innerHeight - EDGE) top = a.top - GAP - h;
    if (top < EDGE) top = a.bottom + GAP;
    left = Math.max(EDGE, Math.min(window.innerWidth - EDGE - w, left));
    pos = { left, top };
  });
</script>

{#if tipState.visible}
  <div class="tooltip" role="tooltip" bind:this={el} style:left="{pos.left}px" style:top="{pos.top}px">
    <span>{tipState.text}</span>
    {#if tipState.keys}
      <span class="keys">
        {#each keyCaps(tipState.keys) as cap, i (i)}
          {#if cap === 'then'}<span class="then">then</span>{:else}<kbd>{cap}</kbd>{/if}
        {/each}
      </span>
    {/if}
  </div>
{/if}

<style>
  .tooltip {
    position: fixed;
    z-index: 200;
    display: flex;
    align-items: center;
    gap: var(--s2);
    padding: 4px 8px;
    border-radius: var(--r-sm);
    background: var(--tip-bg);
    color: var(--tip-text);
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    white-space: nowrap;
    pointer-events: none;
    box-shadow: 0 4px 12px rgb(0 0 0 / 18%);
    animation: tip-in var(--dur-fast) var(--ease);
  }

  .keys {
    display: inline-flex;
    gap: 2px;
    align-items: center;
  }

  kbd {
    background: var(--tip-kbd);
    border: 0;
    color: var(--tip-text);
    height: 16px;
    min-width: 16px;
  }

  .then {
    opacity: 0.6;
    margin: 0 2px;
  }

  @keyframes tip-in {
    from {
      opacity: 0;
    }
  }
</style>
