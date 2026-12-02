<!--
  The command palette (Cmd+K). Jumps to any screen or session, runs the
  current screen's actions, and hands any query to full-text search.
  The page behind it is inert while it is open, and focus returns to where
  it was on close.
-->
<script lang="ts">
  import { goto } from '$app/navigation';
  import { tick, untrack } from 'svelte';
  import { commands, type SessionSummary } from '#lib/bindings.ts';
  import { modelName, when } from '#lib/format.ts';
  import { matchScore } from '#lib/fuzzy.ts';
  import { LatestFor } from '#lib/feed.ts';
  import { isImeKey, keyboard, keyCaps, type Binding } from '#lib/keyboard.svelte.ts';
  import { keepFocusIn, Listbox } from '#lib/listbox.svelte.ts';
  import { live } from '#lib/live.svelte.ts';
  import { palette } from '#lib/palette.svelte.ts';
  import { deleteSessionsWithMissingLogs } from '#lib/deletion.ts';
  import { prefs } from '#lib/prefs.svelte.ts';
  import Icon, { type IconName } from './Icon.svelte';

  interface Item {
    id: string;
    group: string;
    label: string;
    detail?: string;
    icon: IconName;
    keys?: string;
    run: () => void | Promise<unknown>;
  }

  let query = $state('');
  let sessions = $state<SessionSummary[] | null>(null);
  let screenActions = $state<Item[]>([]);
  let input: HTMLInputElement | undefined = $state();
  let listEl: HTMLDivElement | undefined = $state();
  let returnFocus: HTMLElement | null = null;
  /** Drops a session list that a later opening, or a change of the reveal switch, replaced. */
  const latest = new LatestFor(() => String(prefs.reveal));

  $effect(() => {
    if (!palette.open) return;
    // Only opening and closing reruns this; nothing read inside should.
    return untrack(open);
  });

  function open() {
    query = '';
    lb.active = 0;
    sessions = null;
    returnFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    // The current screen's actions, captured before the palette takes focus.
    screenActions = keyboard
      .groups()
      .flatMap((g) => g.bindings.filter((b) => b.palette && (!b.when || b.when())).map((b) => fromBinding(b)));
    const token = latest.next();
    commands
      .listSessions(
        {
          text: null,
          project: null,
          source: null,
          outcome: null,
          model: null,
          day: null,
          since: null,
          until: null,
          sort: null,
          descending: null,
          limit: 500,
        },
        prefs.reveal,
      )
      .then((s) => latest.isCurrent(token) && (sessions = s))
      .catch(() => latest.isCurrent(token) && (sessions = []));
    const shell = document.querySelector('.shell');
    shell?.setAttribute('inert', '');
    tick().then(() => input?.focus());
    return () => {
      shell?.removeAttribute('inert');
      const target = returnFocus;
      queueMicrotask(() => target?.focus());
    };
  }

  function fromBinding(b: Binding): Item {
    return {
      id: `bind-${b.keys[0]}`,
      group: 'This screen',
      label: b.label ?? '',
      icon: 'command',
      keys: b.keys[0],
      run: () => b.run(new KeyboardEvent('keydown')),
    };
  }

  const navigation: Item[] = [
    { id: 'go-sessions', group: 'Go to', label: 'Sessions', icon: 'sessions', keys: 'g s', run: () => goto('/') },
    { id: 'go-search', group: 'Go to', label: 'Search', icon: 'search', keys: 'g /', run: () => goto('/search') },
    { id: 'go-usage', group: 'Go to', label: 'Usage', icon: 'usage', keys: 'g u', run: () => goto('/usage') },
  ];

  const settings: Item[] = [
    {
      id: 'reveal',
      group: 'Settings',
      label: 'Show or mask secrets',
      icon: 'eye',
      keys: 'shift+r',
      run: () => {
        prefs.reveal = !prefs.reveal;
      },
    },
    { id: 'theme-light', group: 'Settings', label: 'Theme: light', icon: 'sun', run: () => prefs.setTheme('light') },
    { id: 'theme-dark', group: 'Settings', label: 'Theme: dark', icon: 'moon', run: () => prefs.setTheme('dark') },
    {
      id: 'theme-system',
      group: 'Settings',
      label: 'Theme: match system',
      icon: 'monitor',
      run: () => prefs.setTheme('system'),
    },
  ];

  const indexItems: Item[] = [
    {
      id: 'delete-missing',
      group: 'Index',
      label: 'Delete sessions whose logs are gone',
      icon: 'trash',
      run: deleteSessionsWithMissingLogs,
    },
  ];

  const sessionItems = $derived(
    (sessions ?? []).map<Item>((s) => ({
      id: s.id,
      group: 'Sessions',
      label: s.title,
      detail: `${s.project} · ${modelName(s.model)} · ${when(s.started_at, live.today)}`,
      icon: s.source === 'codex' ? 'terminal' : 'assistant',
      run: () => goto(`/session?id=${encodeURIComponent(s.id)}`),
    })),
  );

  const results = $derived.by(() => {
    const q = query.trim();
    const actions = [...screenActions, ...navigation, ...settings, ...indexItems];
    if (!q) return [...actions, ...sessionItems.slice(0, 6)];
    const pick = (items: Item[]) =>
      items
        .map((it) => ({ it, s: matchScore(q, it.label) }))
        .filter((r): r is { it: Item; s: number } => r.s !== null)
        .sort((a, b) => b.s - a.s)
        .map((r) => r.it);
    const searchAll: Item = {
      id: 'search-all',
      group: 'Search',
      label: `Search all events for “${q}”`,
      icon: 'search',
      run: () => goto(`/search?q=${encodeURIComponent(q)}`),
    };
    return [...pick(actions), ...pick(sessionItems).slice(0, 20), searchAll];
  });

  const matchCount = $derived(results.filter((r) => r.id !== 'search-all').length);

  const lb = new Listbox('palette-list', () => results.length, { wrap: true });

  $effect(() => {
    void query;
    lb.active = 0;
  });

  function move(delta: number) {
    lb.move(delta);
    tick().then(() => listEl?.querySelector('[data-active="true"]')?.scrollIntoView({ block: 'nearest' }));
  }

  async function run(item: Item | undefined) {
    if (!item) return;
    palette.open = false;
    await tick();
    await item.run();
  }

  const MAC = typeof navigator !== 'undefined' && /Mac/.test(navigator.userAgent);

  function onkeydown(e: KeyboardEvent) {
    e.stopPropagation();
    if (isImeKey(e)) return;
    // The palette's own shortcut closes it: Cmd+K on a Mac, Ctrl+K elsewhere.
    const mod = MAC ? e.metaKey : e.ctrlKey && !e.metaKey;
    if (e.key === 'Escape' || (mod && e.key.toLowerCase() === 'k')) {
      e.preventDefault();
      palette.open = false;
      return;
    }
    // Ctrl+N and Ctrl+P move everywhere; Ctrl+J and Ctrl+K also do on a Mac.
    const ctrl = e.ctrlKey && !e.metaKey;
    if (e.key === 'ArrowDown' || (ctrl && (e.key === 'n' || (MAC && e.key === 'j')))) {
      e.preventDefault();
      move(1);
    } else if (e.key === 'ArrowUp' || (ctrl && (e.key === 'p' || (MAC && e.key === 'k')))) {
      e.preventDefault();
      move(-1);
    } else if (e.key === 'Enter') {
      e.preventDefault();
      // While sessions load, a typed query could still match one. Hand it
      // to search rather than run whatever happens to be first.
      if (sessions === null && query.trim()) run(results.find((r) => r.id === 'search-all'));
      else run(results[lb.active]);
    } else if (e.key === 'Tab') {
      // Focus stays in the palette.
      e.preventDefault();
    }
  }
