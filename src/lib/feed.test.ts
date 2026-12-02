import { describe, expect, it } from 'vitest';
import type { TimelineDelta, TimelineRow } from './bindings.ts';
import { Latest, LatestFor, OpenWhenLoaded, TimelineFeed, type FeedChange } from './feed.ts';

function row(seq: number, text = `row ${seq}`): TimelineRow {
  return {
    seq,
    depth: 0,
    parent_seq: null,
    kind: 'tool',
    ts: null,
    duration_ms: null,
    label: 'Bash',
    text,
    status: 'ok',
    test: null,
    agent_id: null,
    diff_added: 0,
    diff_removed: 0,
  };
}

/** A promise the test resolves by hand, to order responses. */
function deferred<T>() {
  let resolve!: (v: T) => void;
  const promise = new Promise<T>((r) => (resolve = r));
  return { promise, resolve };
}

/** A fake log: `rows` is what the index holds now. Each call waits for the test to release it. */
function fakeSource() {
  const calls: { kind: 'full' | 'since'; after?: number; release: () => void }[] = [];
  const state = { rows: [] as TimelineRow[], inFlight: 0, maxInFlight: 0 };
  const track = async <T>(kind: 'full' | 'since', make: () => T, after?: number): Promise<T> => {
    state.inFlight++;
    state.maxInFlight = Math.max(state.maxInFlight, state.inFlight);
    const d = deferred<void>();
    calls.push({ kind, after, release: d.resolve });
    await d.promise;
    state.inFlight--;
    return make();
  };
  return {
    calls,
    state,
    source: {
      full: () => track('full', () => state.rows.slice()),
      since: (after: number) =>
        track(
          'since',
          (): TimelineDelta => {
            const added = state.rows.filter((r) => r.seq > after);
            return { added, changed: [], last_seq: state.rows.at(-1)?.seq ?? after };
          },
          after,
        ),
    },
  };
}

const flush = () => new Promise((r) => setTimeout(r, 0));

async function releaseAll(calls: { release: () => void }[], from = 0) {
  // Release calls one by one as the feed makes them.
  for (let i = from; ; i++) {
    await flush();
    const c = calls[i];
    if (!c) return;
    c.release();
  }
}

