import { untrack } from 'svelte';
import { isMac, mod } from './keys.ts';

// One keyboard dispatcher for the whole app.
//
// Screens register a scope with their bindings while they are mounted. A key
// press tries scopes by level, highest first: an overlay wins over a panel,
// a panel over its page, and a page over the global keys. Within a level the
// newest scope goes first. The same bindings feed the "?" overlay and the
// command palette.

export interface Binding {
  /** Key combos, such as "j", "shift+g", "mod+k" or the sequence "g g". */
  keys: string[];
  /** What the key does, for the "?" overlay and the palette. Unlabelled keys are hidden. */
  label?: string;
  /** Runs even while typing in a text field. */
  inText?: boolean;
  /** Offered in the command palette under the screen's name. */
  palette?: boolean;
  when?: () => boolean;
  run: (e: KeyboardEvent) => void;
}

export interface Scope {
  id: string;
  /** Shown as the group name in the overlay and the palette. */
  name: string;
  bindings: Binding[];
  /** A modal scope swallows keys it doesn't bind. */
  modal?: boolean;
  /** Which scopes win a key both bind. Defaults to `LEVEL.page`. */
  level?: number;
}

/** Scope levels, lowest first. */
export const LEVEL = { global: 0, page: 10, panel: 20, overlay: 100 } as const;

const TEXT_INPUT_TYPES = new Set(['text', 'search', 'email', 'url', 'password', 'number', 'tel', '']);

/** True when keys typed now are text: text inputs, textareas and editable content. */
export function isTextEntry(el: EventTarget | null): boolean {
  if (!(el instanceof HTMLElement)) return false;
  if (el.isContentEditable) return true;
  if (el instanceof HTMLTextAreaElement) return true;
  if (el instanceof HTMLInputElement) return TEXT_INPUT_TYPES.has(el.type);
  return false;
}

const ACTIVATABLE_ROLES = new Set(['button', 'option', 'radio', 'tab', 'checkbox', 'switch', 'menuitem', 'menuitemradio', 'link']);

/** True when Enter or Space on this element activates it. The page must leave those keys alone. */
export function isActivatable(el: EventTarget | null): boolean {
  if (!(el instanceof HTMLElement)) return false;
  const role = el.getAttribute('role');
  if (role) return ACTIVATABLE_ROLES.has(role);
  if (el instanceof HTMLButtonElement || el instanceof HTMLSelectElement || el.tagName === 'SUMMARY') return true;
  if (el instanceof HTMLAnchorElement) return el.hasAttribute('href');
  if (el instanceof HTMLInputElement) return ['checkbox', 'radio', 'button', 'submit', 'reset', 'file', 'color'].includes(el.type);
  return false;
}

/** How long after a composition ends a key press still counts as part of it. */
const COMPOSITION_TAIL_MS = 100;
let compositionEndedAt = -Infinity;
if (typeof window !== 'undefined') {
  window.addEventListener('compositionend', () => (compositionEndedAt = Date.now()), true);
}

/**
 * True when a key press belongs to an input method, such as the Enter that
 * picks a Japanese or Chinese candidate. WebKit on macOS sends that Enter
 * just after `compositionend`, with `isComposing` already false.
 */
export function isImeKey(e: KeyboardEvent): boolean {
  return e.isComposing || e.keyCode === 229 || Date.now() - compositionEndedAt < COMPOSITION_TAIL_MS;
}

const NAMES: Record<string, string> = {
  ' ': 'space',
  Escape: 'esc',
  Enter: 'enter',
  ArrowUp: 'up',
  ArrowDown: 'down',
  ArrowLeft: 'left',
  ArrowRight: 'right',
  Tab: 'tab',
  Backspace: 'backspace',
};

/** A key press as a combo string, such as "j", "shift+g", "mod+k" or "?". */
export function comboOf(e: Pick<KeyboardEvent, 'key' | 'metaKey' | 'ctrlKey' | 'altKey' | 'shiftKey'>): string {
  const named = NAMES[e.key];
  const base = named ?? e.key.toLowerCase();
  const parts: string[] = [];
  if (e.metaKey || e.ctrlKey) parts.push('mod');
  if (e.altKey) parts.push('alt');
  // Shift is part of the key for printable symbols such as "?".
  const printableSymbol = !named && e.key.length === 1 && e.key.toLowerCase() === e.key.toUpperCase();
  if (e.shiftKey && !printableSymbol) parts.push('shift');
  parts.push(base);
  return parts.join('+');
}