</script>

{#if palette.open}
  <div class="scrim" role="presentation" onmousedown={() => (palette.open = false)}></div>
  <!-- A click on a part that can't take focus would drop it to the page, where the palette hears no keys. -->
  <div
    class="palette"
    role="dialog"
    aria-modal="true"
    aria-label="Command palette"
    tabindex="-1"
    onmousedown={keepFocusIn(() => input)}
  >
    <div class="field">
      <Icon name="search" />
      <input
        bind:this={input}
        bind:value={query}
        {onkeydown}
        placeholder="Jump to a session, screen or action"
        aria-label="Command"
        {...lb.field}
      />
      <kbd>Esc</kbd>
    </div>
    <div class="list" {...lb.list} bind:this={listEl} aria-label="Results">
      {#each results as item, i (item.id)}
        {#if i === 0 || results[i - 1]?.group !== item.group}
          <div class="group" role="presentation">{item.group}</div>
        {/if}
        <div class="item" {...lb.option(i)} data-active={i === lb.active} onclick={() => run(item)}>
          <span class="ic"><Icon name={item.icon} size={14} /></span>
          <span class="label truncate">{item.label}</span>
          {#if item.detail}<span class="detail truncate">{item.detail}</span>{/if}
          {#if item.keys}
            <span class="kbds">
              {#each keyCaps(item.keys) as cap, ci (ci)}
                {#if cap === 'then'}<span class="then">then</span>{:else}<kbd>{cap}</kbd>{/if}
              {/each}
            </span>
          {/if}
        </div>
      {/each}
      {#if sessions === null}
        <div class="loading"><span class="skeleton"></span><span class="skeleton short"></span></div>
      {/if}
    </div>
    <div class="foot">
      <span><kbd>↑</kbd><kbd>↓</kbd> move</span>
      <span><kbd>↵</kbd> open</span>
      <span class="spacer"></span>
      <span class="num">{query.trim() ? `${matchCount} ${matchCount === 1 ? 'match' : 'matches'}` : ''}</span>
    </div>
  </div>
{/if}

<style>
  .scrim {
    animation: fade var(--dur) var(--ease);
  }

  .palette {
    position: fixed;
    top: 14vh;
    left: 50%;
    width: min(640px, calc(100vw - 48px));
    transform: translateX(-50%);
    background: var(--raised);
    border-radius: var(--r-xl);
    box-shadow: var(--shadow-lg);
    z-index: 100;
    overflow: hidden;
    display: flex;
    flex-direction: column;
    animation: pop var(--dur) var(--ease);
  }

  .field {
    display: flex;
    align-items: center;
    gap: var(--s2);
    padding: 0 var(--s4);
    height: 50px;
    border-bottom: 1px solid var(--border);
    color: var(--muted);
  }

  .field input {
    flex: 1;
    border: 0;
    background: transparent;
    font-size: var(--fs-md);
    color: var(--text);
    outline: none;
    user-select: text;
  }

  .field input::placeholder {
    color: var(--muted);
  }

  .list {
    max-height: min(420px, 56vh);
    overflow-y: auto;
    padding: var(--s1);
  }

  .group {
    padding: var(--s2) var(--s2) var(--s0);
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    color: var(--muted);
  }

  .item {
    display: flex;
    align-items: center;
    gap: var(--s3);
    height: 34px;
    padding: 0 var(--s2);
    border-radius: var(--r);
    cursor: pointer;
    color: var(--text-2);
  }

  .item[data-active='true'] {
    background: var(--selected);
    color: var(--text);
  }

  .ic {
    display: grid;
    color: var(--muted);
    flex: none;
  }

  .item[data-active='true'] .ic {
    color: var(--accent);
  }

  .label {
    color: var(--text);
    font-weight: var(--fw-medium);
    flex: 0 1 auto;
    max-width: 58%;
  }

  .detail {
    color: var(--muted);
    font-size: var(--fs-sm);
    flex: 1 1 0;
  }

  .kbds {
    margin-left: auto;
    display: flex;
    gap: 3px;
    align-items: center;
  }

  .then {
    font-size: var(--fs-xs);
    color: var(--muted);
  }

  .loading {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: var(--s3) var(--s2);
  }

  .loading .skeleton {
    height: 10px;
    width: 70%;
  }

  .loading .short {
    width: 45%;
  }

  .foot {
    display: flex;
    align-items: center;
    gap: var(--s3);
    padding: var(--s2) var(--s4);
    border-top: 1px solid var(--border);
    color: var(--muted);
    font-size: var(--fs-xs);
    background: var(--bg-sunken);
  }

  .foot span {
    display: inline-flex;
    align-items: center;
    gap: 3px;
  }

  @keyframes fade {
    from {
      opacity: 0;
    }
  }

  @keyframes pop {
    from {
      opacity: 0;
      transform: translateX(-50%) translateY(-6px) scale(0.985);
    }
  }
</style>