describe('TimelineFeed', () => {
  it('runs updates one at a time and catches up on updates that arrive mid-load', async () => {
    const fake = fakeSource();
    fake.state.rows = [row(1), row(2)];
    const changes: FeedChange[] = [];
    const feed = new TimelineFeed(fake.source, (c) => changes.push(c), (e) => {
      throw e;
    });

    const first = feed.request(true);
    // Three live updates land while the first load is still in flight.
    fake.state.rows.push(row(3));
    feed.request();
    feed.request();
    fake.state.rows.push(row(4));
    feed.request();

    await releaseAll(fake.calls);
    await first;

    expect(fake.state.maxInFlight).toBe(1);
    // One full load, then a single catch-up from the last row it saw.
    expect(fake.calls.map((c) => c.kind)).toEqual(['full', 'since']);
    expect(fake.calls[1]!.after).toBe(4);
    expect(feed.rows!.map((r) => r.seq)).toEqual([1, 2, 3, 4]);
    expect(changes).toHaveLength(1);
    expect(changes[0]!.full).toBe(true);
  });

  it('counts only rows that are new to the view', async () => {
    const fake = fakeSource();
    fake.state.rows = [row(1), row(2)];
    const changes: FeedChange[] = [];
    const feed = new TimelineFeed(fake.source, (c) => changes.push(c), () => {});
    const done = feed.request(true);
    await releaseAll(fake.calls);
    await done;

    // The source repeats row 2 alongside the new row 3.
    fake.source.since = async () => ({ added: [row(2), row(3)], changed: [], last_seq: 3 });
    await feed.request();
    expect(changes.at(-1)!.added).toEqual([3]);

    // Nothing new: no change is reported.
    fake.source.since = async () => ({ added: [], changed: [], last_seq: 3 });
    const before = changes.length;
    await feed.request();
    expect(changes.length).toBe(before);
  });

  it('reloads every row after a reset instead of appending', async () => {
    const fake = fakeSource();
    fake.state.rows = [row(1, 'old'), row(2, 'old'), row(3, 'old')];
    const changes: FeedChange[] = [];
    const feed = new TimelineFeed(fake.source, (c) => changes.push(c), () => {});
    let done = feed.request(true);
    await releaseAll(fake.calls);
    await done;

    // The log was truncated and rewritten: fewer rows, new text.
    fake.state.rows = [row(1, 'new'), row(2, 'new')];
    const from = fake.calls.length;
    done = feed.request(true);
    await releaseAll(fake.calls, from);
    await done;

    expect(fake.calls.at(-1)!.kind).toBe('full');
    expect(feed.rows!.map((r) => r.text)).toEqual(['new', 'new']);
    expect(changes.at(-1)).toMatchObject({ full: true, added: [] });
  });

  it('retries a failed first load in full', async () => {
    let fail = true;
    const errors: unknown[] = [];
    const feed = new TimelineFeed(
      {
        full: async () => {
          if (fail) throw new Error('busy');
          return [row(1)];
        },
        since: async () => ({ added: [], changed: [], last_seq: 0 }),
      },
      () => {},
      (e) => errors.push(e),
    );
    await feed.request(true);
    expect(errors).toHaveLength(1);
    fail = false;
    await feed.request();
    expect(feed.rows!.map((r) => r.seq)).toEqual([1]);
  });

  it('retries a failed reload in full, not as an update', async () => {
    const fake = fakeSource();
    fake.state.rows = [row(1, 'old'), row(2, 'old')];
    const changes: FeedChange[] = [];
    const errors: unknown[] = [];
    const feed = new TimelineFeed(fake.source, (c) => changes.push(c), (e) => errors.push(e));
    let done = feed.request(true);
    await releaseAll(fake.calls);
    await done;

    // The log is rewritten and the reload fails once.
    fake.state.rows = [row(1, 'new'), row(2, 'new'), row(3, 'new')];
    const full = fake.source.full;
    fake.source.full = async () => {
      fake.source.full = full;
      throw new Error('busy');
    };
    await feed.request(true);
    expect(errors).toHaveLength(1);

    // A plain request after the failure still reloads every row.
    const from = fake.calls.length;
    done = feed.request();
    await releaseAll(fake.calls, from);
    await done;
    expect(fake.calls.slice(from).map((c) => c.kind)).toEqual(['full']);
    expect(feed.rows!.map((r) => r.text)).toEqual(['new', 'new', 'new']);
    expect(changes.at(-1)).toMatchObject({ full: true, added: [] });
  });

  it('keeps the rows when an update fails, and says so', async () => {
    const fake = fakeSource();
    fake.state.rows = [row(1)];
    const failures: boolean[] = [];
    const feed = new TimelineFeed(fake.source, () => {}, (_e, keptRows) => failures.push(keptRows));
    const done = feed.request(true);
    await releaseAll(fake.calls);
    await done;

    fake.source.since = async () => {
      throw new Error('busy');
    };
    await feed.request();
    expect(failures).toEqual([true]);
    expect(feed.rows!.map((r) => r.seq)).toEqual([1]);
  });

  it('reports the next success after a failed update, even with nothing new', async () => {
    let fail = true;
    const events: string[] = [];
    const feed = new TimelineFeed(
      {
        full: async () => [row(1)],
        since: async () => {
          if (fail) throw new Error('busy');
          return { added: [], changed: [], last_seq: 1 };
        },
      },
      () => events.push('change'),
      () => events.push('error'),
      { onok: () => events.push('ok') },
    );
    await feed.request(true);
    await feed.request();
    fail = false;
    await feed.request();
    expect(events).toEqual(['change', 'ok', 'error', 'ok']);
  });

  it('keeps the rows when a reload fails after they loaded', async () => {
    let fail = false;
    const failures: boolean[] = [];
    const feed = new TimelineFeed(
      {
        full: async () => {
          if (fail) throw new Error('busy');
          return [row(1)];
        },
        since: async () => ({ added: [], changed: [], last_seq: 1 }),
      },
      () => {},
      (_e, keptRows) => failures.push(keptRows),
    );
    await feed.request(true);
    fail = true;
    await feed.request(true);
    expect(failures).toEqual([true]);
    expect(feed.rows!.map((r) => r.seq)).toEqual([1]);
  });

  it('drops an update fetched under a key that has since changed, and reloads in full', async () => {
    const view = { reveal: true };
    const fake = fakeSource();
    fake.state.rows = [row(1, 'secret')];
    const changes: FeedChange[] = [];
    const feed = new TimelineFeed(fake.source, (c) => changes.push(c), () => {}, { key: () => String(view.reveal) });
    let done = feed.request(true);
    await releaseAll(fake.calls);
    await done;

    // An update starts under reveal on, and the switch turns off before it lands.
    fake.state.rows.push(row(2, 'secret'));
    const from = fake.calls.length;
    done = feed.request();
    await flush();
    expect(fake.calls[from]!.kind).toBe('since');
    view.reveal = false;
    fake.state.rows = [row(1, 'masked'), row(2, 'masked')];
    await releaseAll(fake.calls, from);
    await done;

    expect(changes.slice(1).every((c) => c.full)).toBe(true);
    expect(fake.calls.slice(from).map((c) => c.kind)).toEqual(['since', 'full']);
    expect(feed.rows!.map((r) => r.text)).toEqual(['masked', 'masked']);
  });

  it('reports rows loaded under an old key as none to keep', async () => {
    const view = { reveal: true };
    let fail = false;
    const failures: boolean[] = [];
    const feed = new TimelineFeed(
      {
        full: async () => {
          if (fail) throw new Error('busy');
          return [row(1)];
        },
        since: async () => ({ added: [], changed: [], last_seq: 1 }),
      },
      () => {},
      (_e, keptRows) => failures.push(keptRows),
      { key: () => String(view.reveal) },
    );
    await feed.request(true);
    view.reveal = false;
    fail = true;
    await feed.request();
    expect(failures).toEqual([false]);
  });

  it('reports a failed full load as one with no rows to keep', async () => {
    const failures: boolean[] = [];
    const feed = new TimelineFeed(
      {
        full: async () => {
          throw new Error('busy');
        },
        since: async () => ({ added: [], changed: [], last_seq: 0 }),
      },
      () => {},
      (_e, keptRows) => failures.push(keptRows),
    );
    await feed.request(true);
    expect(failures).toEqual([false]);
  });
});

