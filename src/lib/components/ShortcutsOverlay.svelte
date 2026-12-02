<!-- The "?" overlay: every shortcut that works on the current screen. -->
<script lang="ts">
  import { untrack } from 'svelte';
  import { LEVEL, keyboard, keyCaps, type Binding } from '#lib/keyboard.svelte.ts';
  import { shortcuts } from '#lib/shortcuts.svelte.ts';

  type Group = { name: string; level: number; bindings: Binding[] };
  let groups = $state<Group[]>([]);

  // The screen's own keys read first, then its panel's, then the global ones.
  const RANK: Record<number, number> = { [LEVEL.page]: 0, [LEVEL.panel]: 1 };

  /** Groups split into two columns of about equal length, in reading order. */
  const columns = $derived.by(() => {
    const ordered = [...groups].sort((a, b) => (RANK[a.level] ?? 2) - (RANK[b.level] ?? 2));
    const total = ordered.reduce((n, g) => n + g.bindings.length + 2, 0);
    const left: Group[] = [];
    const right: Group[] = [];
    let used = 0;
    for (const g of ordered) {
      if (used < total / 2) {
        left.push(g);
        used += g.bindings.length + 2;
      } else right.push(g);
    }
    return [left, right];
  });
  let dialog: HTMLDivElement | undefined = $state();

  $effect(() => {
    if (!shortcuts.open) return;
    groups = untrack(() => keyboard.groups());
    const dispose = keyboard.register({
      id: 'shortcuts-overlay',
      name: 'Shortcuts',
      modal: true,
      level: LEVEL.overlay,
      bindings: [{ keys: ['esc', '?'], inText: true, run: () => (shortcuts.open = false) }],
    });
    const returnFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const shell = document.querySelector('.shell');
    shell?.setAttribute('inert', '');
    queueMicrotask(() => dialog?.focus());
    return () => {
      dispose();
      shell?.removeAttribute('inert');
      // Focus goes back to where it was, as the palette does.
      queueMicrotask(() => returnFocus?.isConnected && returnFocus.focus({ preventScroll: true }));
    };
  });
</script>

{#if shortcuts.open}
  <div class="scrim" role="presentation" onmousedown={() => (shortcuts.open = false)}></div>
  <div class="overlay" role="dialog" aria-modal="true" aria-label="Keyboard shortcuts" tabindex="-1" bind:this={dialog}>
    <header>
      <h2>Keyboard shortcuts</h2>
      <span class="muted">Esc to close</span>
    </header>
    <div class="cols">
      {#each columns as col, colIndex (colIndex)}
        <div class="col">
          {#each col as g (g.name)}
            <section>
              <h3>{g.name}</h3>
              {#each g.bindings as b (b.keys.join())}
                <div class="row">
                  <span>{b.label}</span>
                  <span class="keys">
                    {#each b.keys.slice(0, 2) as combo, ci (combo)}
                      {#if ci > 0}<span class="or">or</span>{/if}
                      {#each keyCaps(combo) as cap, i (i)}
                        {#if cap === 'then'}<span class="or">then</span>{:else}<kbd>{cap}</kbd>{/if}
                      {/each}
                    {/each}
                  </span>
                </div>
              {/each}
            </section>
          {/each}
        </div>
      {/each}
    </div>
  </div>
{/if}

<style>
  .overlay {
    position: fixed;
    top: 50%;
    left: 50%;
    transform: translate(-50%, -50%);
    width: min(760px, calc(100vw - 48px));
    max-height: calc(100vh - 80px);
    overflow-y: auto;
    padding: var(--s5) var(--s6) var(--s6);
    background: var(--raised);
    border-radius: var(--r-xl);
    box-shadow: var(--shadow-lg);
    z-index: 100;
  }

  .overlay:focus-visible {
    outline: none;
  }

  header {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    margin-bottom: var(--s4);
  }

  h2 {
    margin: 0;
    font-size: var(--fs-md);
    font-weight: var(--fw-bold);
  }

  .cols {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--s8);
    align-items: start;
  }

  section + section {
    margin-top: var(--s5);
  }

  h3 {
    margin: 0 0 var(--s2);
    font-size: var(--fs-sm);
    font-weight: var(--fw-medium);
    color: var(--muted);
  }

  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--s4);
    min-height: 28px;
    border-bottom: 1px solid var(--divider);
  }

  .keys {
    display: inline-flex;
    gap: 3px;
    align-items: center;
    flex: none;
  }

  .or {
    color: var(--muted);
    font-size: var(--fs-xs);
    margin: 0 2px;
  }
</style>
