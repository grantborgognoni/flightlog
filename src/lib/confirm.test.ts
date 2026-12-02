import { describe, expect, it, vi } from 'vitest';
import { confirmation, holdRepeat } from './confirm.svelte.ts';

describe('confirmation', () => {
  it('resolves to the choice and closes', async () => {
    const asked = confirmation.ask({ title: 'Delete?', body: 'Sure?', action: 'Delete' });
    expect(confirmation.request?.title).toBe('Delete?');
    confirmation.settle(true);
    expect(await asked).toBe(true);
    expect(confirmation.request).toBeNull();
  });

  it('cancels an open request when a new one is asked', async () => {
    const first = confirmation.ask({ title: 'First', body: '' });
    const second = confirmation.ask({ title: 'Second', body: '' });
    expect(await first).toBe(false);
    expect(confirmation.request?.title).toBe('Second');
    confirmation.settle(false);
    expect(await second).toBe(false);
  });
});

describe('holdRepeat', () => {
  it('swallows a held key, so a key held from before the dialog opened confirms nothing', () => {
    const held = { repeat: true, preventDefault: vi.fn(), stopPropagation: vi.fn() };
    holdRepeat(held);
    expect(held.preventDefault).toHaveBeenCalled();
    expect(held.stopPropagation).toHaveBeenCalled();

    const fresh = { repeat: false, preventDefault: vi.fn(), stopPropagation: vi.fn() };
    holdRepeat(fresh);
    expect(fresh.preventDefault).not.toHaveBeenCalled();
  });
});
