import { beforeEach, describe, expect, it, vi } from 'vitest';

const page = { state: {}, url: new URL('http://localhost/') };
const goto = vi.fn(async () => {});
const replaceNext = vi.fn();
const refresh = vi.fn();
const commands = {
  deleteSession: vi.fn(async () => ({})),
  sessionsWithMissingLogs: vi.fn(async () => ['a', 'b']),
  deleteSessionsWithMissingLogs: vi.fn(async () => ({})),
};

vi.mock('$app/navigation', () => ({ goto }));
vi.mock('$app/state', () => ({ page }));
vi.mock('./bindings.ts', () => ({ commands }));
vi.mock('./nav.svelte.ts', () => ({ replaceNext }));
vi.mock('./live.svelte.ts', () => ({ live: { refresh } }));

const { confirmation } = await import('./confirm.svelte.ts');
const { deleteSession, deleteSessionsWithMissingLogs } = await import('./deletion.ts');

/** Runs a deletion and confirms its dialog. */
async function confirmed(run: () => Promise<void>) {
  const done = run();
  await vi.waitFor(() => expect(confirmation.request?.action).toBeTruthy());
  confirmation.settle(true);
  await done;
}

describe('deleting sessions', () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it('leaves the open session when it was deleted, replacing its history entry', async () => {
    page.url = new URL('http://localhost/session?id=a&seq=4');
    await confirmed(() => deleteSession('a', 'Fix the build'));
    expect(replaceNext).toHaveBeenCalledOnce();
    expect(goto).toHaveBeenCalledWith('/', { replaceState: true });
  });

  it('refreshes in place when the screen on show was not deleted', async () => {
    page.url = new URL('http://localhost/?project=web&outcome=errored');
    await confirmed(deleteSessionsWithMissingLogs);
    expect(refresh).toHaveBeenCalled();
    expect(goto).not.toHaveBeenCalled();

    page.url = new URL('http://localhost/session?id=c');
    await confirmed(deleteSessionsWithMissingLogs);
    expect(goto).not.toHaveBeenCalled();
  });

  it('leaves the open session when it is among those whose logs are gone', async () => {
    page.url = new URL('http://localhost/session?id=b');
    await confirmed(deleteSessionsWithMissingLogs);
    expect(replaceNext).toHaveBeenCalledOnce();
    expect(goto).toHaveBeenCalledWith('/', { replaceState: true });
  });
});
