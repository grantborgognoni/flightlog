// @vitest-environment jsdom
import { describe, expect, it } from 'vitest';
import { keepFocusIn, Listbox } from './listbox.svelte.ts';

describe('Listbox', () => {
  it('stops at the ends, or goes round when it wraps', () => {
    const clamped = new Listbox('l', () => 3);
    clamped.move(-1);
    expect(clamped.active).toBe(0);
    clamped.move(5);
    expect(clamped.active).toBe(2);

    const round = new Listbox('r', () => 3, { wrap: true });
    round.move(-1);
    expect(round.active).toBe(2);
    round.move(1);
    expect(round.active).toBe(0);
  });

  it('names the active option on the field only while it exists', () => {
    let n = 2;
    const lb = new Listbox('l', () => n);
    lb.active = 1;
    expect(lb.field['aria-activedescendant']).toBe('l-1');
    expect(lb.option(1).id).toBe('l-1');
    n = 1;
    expect(lb.field['aria-activedescendant']).toBe(undefined);
  });

  it('can keep the active option in the view', () => {
    const view = { i: 0 };
    const lb = new Listbox('l', () => 4, { index: { get: () => view.i, set: (i) => (view.i = i) } });
    lb.move(2);
    expect(view.i).toBe(2);
    expect(lb.active).toBe(2);
  });
});

describe('keepFocusIn', () => {
  it('keeps focus in the field when the popup around it is pressed', () => {
    const field = document.createElement('input');
    const gap = document.createElement('div');
    const hold = keepFocusIn(() => field);

    const onGap = new MouseEvent('mousedown', { cancelable: true });
    Object.defineProperty(onGap, 'target', { value: gap });
    hold(onGap);
    expect(onGap.defaultPrevented).toBe(true);

    const onField = new MouseEvent('mousedown', { cancelable: true });
    Object.defineProperty(onField, 'target', { value: field });
    hold(onField);
    expect(onField.defaultPrevented).toBe(false);
  });
});
