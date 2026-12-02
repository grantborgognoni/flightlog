// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { comboOf, isActivatable, isImeKey, isTextEntry, keyboard, keyCaps, LEVEL, SEQUENCE_MS } from './keyboard.svelte.ts';

function press(key: string, init: KeyboardEventInit = {}, target: EventTarget = document.body) {
  const e = new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...init });
  Object.defineProperty(e, 'target', { value: target });
  return keyboard.handle(e);
}

describe('isTextEntry', () => {
  it('counts text fields, textareas and editable content as typing', () => {
    for (const type of ['text', 'search', 'email', 'url', 'password', 'number']) {
      const input = document.createElement('input');
      input.type = type;
      expect(isTextEntry(input)).toBe(true);
    }
    expect(isTextEntry(document.createElement('textarea'))).toBe(true);
    const div = document.createElement('div');
    div.contentEditable = 'true';
    // jsdom doesn't compute isContentEditable. Set it as a browser would.
    Object.defineProperty(div, 'isContentEditable', { value: true });
    expect(isTextEntry(div)).toBe(true);
  });

  it('does not count checkboxes, radios, selects or buttons', () => {
    for (const type of ['checkbox', 'radio', 'range']) {
      const input = document.createElement('input');
      input.type = type;
      expect(isTextEntry(input)).toBe(false);
    }
    expect(isTextEntry(document.createElement('select'))).toBe(false);
    expect(isTextEntry(document.createElement('button'))).toBe(false);
    expect(isTextEntry(null)).toBe(false);
  });
});

describe('isActivatable', () => {
  it('counts buttons, links, checkboxes, selects and option-like roles', () => {
    const link = document.createElement('a');
    link.href = '#x';
    const box = document.createElement('input');
    box.type = 'checkbox';
    const radio = document.createElement('input');
    radio.type = 'radio';
    const roles = ['option', 'radio', 'tab'].map((r) => {
      const d = document.createElement('div');
      d.setAttribute('role', r);
      return d;
    });
    for (const el of [document.createElement('button'), link, box, radio, document.createElement('select'), ...roles]) {
      expect(isActivatable(el)).toBe(true);
    }
  });

  it('does not count text fields, plain links, list containers or the page', () => {
    const listbox = document.createElement('div');
    listbox.setAttribute('role', 'listbox');
    for (const el of [document.createElement('input'), document.createElement('a'), listbox, document.body]) {
      expect(isActivatable(el)).toBe(false);
    }
  });
});

describe('comboOf', () => {
  const k = (key: string, mods: Partial<KeyboardEvent> = {}) =>
    comboOf({ key, metaKey: false, ctrlKey: false, altKey: false, shiftKey: false, ...mods });
  it('lowercases letters and names modifiers', () => {
    expect(k('J')).toBe('j');
    expect(k('G', { shiftKey: true })).toBe('shift+g');
    expect(k('k', { metaKey: true })).toBe('mod+k');
    expect(k('k', { ctrlKey: true })).toBe('mod+k');
  });
  it('keeps shift inside printable symbols', () => {
    expect(k('?', { shiftKey: true })).toBe('?');
    expect(k(' ', { shiftKey: true })).toBe('shift+space');
    expect(k('Escape')).toBe('esc');
  });
  it('renders key caps', () => {
    expect(keyCaps('shift+g')).toEqual(['⇧', 'g']);
    expect(keyCaps('g g')).toEqual(['g', 'then', 'g']);
  });
});

