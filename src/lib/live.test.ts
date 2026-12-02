import { afterEach, describe, expect, it, vi } from 'vitest';

const unlisten = { progress: vi.fn(), updated: vi.fn() };
const indexStatus = vi.fn();
vi.mock('./bindings.ts', () => ({
  commands: { indexStatus: () => indexStatus() },
  events: {
    indexProgress: { listen: async () => unlisten.progress },
    sessionUpdated: { listen: async () => unlisten.updated },
  },
}));

const { live } = await import('./live.svelte.ts');

describe('live', () => {
  afterEach(() => {
    live.stop();
    vi.useRealTimers();
    vi.clearAllMocks();
  });

  it('says why it is not watching when start fails', async () => {
    indexStatus.mockRejectedValueOnce({ message: 'index locked' });
    await live.start();
    expect(live.watching).toBe(false);
    expect(live.problem).toBe('index locked');
  });

  it('clears the problem once a start succeeds', async () => {
    indexStatus.mockRejectedValueOnce(new Error('index locked'));
    await live.start();
    live.stop();
    indexStatus.mockResolvedValueOnce({ indexing: false, done: 3, total: 3, watching: true });
    await live.start();
    expect(live.problem).toBe(null);
    expect(live.watching).toBe(true);
  });

  it('stops listening and stops its clock on stop', async () => {
    vi.useFakeTimers();
    indexStatus.mockResolvedValueOnce({ indexing: false, done: 0, total: 0, watching: true });
    await live.start();
    live.stop();
    expect(unlisten.progress).toHaveBeenCalledOnce();
    expect(unlisten.updated).toHaveBeenCalledOnce();
    expect(vi.getTimerCount()).toBe(0);
  });

  it('moves `today` to the new day at midnight', async () => {
    vi.useFakeTimers({ now: new Date(2026, 10, 3, 23, 59, 50) });
    indexStatus.mockResolvedValueOnce({ indexing: false, done: 0, total: 0, watching: true });
    await live.start();
    expect(live.today).toBe(new Date(2026, 10, 3).getTime());
    vi.advanceTimersByTime(60_000);
    expect(live.today).toBe(new Date(2026, 10, 4).getTime());
  });
});
