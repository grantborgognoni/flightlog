// A text field that drives a list of options, as in the command palette,
// the filter menus and Search. Focus stays in the field. Options are
// reached through `aria-activedescendant` on the field and never take focus
// themselves, so a press on an option must not move focus either. Elements
// that take an `option` spread need no key handlers of their own.

import type { HTMLAttributes, HTMLInputAttributes } from 'svelte/elements';

export interface ListboxOptions {
  /** Moving past either end goes round to the other. Otherwise it stops. */
  wrap?: boolean;
  /** Where the active option lives, when the view keeps it elsewhere. By default the listbox keeps it. */
  index?: { get: () => number; set: (i: number) => void };
}

export class Listbox {
  private own = $state(0);

  /**
   * `id` is the list element's id, and the prefix of its options' ids.
   * `size` returns the number of options.
   */
  constructor(
    readonly id: string,
    private size: () => number,
    private options: ListboxOptions = {},
  ) {}

  /** The index of the active option. */
  get active(): number {
    return this.options.index ? this.options.index.get() : this.own;
  }

  set active(i: number) {
    if (this.options.index) this.options.index.set(i);
    else this.own = i;
  }

  /** The id of option `i`. */
  optionId(i: number): string {
    return `${this.id}-${i}`;
  }

  /** The active option's id, or undefined when there is none. */
  get activeId(): string | undefined {
    const i = this.active;
    return i >= 0 && i < this.size() ? this.optionId(i) : undefined;
  }

  /** Moves the active option by `delta`. */
  move(delta: number) {
    const n = this.size();
    if (n === 0) return;
    const i = this.active + delta;
    this.active = this.options.wrap ? (i + n) % n : Math.max(0, Math.min(n - 1, i));
  }

  /** Attributes for the text field. */
  get field(): HTMLInputAttributes {
    return {
      role: 'combobox',
      'aria-expanded': true,
      'aria-controls': this.id,
      'aria-activedescendant': this.activeId,
      autocomplete: 'off',
      spellcheck: false,
    };
  }

  /** Attributes for the list element. */
  get list(): HTMLAttributes<HTMLElement> {
    return { id: this.id, role: 'listbox' };
  }

  /**
   * Attributes for option `i`. `selected` defaults to being the active
   * option. The pointer makes an option active only when it moves, not
   * when the list scrolls under it.
   */
  option(i: number, selected = i === this.active): HTMLAttributes<HTMLElement> {
    return {
      id: this.optionId(i),
      role: 'option',
      'aria-selected': selected,
      onmousemove: (e) => {
        if (e.movementX || e.movementY) this.active = i;
      },
      onmousedown: (e) => e.preventDefault(),
    };
  }
}

/**
 * A mousedown handler for the popup that holds the field. A press anywhere
 * in it but the field leaves focus in the field, where the popup hears keys.
 */
export function keepFocusIn(field: () => HTMLElement | undefined): (e: MouseEvent) => void {
  return (e) => {
    if (e.target !== field()) e.preventDefault();
  };
}