describe('Latest', () => {
  it('drops responses that a newer request replaced', async () => {
    const latest = new Latest();
    const shown: string[] = [];
    const slow = deferred<string>();
    const fast = deferred<string>();
    const load = async (p: Promise<string>) => {
      const token = latest.next();
      const v = await p;
      if (latest.isLatest(token)) shown.push(v);
    };
    const a = load(slow.promise);
    const b = load(fast.promise);
    fast.resolve('new');
    await b;
    slow.resolve('stale');
    await a;
    expect(shown).toEqual(['new']);
  });
});

describe('LatestFor', () => {
  it('drops a response made for an input the view no longer shows', async () => {
    const view = { q: 'token', reveal: false };
    const latest = new LatestFor(() => `${view.q}\n${view.reveal}`);
    const token = latest.next();
    expect(latest.isCurrent(token)).toBe(true);
    // The reveal switch changes while the search is in flight, before any new request starts.
    view.reveal = true;
    expect(latest.isCurrent(token)).toBe(false);
    view.reveal = false;
    expect(latest.isCurrent(token)).toBe(true);
    latest.next();
    expect(latest.isCurrent(token)).toBe(false);
  });
});

describe('OpenWhenLoaded', () => {
  it('opens only when the results for the input Enter was pressed on arrive', () => {
    const opener = new OpenWhenLoaded();
    opener.arm('ab');
    // Results for the previous input land first.
    expect(opener.take('a', 'ab')).toBe(false);
    expect(opener.take('ab', 'ab')).toBe(true);
    // It opens once.
    expect(opener.take('ab', 'ab')).toBe(false);
  });

  it('forgets the Enter when the input changes before its results arrive', () => {
    const opener = new OpenWhenLoaded();
    opener.arm('ab');
    expect(opener.take('ab', 'abc')).toBe(false);
    expect(opener.take('abc', 'abc')).toBe(false);
  });

  it('can be cancelled, such as after a failed load', () => {
    const opener = new OpenWhenLoaded();
    opener.arm('ab');
    opener.cancel();
    expect(opener.take('ab', 'ab')).toBe(false);
  });
});
