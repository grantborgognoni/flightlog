<script lang="ts">
  import '../app.css';
  import { onMount } from 'svelte';
  import { afterNavigate, beforeNavigate, goto } from '$app/navigation';
  import { page } from '$app/state';
  import { commands } from '#lib/bindings.ts';
  import CommandPalette from '#lib/components/CommandPalette.svelte';
  import ConfirmDialog from '#lib/components/ConfirmDialog.svelte';
  import Icon, { type IconName } from '#lib/components/Icon.svelte';
  import Logo from '#lib/components/Logo.svelte';
  import ShortcutsOverlay from '#lib/components/ShortcutsOverlay.svelte';
  import Tooltip from '#lib/components/Tooltip.svelte';
  import { errorText } from '#lib/errors.ts';
  import { count } from '#lib/format.ts';
  import { keyboard, LEVEL, useKeys } from '#lib/keyboard.svelte.ts';
  import { isMac, mod } from '#lib/keys.ts';
  import { live } from '#lib/live.svelte.ts';
  import { discardQuery, flushQuery, recordNavigation, replaceNext } from '#lib/nav.svelte.ts';
  import { palette } from '#lib/palette.svelte.ts';
  import { applyTheme, prefs } from '#lib/prefs.svelte.ts';
  import { shortcuts } from '#lib/shortcuts.svelte.ts';
  import { tip } from '#lib/tooltip.svelte.ts';

  let { children } = $props();

  onMount(() => {
    applyTheme(prefs.theme);
    boot().catch((e) => live.fail(errorText(e)));
    return () => live.stop();
  });

  async function boot() {
    const info = await commands.appInfo();
    // The macOS window is translucent behind the sidebar (see tauri.macos.conf.json).
    if (isMac) document.documentElement.classList.add('vibrant');
    if (info.launch.theme) prefs.setTheme(info.launch.theme, false);
    await live.start();
    if (info.launch.route) {
      replaceNext();
      await goto(info.launch.route, { replaceState: true });
    }
  }

  // Every real navigation mounts a fresh page, even within one route. A
  // page then reads its state from the URL once. A new route mounts its
  // page anyway: only a navigation within one route bumps the key. Shallow URL
  // updates don't count.
  let navKey = $state(0);
  // View state lands on the page it belongs to. Back and Forward have
  // already left that page. Their pending writes are dropped.
  beforeNavigate(({ type }) => (type === 'popstate' ? discardQuery() : flushQuery()));
  afterNavigate((n) => {
    const { type, from, to } = n;
    recordNavigation(type, from?.url ?? null, to?.url ?? null, n.type === 'popstate' ? n.delta : undefined);
    if (from && to && from.route.id === to.route.id) navKey++;
  });

  const nav: { href: string; label: string; icon: IconName; keys: string }[] = [
    { href: '/', label: 'Sessions', icon: 'sessions', keys: 'g s' },
    { href: '/search', label: 'Search', icon: 'search', keys: 'g /' },
    { href: '/usage', label: 'Usage', icon: 'usage', keys: 'g u' },
  ];

  function active(href: string): boolean {
    const path = page.url.pathname;
    if (href === '/') return path === '/' || path.startsWith('/session');
    return path.startsWith(href);
  }

  useKeys({
    id: 'global',
    name: 'Anywhere',
    level: LEVEL.global,
    bindings: [
      { keys: ['mod+k'], label: 'Command palette', inText: true, run: () => palette.toggle() },
      { keys: ['?'], label: 'Keyboard shortcuts', run: () => (shortcuts.open = true) },
      { keys: ['g s'], label: 'Go to Sessions', run: () => goto('/') },
      { keys: ['g /'], label: 'Go to Search', run: () => goto('/search') },
      { keys: ['g u'], label: 'Go to Usage', run: () => goto('/usage') },
      { keys: ['/'], label: 'Search', run: () => goto('/search') },
      {
        keys: ['shift+r'],
        label: 'Show or mask secrets',
        run: () => {
          prefs.reveal = !prefs.reveal;
        },
      },
    ],
  });

  function onkeydown(e: KeyboardEvent) {
    // The palette handles its own keys.
    if (palette.open) return;
    keyboard.handle(e);
  }
</script>

<svelte:window {onkeydown} />