describe('dispatcher', () => {
  let dispose: (() => void)[] = [];
  afterEach(() => {
    dispose.forEach((d) => d());
    dispose = [];
  });

  it('ignores plain keys while typing, unless the binding allows it', () => {
    const j = vi.fn();
    const enter = vi.fn();
    dispose.push(
      keyboard.register({
        id: 't',
        name: 'Test',
        bindings: [
          { keys: ['j'], run: j },
          { keys: ['enter'], inText: true, run: enter },
        ],
      }),
    );
    const input = document.createElement('input');
    expect(press('j', {}, input)).toBe(false);
    expect(j).not.toHaveBeenCalled();
    expect(press('Enter', {}, input)).toBe(true);
    expect(enter).toHaveBeenCalledOnce();

    // A focused checkbox or select is not typing.
    const box = document.createElement('input');
    box.type = 'checkbox';
    expect(press('j', {}, box)).toBe(true);
    expect(press('j', {}, document.createElement('select'))).toBe(true);
    expect(j).toHaveBeenCalledTimes(2);
  });

  it('runs two-key sequences', () => {
    const top = vi.fn();
    dispose.push(keyboard.register({ id: 's', name: 'Seq', bindings: [{ keys: ['g g'], run: top }] }));
    expect(press('g')).toBe(true);
    expect(top).not.toHaveBeenCalled();
    expect(press('g')).toBe(true);
    expect(top).toHaveBeenCalledOnce();
  });

  it('tries the newest scope first, and a modal scope hides the rest', () => {
    const page = vi.fn();
    const overlay = vi.fn();
    dispose.push(
      keyboard.register({ id: 'page', name: 'Page', bindings: [{ keys: ['j', 'k'], label: 'Move', run: page }] }),
    );
    dispose.push(
      keyboard.register({
        id: 'overlay',
        name: 'Overlay',
        modal: true,
        bindings: [{ keys: ['j'], label: 'Next', run: overlay }],
      }),
    );
    press('j');
    expect(overlay).toHaveBeenCalledOnce();

    // A key only the page binds is swallowed. The page under the overlay stays still.
    const k = new KeyboardEvent('keydown', { key: 'k', cancelable: true });
    Object.defineProperty(k, 'target', { value: document.body });
    expect(keyboard.handle(k)).toBe(false);
    expect(k.defaultPrevented).toBe(true);
    expect(page).not.toHaveBeenCalled();
    expect(keyboard.groups().map((g) => g.name)).toEqual(['Overlay']);
  });

  it('drops a sequence that is not finished in time', () => {
    vi.useFakeTimers();
    try {
      const top = vi.fn();
      dispose.push(keyboard.register({ id: 's', name: 'Seq', bindings: [{ keys: ['g g'], run: top }] }));
      // Just inside the window, the second key finishes the sequence.
      expect(press('g')).toBe(true);
      vi.advanceTimersByTime(SEQUENCE_MS - 1);
      expect(press('g')).toBe(true);
      expect(top).toHaveBeenCalledOnce();
      top.mockClear();

      // At the window's end, it starts a new one.
      expect(press('g')).toBe(true);
      vi.advanceTimersByTime(SEQUENCE_MS);
      expect(press('g')).toBe(true);
      expect(top).not.toHaveBeenCalled();
      // The second press started a new sequence, which a third press finishes.
      expect(press('g')).toBe(true);
      expect(top).toHaveBeenCalledOnce();
    } finally {
      vi.useRealTimers();
    }
  });

  it('runs a single-key binding at once, even when a sequence starts with the same key', () => {
    const single = vi.fn();
    const seq = vi.fn();
    dispose.push(
      keyboard.register({
        id: 'shadow',
        name: 'Shadow',
        bindings: [
          { keys: ['g'], run: single },
          { keys: ['g g'], run: seq },
        ],
      }),
    );
    expect(press('g')).toBe(true);
    expect(press('g')).toBe(true);
    expect(single).toHaveBeenCalledTimes(2);
    expect(seq).not.toHaveBeenCalled();
  });

  it('replaces a scope registered again under the same id', () => {
    const first = vi.fn();
    const second = vi.fn();
    const disposeFirst = keyboard.register({ id: 'same', name: 'Same', bindings: [{ keys: ['z'], run: first }] });
    dispose.push(keyboard.register({ id: 'same', name: 'Same', bindings: [{ keys: ['z'], run: second }] }));
    expect(keyboard.scopes.filter((s) => s.id === 'same')).toHaveLength(1);
    press('z');
    expect(first).not.toHaveBeenCalled();
    expect(second).toHaveBeenCalledOnce();
    // Disposing the replaced registration leaves the new one in place.
    disposeFirst();
    press('z');
    expect(second).toHaveBeenCalledTimes(2);
  });

  it('ignores keys that belong to an input method', () => {
    const enter = vi.fn();
    dispose.push(keyboard.register({ id: 'ime', name: 'IME', bindings: [{ keys: ['enter', 'j'], run: enter }] }));
    expect(press('Enter', { isComposing: true })).toBe(false);
    expect(press('Enter', { keyCode: 229 })).toBe(false);
    expect(enter).not.toHaveBeenCalled();
    expect(press('j')).toBe(true);
    expect(enter).toHaveBeenCalledOnce();
  });

  it('does not start a sequence while typing', () => {
    const top = vi.fn();
    dispose.push(keyboard.register({ id: 's', name: 'Seq', bindings: [{ keys: ['g g'], run: top }] }));
    expect(press('g', {}, document.createElement('input'))).toBe(false);
    // The first g went into the field. This one starts a sequence rather than finishing one.
    expect(press('g')).toBe(true);
    expect(top).not.toHaveBeenCalled();
    expect(press('g')).toBe(true);
    expect(top).toHaveBeenCalledOnce();
  });
});

