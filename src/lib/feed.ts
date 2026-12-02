// Loading that stays correct when responses arrive late or out of order.

import type { TimelineDelta, TimelineRow } from './bindings.ts';
import { mergeDelta } from './selection.ts';

/**
 * Hands out request tokens. A view drops a response that a newer request
 * has replaced.
 */
export class Latest {
  private n = 0;

  /** Starts a request and returns its token. */
  next(): number {
    return ++this.n;
  }

  /** True when no request has started since the one with this token. */
  isLatest(token: number): boolean {
    return token === this.n;
  }
}

/**
 * Like `Latest`, and also drops a response made for an input the view no
 * longer shows, such as a search made before the reveal switch changed.
 */
export class LatestFor {
  private latest = new Latest();
  private key: string | null = null;

  /** `current` returns the view's input now, as a string. */
  constructor(private current: () => string) {}

  /** Starts a request for the current input and returns its token. */
  next(): number {
    this.key = this.current();
    return this.latest.next();
  }

  /** True when the request is the newest and the input hasn't changed since it started. */
  isCurrent(token: number): boolean {
    return this.latest.isLatest(token) && this.key === this.current();
  }
}

/** Remembers an Enter pressed before the results for the input arrived. */
export class OpenWhenLoaded {
  private key: string | null = null;

  /** Enter was pressed while the input was `key`. */
  arm(key: string) {
    this.key = key;
  }

  cancel() {
    this.key = null;
  }

  /**
   * Results for `loaded` arrived while the input is `current`. True, once,
   * when they are the results Enter was waiting for.
   */
  take(loaded: string, current: string): boolean {
    if (this.key === null) return false;
    if (this.key !== current) {
      this.key = null;
      return false;
    }
    if (loaded !== this.key) return false;
    this.key = null;
    return true;
  }
}

export interface FeedSource {
  /** Every row of the session, for the first load and after a reset. */
  full(): Promise<TimelineRow[]>;
  /** Rows added or changed after `seq`. */
  since(seq: number): Promise<TimelineDelta>;
}

export interface FeedChange {
  rows: TimelineRow[];
  /** Sequence numbers of rows that are new to the view. Empty after a full load. */
  added: number[];
  /** True when the rows were loaded in full rather than merged. */
  full: boolean;
}

export interface FeedOptions {
  /** Runs after every load that succeeded, including one that found nothing new. */
  onok?: () => void;
  /**
   * The input the rows depend on now, such as the reveal switch. Rows and
   * updates loaded for another input are never shown: a change reloads in full.
   */
  key?: () => string;
}

/**
 * A session's timeline, kept current by live updates. Updates run one at a
 * time: a request during a load runs once more after it, and a reset, when
 * the log was rewritten, reloads every row instead of appending.
 */
export class TimelineFeed {
  rows: TimelineRow[] | null = null;
  /** The key `rows` were loaded under. */
  private rowsKey: string | null = null;
  private lastSeq = 0;
  private running: Promise<void> | null = null;
  private dirty = false;
  private resetPending = false;
  private onok: () => void;
  private key: () => string;

  constructor(
    private source: FeedSource,
    private onchange: (change: FeedChange) => void,
    /** `keptRows` is true when the rows on screen stay, because they are still current for the key. */
    private onerror: (err: unknown, keptRows: boolean) => void,
    options: FeedOptions = {},
  ) {
    this.onok = options.onok ?? (() => {});
    this.key = options.key ?? (() => '');
  }

  /** Asks for fresh rows. Resolves when the feed is idle again. */
  request(reset = false): Promise<void> {
    this.dirty = true;
    this.resetPending ||= reset;
    this.running ??= this.pump().finally(() => (this.running = null));
    return this.running;
  }

  private async pump() {
    while (this.dirty) {
      this.dirty = false;
      const key = this.key();
      const full = this.resetPending || this.rows === null || this.rowsKey !== key;
      this.resetPending = false;
      try {
        if (full) {
          const rows = await this.source.full();
          if (this.dropped(key)) continue;
          this.rows = rows;
          this.rowsKey = key;
          this.lastSeq = rows.reduce((m, r) => Math.max(m, r.seq), 0);
          this.onchange({ rows, added: [], full: true });
          this.onok();
          continue;
        }
        const delta = await this.source.since(this.lastSeq);
        if (this.dropped(key)) continue;
        this.lastSeq = Math.max(this.lastSeq, delta.last_seq);
        if (delta.added.length === 0 && delta.changed.length === 0) {
          this.onok();
          continue;
        }
        const before = new Set(this.rows!.map((r) => r.seq));
        const rows = mergeDelta(this.rows!, delta);
        this.rows = rows;
        const added = rows.filter((r) => !before.has(r.seq)).map((r) => r.seq);
        this.onchange({ rows, added, full: false });
        this.onok();
      } catch (err) {
        this.onerror(err, this.rows !== null && this.rowsKey === this.key());
        // A failed full load must be retried in full.
        if (full) this.resetPending = true;
        return;
      }
    }
  }

  /** True when the key changed during a load. The response is dropped and the loop runs again. */
  private dropped(key: string): boolean {
    if (this.key() === key) return false;
    this.dirty = true;
    return true;
  }
}
