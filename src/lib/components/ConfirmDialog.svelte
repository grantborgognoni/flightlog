<!--
  The confirm dialog that `confirmation.ask` opens. Enter runs the focused
  button, which starts on Cancel or Close; Esc or a click outside cancels.
-->
<script lang="ts">
  import { confirmation, holdRepeat } from '#lib/confirm.svelte.ts';
  import { LEVEL, keyboard } from '#lib/keyboard.svelte.ts';

  /** Cancel, or Close when the dialog only informs. */
  let first: HTMLButtonElement | undefined = $state();
  const open = $derived(confirmation.request !== null);

  $effect(() => {
    if (!open) return;
    const dispose = keyboard.register({
      id: 'confirm-dialog',
      name: 'Confirm',
      modal: true,
      level: LEVEL.overlay,
      bindings: [{ keys: ['esc'], inText: true, run: () => confirmation.settle(false) }],
    });
    const returnFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const shell = document.querySelector('.shell');
    shell?.setAttribute('inert', '');
    queueMicrotask(() => first?.focus());
    return () => {
      dispose();
      shell?.removeAttribute('inert');
      queueMicrotask(() => returnFocus?.isConnected && returnFocus.focus({ preventScroll: true }));
    };
  });
</script>

{#if confirmation.request}
  {@const req = confirmation.request}
  <div class="scrim" role="presentation" onmousedown={() => confirmation.settle(false)}></div>
  <div
    class="dialog"
    role="alertdialog"
    aria-modal="true"
    aria-labelledby="confirm-title"
    aria-describedby="confirm-body"
    tabindex="-1"
    onkeydowncapture={holdRepeat}
  >
    <h2 id="confirm-title">{req.title}</h2>
    <p id="confirm-body">{req.body}</p>
    <div class="actions">
      {#if req.action}
        <button class="btn" bind:this={first} onclick={() => confirmation.settle(false)}>Cancel</button>
        <button class="btn danger" onclick={() => confirmation.settle(true)}>{req.action}</button>
      {:else}
        <button class="btn" bind:this={first} onclick={() => confirmation.settle(false)}>Close</button>
      {/if}
    </div>
  </div>
{/if}

<style>
  .dialog {
    position: fixed;
    top: 30%;
    left: 50%;
    transform: translateX(-50%);
    width: min(420px, calc(100vw - 48px));
    padding: var(--s5);
    background: var(--raised);
    border-radius: var(--r-xl);
    box-shadow: var(--shadow-lg);
    z-index: 100;
  }

  h2 {
    margin: 0 0 var(--s2);
    font-size: var(--fs-md);
    font-weight: var(--fw-bold);
  }

  p {
    margin: 0;
    color: var(--text-2);
  }

  .actions {
    display: flex;
    justify-content: flex-end;
    gap: var(--s2);
    margin-top: var(--s5);
  }

  .danger {
    color: var(--err);
  }
</style>
