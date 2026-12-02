// One tooltip for the whole app, placed beside the element it describes and
// kept inside the window. Elements opt in with `use:tip`.

import type { Action } from 'svelte/action';

export interface TipOptions {
  text: string;
  /** A shortcut combo, such as "g u" or "shift+r", shown as key caps. */
  keys?: string;
  placement?: 'bottom' | 'right' | 'top' | 'left';
}

class TipState {
  visible = $state(false);
  text = $state('');
  keys = $state<string | undefined>(undefined);
  x = $state(0);
  y = $state(0);
  placement = $state<'bottom' | 'right' | 'top' | 'left'>('bottom');
  anchor: DOMRect | null = null;
}

export const tipState = new TipState();

const DELAY_MS = 450;
let timer: ReturnType<typeof setTimeout> | null = null;

function show(node: HTMLElement, opts: TipOptions) {
  tipState.text = opts.text;
  tipState.keys = opts.keys;
  tipState.placement = opts.placement ?? 'bottom';
  tipState.anchor = node.getBoundingClientRect();
  tipState.visible = true;
}

function hide() {
  if (timer) clearTimeout(timer);
  timer = null;
  tipState.visible = false;
}

export const tip: Action<HTMLElement, TipOptions> = (node, initial) => {
  let opts = initial;
  const enter = () => {
    if (timer) clearTimeout(timer);
    timer = setTimeout(() => show(node, opts), DELAY_MS);
  };
  const focus = () => {
    if (node.matches(':focus-visible')) show(node, opts);
  };
  node.addEventListener('mouseenter', enter);
  node.addEventListener('mouseleave', hide);
  node.addEventListener('focus', focus);
  node.addEventListener('blur', hide);
  node.addEventListener('mousedown', hide);
  if (!node.getAttribute('aria-label') && !node.textContent?.trim()) node.setAttribute('aria-label', opts.text);
  return {
    update(next: TipOptions) {
      opts = next;
    },
    destroy() {
      hide();
      node.removeEventListener('mouseenter', enter);
      node.removeEventListener('mouseleave', hide);
      node.removeEventListener('focus', focus);
      node.removeEventListener('blur', hide);
      node.removeEventListener('mousedown', hide);
    },
  };
};

if (typeof window !== 'undefined') {
  window.addEventListener('keydown', hide, true);
  window.addEventListener('scroll', hide, true);
}