describe('isImeKey', () => {
  const key = (init: KeyboardEventInit) => new KeyboardEvent('keydown', { key: 'Enter', ...init });

  it('counts composing keys and the 229 key code', () => {
    expect(isImeKey(key({ isComposing: true }))).toBe(true);
    expect(isImeKey(key({ keyCode: 229 }))).toBe(true);
    expect(isImeKey(key({}))).toBe(false);
  });

  it('counts the Enter that WebKit sends just after a composition ends', () => {
    // A clock far in the past: the composition must not leak into later tests.
    vi.useFakeTimers({ now: 0 });
    try {
      window.dispatchEvent(new CompositionEvent('compositionend', { data: '日本' }));
      expect(isImeKey(key({}))).toBe(true);
      vi.advanceTimersByTime(500);
      expect(isImeKey(key({}))).toBe(false);
    } finally {
      vi.useRealTimers();
    }
  });
});

describe('focused controls', () => {
  let dispose: (() => void)[] = [];
  afterEach(() => {
    dispose.forEach((d) => d());
    dispose = [];
  });

  it('leaves Enter and Space to a focused button, link, checkbox or option', () => {
    const open = vi.fn();
    const scroll = vi.fn();
    dispose.push(
      keyboard.register({
        id: 'list',
        name: 'List',
        bindings: [
          { keys: ['enter'], run: open },
          { keys: ['space'], run: scroll },
        ],
      }),
    );
    const option = document.createElement('div');
    option.setAttribute('role', 'option');
    const link = document.createElement('a');
    link.href = '/x';
    const box = document.createElement('input');
    box.type = 'checkbox';
    for (const el of [document.createElement('button'), link, box, option]) {
      const enter = new KeyboardEvent('keydown', { key: 'Enter', cancelable: true });
      Object.defineProperty(enter, 'target', { value: el });
      expect(keyboard.handle(enter)).toBe(false);
      expect(enter.defaultPrevented).toBe(false);
      const space = new KeyboardEvent('keydown', { key: ' ', cancelable: true });
      Object.defineProperty(space, 'target', { value: el });
      expect(keyboard.handle(space)).toBe(false);
      expect(space.defaultPrevented).toBe(false);
    }
    expect(open).not.toHaveBeenCalled();
    expect(scroll).not.toHaveBeenCalled();

    // On the list itself, the keys still work.
    expect(press('Enter')).toBe(true);
    expect(press(' ')).toBe(true);
    expect(open).toHaveBeenCalledOnce();
    expect(scroll).toHaveBeenCalledOnce();
  });

  it('never takes Tab', () => {
    const tab = vi.fn();
    dispose.push(keyboard.register({ id: 'tab', name: 'Tab', bindings: [{ keys: ['tab'], run: tab }] }));
    const e = new KeyboardEvent('keydown', { key: 'Tab', cancelable: true });
    expect(keyboard.handle(e)).toBe(false);
    expect(e.defaultPrevented).toBe(false);
    expect(tab).not.toHaveBeenCalled();
  });

  it('lets a page binding win over a global one, whatever registered first', () => {
    const page = vi.fn();
    const global = vi.fn();
    dispose.push(keyboard.register({ id: 'page', name: 'Page', bindings: [{ keys: ['/'], label: 'Filter', run: page }] }));
    dispose.push(
      keyboard.register({ id: 'global', name: 'Global', level: LEVEL.global, bindings: [{ keys: ['/'], label: 'Search', run: global }] }),
    );
    press('/');
    expect(page).toHaveBeenCalledOnce();
    expect(global).not.toHaveBeenCalled();
    // The overlay lists only the binding that would run.
    expect(keyboard.groups().map((g) => g.name)).toEqual(['Page']);
  });

  it('leaves switched-off bindings out of the overlay', () => {
    dispose.push(
      keyboard.register({
        id: 'off',
        name: 'Off',
        bindings: [
          { keys: ['x'], label: 'Shown', run: () => {} },
          { keys: ['y'], label: 'Hidden', when: () => false, run: () => {} },
        ],
      }),
    );
    expect(keyboard.groups()[0]!.bindings.map((b) => b.label)).toEqual(['Shown']);
  });
});

describe('scope lifecycle', () => {
  it('removes a scope when its registration is disposed', () => {
    const dispose = keyboard.register({ id: 'temp', name: 'Temp', bindings: [{ keys: ['z'], label: 'Zed', run: () => {} }] });
    expect(keyboard.scopes.some((s) => s.id === 'temp')).toBe(true);
    dispose();
    expect(keyboard.scopes.some((s) => s.id === 'temp')).toBe(false);
  });
});
