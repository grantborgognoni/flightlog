// Index progress and live session updates, pushed from the Rust side.

import { commands, events } from './bindings.ts';
import { startOfDay } from './days.ts';
import { errorText } from './errors.ts';

class Live {
  indexing = $state(false);
  done = $state(0);
  total = $state(0);
  watching = $state(false);
  /** Why the app isn't watching the logs, when starting up failed. */
  problem = $state<string | null>(null);
  /** Goes up on every update. Views refetch when it changes. */
  version = $state(0);
  /** Session id to the time of its last live update. */
  updated = $state<Record<string, number>>({});
  /** Session id to the time its log was last rebuilt from the start. */
  resetAt = $state<Record<string, number>>({});
  /** Like `version`, but goes up at most once a second, for views that reload a lot. */
  settled = $state(0);
  /** The clock that `isLive` reads. "Live" badges expire on their own. */
  now = $state(Date.now());
  /** Local midnight today. Changes only when the day does, for "Today" and "Yesterday" labels. */
  today = $state(startOfDay(Date.now()));
  private settleTimer: ReturnType<typeof setTimeout> | null = null;
  private clock: ReturnType<typeof setInterval> | null = null;
  private unlisten: (() => void)[] = [];

  private bump() {
    this.version++;
    if (this.settleTimer) return;
    this.settleTimer = setTimeout(() => {
      this.settleTimer = null;
      this.settled++;
    }, 1000);
  }

  private tick() {
    this.now = Date.now();
    const today = startOfDay(this.now);
    if (today !== this.today) this.today = today;
  }

  /** Starts listening. A failure leaves `watching` false and sets `problem`. */
  async start() {
    this.tick();
    this.clock ??= setInterval(() => this.tick(), 30_000);
    try {
      this.unlisten.push(
        await events.indexProgress.listen((e) => {
          this.done = e.payload.done;
          this.total = e.payload.total;
          const finished = e.payload.done >= e.payload.total;
          this.indexing = !finished;
          this.bump();
        }),
      );
      this.unlisten.push(
        await events.sessionUpdated.listen((e) => {
          const at = Date.now();
          this.now = at;
          if (e.payload.reset) this.resetAt = { ...this.resetAt, [e.payload.session_id]: at };
          this.updated = { ...this.updated, [e.payload.session_id]: at };
          this.bump();
        }),
      );
      const s = await commands.indexStatus();
      this.indexing = s.indexing;
      this.done = s.done;
      this.total = s.total;
      this.watching = s.watching;
      this.problem = null;
    } catch (e) {
      this.fail(errorText(e));
    }
  }

  /** Tells views to refetch now, after the app itself changed the index. */
  refresh() {
    this.version++;
    this.settled++;
  }

  /** Shows that the app isn't watching the logs, and why. */
  fail(reason: string) {
    this.watching = false;
    this.problem = reason;
  }

  /** Stops listening and stops the clock. */
  stop() {
    for (const off of this.unlisten.splice(0)) off();
    if (this.clock) clearInterval(this.clock);
    this.clock = null;
    if (this.settleTimer) clearTimeout(this.settleTimer);
    this.settleTimer = null;
  }

  /** True when the session got events in the last two minutes. */
  isLive(id: string, now = this.now): boolean {
    const t = this.updated[id];
    return t !== undefined && now - t < 120_000;
  }
}

export const live = new Live();