<div class="shell">
  <aside class="sidebar">
    <div class="brand" data-tauri-drag-region class:mac={isMac}>
      <Logo size={20} />
      <span class="name" data-tauri-drag-region>Flightlog</span>
    </div>

    <div class="rail">
      <button class="jump" onclick={() => palette.toggle()} use:tip={{ text: 'Command palette', keys: 'mod+k', placement: 'right' }}>
        <Icon name="search" size={14} />
        <span>Jump to…</span>
        <span class="kbds"><kbd>{mod}</kbd><kbd>K</kbd></span>
      </button>

      <nav aria-label="Main">
        {#each nav as item (item.href)}
          <a
            href={item.href}
            class:active={active(item.href)}
            aria-current={active(item.href) ? 'page' : undefined}
            aria-keyshortcuts={item.keys.toUpperCase()}
          >
            <Icon name={item.icon} />
            <span>{item.label}</span>
            <!-- The shortcut shows in place on hover, not in a tooltip over the page. -->
            <span class="nav-keys" aria-hidden="true">
              {#each item.keys.split(' ') as k, i (i)}{#if i > 0}<span class="then">then</span>{/if}<kbd>{k}</kbd>{/each}
            </span>
          </a>
        {/each}
      </nav>
    </div>

    <div class="foot">
      <button
        class="secrets"
        class:on={prefs.reveal}
        onclick={() => (prefs.reveal = !prefs.reveal)}
        aria-pressed={prefs.reveal}
        use:tip={{ text: prefs.reveal ? 'Mask likely secrets' : 'Show masked secrets', keys: 'shift+r', placement: 'right' }}
      >
        <Icon name={prefs.reveal ? 'eye' : 'eyeOff'} size={15} />
        <span>{prefs.reveal ? 'Secrets shown' : 'Secrets masked'}</span>
      </button>
      <div class="state">
        {#if live.indexing}
          <span class="dot pulse indexing"></span>
          <span class="num">Indexing {count(live.done)} of {count(live.total)}</span>
        {:else}
          <span class="dot" class:ok={live.watching} class:err={live.problem !== null}></span>
          {#if live.problem}
            <span class="truncate" use:tip={{ text: live.problem, placement: 'right' }}>Not watching: {live.problem}</span>
          {:else}
            <span>{live.watching ? 'Watching' : 'Not watching'} · local only</span>
          {/if}
        {/if}
      </div>
    </div>
  </aside>

  <main>
    <!-- A different session is a fresh page, not the old one with new data. -->
    {#key navKey}
      {@render children()}
    {/key}
  </main>
</div>

<CommandPalette />
<ShortcutsOverlay />
<ConfirmDialog />
<Tooltip />

<style>
  .shell {
    display: grid;
    grid-template-columns: 216px 1fr;
    height: 100vh;
  }

  .sidebar {
    display: flex;
    flex-direction: column;
    background: var(--sidebar);
    min-height: 0;
    border-right: 1px solid var(--border);
  }

  /* The brand row matches the page header row. On macOS it starts after
     the window buttons, which sit in the same row. */
  .brand {
    display: flex;
    align-items: center;
    gap: var(--s2);
    height: var(--header-h);
    padding: 0 var(--s4);
    flex: none;
    color: var(--text);
  }

  .brand.mac {
    padding-left: 84px;
  }

  .name {
    font-weight: var(--fw-bold);
    font-size: var(--fs-base);
    letter-spacing: -0.01em;
  }

  .rail {
    display: flex;
    flex-direction: column;
    gap: var(--s3);
    padding: 0 var(--s2);
  }

  .jump {
    display: flex;
    align-items: center;
    gap: var(--s2);
    height: var(--control-h);
    padding: 0 var(--s1) 0 var(--s2);
    border-radius: var(--r);
    border: 1px solid var(--border);
    background: var(--panel);
    color: var(--muted);
    cursor: pointer;
    box-shadow: var(--shadow-sm);
    transition: border-color var(--dur-fast) var(--ease);
  }

  .jump:hover {
    border-color: var(--border-strong);
    color: var(--text-2);
  }

  .jump .kbds {
    margin-left: auto;
    display: flex;
    gap: 2px;
  }

  nav {
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  nav a {
    display: flex;
    align-items: center;
    gap: 10px;
    height: 30px;
    padding: 0 var(--s2);
    border-radius: var(--r);
    color: var(--text-2);
    font-weight: var(--fw-medium);
    transition:
      background var(--dur-fast) var(--ease),
      color var(--dur-fast) var(--ease);
  }

  nav a:hover {
    background: var(--hover);
    color: var(--text);
  }

  .nav-keys {
    margin-left: auto;
    display: inline-flex;
    align-items: center;
    gap: 3px;
    font-size: var(--fs-xs);
    color: var(--muted);
    opacity: 0;
    transition: opacity var(--dur-fast) var(--ease);
  }

  .then {
    font-weight: var(--fw-regular, 400);
  }

  nav a:hover .nav-keys,
  nav a:focus-visible .nav-keys,
  nav a:global([data-force-focus]) .nav-keys {
    opacity: 1;
  }

  nav a.active {
    background: var(--active);
    color: var(--text);
  }

  nav a.active :global(.icon) {
    color: var(--accent);
  }

  .foot {
    margin-top: auto;
    display: flex;
    flex-direction: column;
    gap: var(--s2);
    padding: var(--s2);
  }

  .secrets {
    display: flex;
    align-items: center;
    gap: var(--s2);
    height: 30px;
    padding: 0 var(--s2);
    border: 0;
    border-radius: var(--r);
    background: transparent;
    color: var(--text-2);
    cursor: pointer;
    font-weight: var(--fw-medium);
    transition: background var(--dur-fast) var(--ease);
  }

  .secrets:hover {
    background: var(--hover);
  }

  .secrets.on {
    background: var(--warn-soft);
    color: var(--warn);
  }

  .state {
    display: flex;
    align-items: center;
    gap: var(--s2);
    padding: var(--s2) var(--s2) 0;
    border-top: 1px solid var(--border);
    font-size: var(--fs-xs);
    color: var(--muted);
  }

  .dot {
    color: var(--faint);
  }

  .dot.ok {
    color: var(--ok);
  }

  .dot.indexing {
    color: var(--accent);
  }

  .dot.err {
    color: var(--err);
  }

  main {
    min-width: 0;
    min-height: 0;
    overflow: hidden;
    background: var(--bg);
  }
</style>
