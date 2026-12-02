// Deleting sessions from the index, each behind a confirm step. Afterwards
// the screen on show reloads in place, unless it showed a deleted session:
// then the app goes to the Sessions list.

import { goto } from '$app/navigation';
import { page } from '$app/state';
import { commands } from './bindings.ts';
import { confirmation } from './confirm.svelte.ts';
import { errorText } from './errors.ts';
import { count } from './format.ts';
import { live } from './live.svelte.ts';
import { replaceNext } from './nav.svelte.ts';

async function done(deleted: readonly string[]) {
  live.refresh();
  const open = page.url.pathname === '/session' ? page.url.searchParams.get('id') : null;
  if (open === null || !deleted.includes(open)) return;
  // The deleted session's history entry is replaced, so Back can't return to it.
  replaceNext();
  await goto('/', { replaceState: true });
}

async function failed(e: unknown) {
  await confirmation.ask({ title: "Couldn't delete", body: errorText(e) });
}

/** Asks, then deletes one session. */
export async function deleteSession(id: string, title: string): Promise<void> {
  const ok = await confirmation.ask({
    title: 'Delete this session?',
    body: `“${title}” and all its events are removed from Flightlog. Your log files stay on disk. If the agent writes to this session again, it comes back.`,
    action: 'Delete session',
  });
  if (!ok) return;
  try {
    await commands.deleteSession(id);
  } catch (e) {
    return failed(e);
  }
  await done([id]);
}

/** Counts the sessions whose logs are gone, asks, then deletes them. */
export async function deleteSessionsWithMissingLogs(): Promise<void> {
  let ids: string[];
  try {
    ids = await commands.sessionsWithMissingLogs();
  } catch (e) {
    return failed(e);
  }
  const n = ids.length;
  if (n === 0) {
    await confirmation.ask({
      title: 'No sessions to delete',
      body: 'Every session in Flightlog still has its log files.',
    });
    return;
  }
  const sessions = n === 1 ? '1 session' : `${count(n)} sessions`;
  const ok = await confirmation.ask({
    title: `Delete ${sessions} whose logs are gone?`,
    body: `${n === 1 ? 'Its log files were' : 'Their log files were'} deleted from disk. Flightlog has the only copy, and you can't undo this.`,
    action: `Delete ${sessions}`,
  });
  if (!ok) return;
  try {
    await commands.deleteSessionsWithMissingLogs();
  } catch (e) {
    return failed(e);
  }
  await done(ids);
}