/** How a combo reads on screen: "shift+g" becomes ["⇧", "g"]. */
export function keyCaps(combo: string): string[] {
  return combo.split(' ').flatMap((chord, i) => {
    const caps = chord.split('+').map((k) => {
      switch (k) {
        case 'mod':
          return mod;
        case 'shift':
          return '⇧';
        case 'alt':
          return isMac ? '⌥' : 'Alt';
        case 'up':
          return '↑';
        case 'down':
          return '↓';
        case 'left':
          return '←';
        case 'right':
          return '→';
        case 'enter':
          return '↵';
        case 'esc':
          return 'Esc';
        case 'space':
          return 'Space';
        case 'tab':
          return 'Tab';
        case 'backspace':
          return isMac ? '⌫' : 'Backspace';
        default:
          return k;
      }
    });
    return i > 0 ? ['then', ...caps] : caps;
  });
}

/** How long a key that starts a sequence waits for the next one. */
export const SEQUENCE_MS = 900;

class Keyboard {
  // Raw: stored scopes keep their identity (a deep proxy would not be `===` the original).
  scopes = $state.raw<Scope[]>([]);
  private pending: string | null = null;
  private pendingTimer: ReturnType<typeof setTimeout> | null = null;

  register(scope: Scope): () => void {
    // Untracked: an effect that registers a scope must not rerun every
    // time another scope comes or goes.
    untrack(() => {
      this.scopes = [...this.scopes.filter((s) => s.id !== scope.id), scope];
    });
    return () =>
      untrack(() => {
        this.scopes = this.scopes.filter((s) => s !== scope);
      });
  }

  /** Scopes a key press can reach, in the order it tries them. */
  private active(): Scope[] {
    const byLevel = this.scopes
      .map((s, i) => ({ s, i }))
      .sort((a, b) => (b.s.level ?? LEVEL.page) - (a.s.level ?? LEVEL.page) || b.i - a.i)
      .map((x) => x.s);
    const modal = byLevel.findIndex((s) => s.modal);
    return modal === -1 ? byLevel : byLevel.slice(0, modal + 1);
  }

  /** Bindings in the order a key press tries them. */
  private ordered(): Binding[] {
    return this.active().flatMap((s) => s.bindings);
  }

  /** Handles a key press. Returns true when a binding ran. */
  handle(e: KeyboardEvent): boolean {
    if (isImeKey(e)) return false;
    // Tab always moves focus.
    if (e.key === 'Tab') return false;
    const typing = isTextEntry(e.target);
    const combo = comboOf(e);
    // A focused button, link, checkbox or option keeps Enter and Space.
    if ((combo === 'enter' || combo === 'space') && isActivatable(e.target)) {
      this.clearPending();
      return false;
    }
    const candidates = this.pending ? [`${this.pending} ${combo}`, combo] : [combo];
    const bindings = this.ordered().filter((b) => (!typing || b.inText) && (!b.when || b.when()));
    for (const c of candidates) {
      const hit = bindings.find((b) => b.keys.includes(c));
      if (hit) {
        this.clearPending();
        e.preventDefault();
        hit.run(e);
        return true;
      }
    }
    // A key that starts a sequence waits for the next one.
    if (!typing && bindings.some((b) => b.keys.some((k) => k.startsWith(`${combo} `)))) {
      this.clearPending();
      this.pending = combo;
      this.pendingTimer = setTimeout(() => this.clearPending(), SEQUENCE_MS);
      e.preventDefault();
      return true;
    }
    this.clearPending();
    if (this.active().some((s) => s.modal) && !typing) e.preventDefault();
    return false;
  }

  private clearPending() {
    this.pending = null;
    if (this.pendingTimer) clearTimeout(this.pendingTimer);
    this.pendingTimer = null;
  }

  /**
   * Labelled bindings that a key press would reach now, top scope first.
   * A binding that is switched off, or whose keys a higher scope takes, is left out.
   */
  groups(): { name: string; level: number; bindings: Binding[] }[] {
    const out: { name: string; level: number; bindings: Binding[] }[] = [];
    const taken = new Set<string>();
    for (const s of this.active()) {
      const live = s.bindings.filter((b) => !b.when || b.when());
      const shown = live.filter((b) => b.label && b.keys.some((k) => !taken.has(k)));
      for (const b of live) b.keys.forEach((k) => taken.add(k));
      if (shown.length) out.push({ name: s.name, level: s.level ?? LEVEL.page, bindings: shown });
    }
    return out;
  }
}

export const keyboard = new Keyboard();

/** Registers a scope for the life of the calling component. Call it during setup. */
export function useKeys(scope: Scope | (() => Scope)) {
  $effect(() => keyboard.register(typeof scope === 'function' ? scope() : scope));
}
