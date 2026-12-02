// Formatting for numbers, money, times and durations, shared by every view.

import type { SessionSummary, SourceKind, TokenTotals } from './bindings.ts';
import { addDays, startOfDay } from './days.ts';

const whole = new Intl.NumberFormat('en-US');

/** Token counts to three significant figures: 845, 9,120, 72.4K, 186K, 1.42M. */
export function tokens(n: number): string {
  if (n < 10_000) return whole.format(n);
  const [div, unit] = n >= 1e9 ? [1e9, 'B'] : n >= 1e6 ? [1e6, 'M'] : [1e3, 'K'];
  const v = n / div;
  const digits = v >= 100 ? 0 : v >= 10 ? 1 : 2;
  return `${v.toFixed(digits)}${unit}`;
}

/** Every token kind added up: input, output, cache reads and cache writes. */
export function totalTokens(t: Omit<TokenTotals, 'cost_usd'>): number {
  return t.input + t.output + t.cache_read + t.cache_write;
}

/** A session's tokens, every kind added up. */
export function sessionTokens(
  s: Pick<SessionSummary, 'input_tokens' | 'output_tokens' | 'cache_read_tokens' | 'cache_write_tokens'>,
): number {
  return totalTokens({ input: s.input_tokens, output: s.output_tokens, cache_read: s.cache_read_tokens, cache_write: s.cache_write_tokens });
}

export function count(n: number): string {
  return whole.format(n);
}

export function cost(usd: number | null | undefined): string {
  const v = usd ?? 0;
  if (v === 0) return '$0';
  if (v < 0.01) return '<$0.01';
  return `$${v.toFixed(v < 100 ? 2 : 0)}`;
}

export function percent(share: number | null | undefined): string {
  const v = share ?? 0;
  // A real but tiny share must not read as nothing.
  if (v > 0 && v < 0.005) return '<1%';
  return `${Math.round(v * 100)}%`;
}

/** Durations without spaces: 85ms, 4.4s, 49s, 2m 35s, 1h 03m. */
export function duration(ms: number | null | undefined): string {
  if (ms == null) return '';
  if (ms < 1000) return `${Math.round(ms)}ms`;
  const s = ms / 1000;
  if (s < 10) return `${s.toFixed(1)}s`;
  if (s < 60) return `${Math.floor(s)}s`;
  const m = Math.floor(s / 60);
  if (m < 60) return `${m}m ${String(Math.floor(s % 60)).padStart(2, '0')}s`;
  return `${Math.floor(m / 60)}h ${String(m % 60).padStart(2, '0')}m`;
}

/** Offset from the session start, as `+12:34` or `+1:02:03`. */
export function offset(ms: number | null | undefined, start: number | null | undefined): string {
  if (ms == null || start == null) return '';
  const total = Math.max(0, Math.floor((ms - start) / 1000));
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = String(total % 60).padStart(2, '0');
  return h > 0 ? `+${h}:${String(m).padStart(2, '0')}:${s}` : `+${m}:${s}`;
}

const timeFmt = new Intl.DateTimeFormat('en-US', { hour: 'numeric', minute: '2-digit' });
const fullFmt = new Intl.DateTimeFormat('en-US', { dateStyle: 'medium', timeStyle: 'medium' });

/**
 * "Today 2:05 PM", "Yesterday 9:12 AM" or "Nov 3 4:40 PM". Pass `live.today`
 * as `now` in views: the labels then change at midnight.
 */
export function when(ms: number | null | undefined, now = Date.now()): string {
  if (ms == null) return '';
  const d = new Date(ms);
  const today = startOfDay(now);
  const t = timeFmt.format(d);
  if (ms >= today) return `Today ${t}`;
  if (ms >= addDays(today, -1)) return `Yesterday ${t}`;
  return `${shortDate(ms)}, ${t}`;
}

export function fullTime(ms: number | null | undefined): string {
  return ms == null ? '' : fullFmt.format(new Date(ms));
}

export function agentName(source: SourceKind): string {
  return source === 'codex' ? 'Codex' : 'Claude Code';
}

/** Model names as people say them: `claude-opus-5-5` is "Opus 5.5". */
export function modelName(model: string | null | undefined): string {
  if (!model) return 'Unknown model';
  const m = model.match(/^claude-([a-z]+)-(\d+)(?:-(\d))?(?:-\d{8})?$/);
  if (m) {
    const family = m[1]!.charAt(0).toUpperCase() + m[1]!.slice(1);
    return `${family} ${m[2]}${m[3] ? `.${m[3]}` : ''}`;
  }
  const g = model.match(/^gpt-(\d+(?:\.\d+)?)(-codex)?(-mini)?$/);
  if (g) return `GPT-${g[1]}${g[2] ? ' Codex' : ''}${g[3] ? ' mini' : ''}`;
  return model;
}

/** The URL value for sessions with no project, which a blank value can't carry. */
export const NO_PROJECT = '~none';

/** A project name as a URL value. */
export function projectParam(name: string): string {
  return name === '' ? NO_PROJECT : name;
}

/** The project filter for a URL value. */
export function fromProjectParam(value: string | null): string | null {
  return value === NO_PROJECT ? '' : value;
}

const dateFmt = new Intl.DateTimeFormat('en-US', { month: 'short', day: 'numeric' });

/** A date as "Nov 3". */
export function shortDate(ms: number): string {
  return dateFmt.format(new Date(ms));
}

/**
 * Splits one line of Markdown into plain text and `inline code` spans, without
 * the backticks. Follows CommonMark: a span opens and closes with backtick runs
 * of the same length, and one space is stripped from each end when both have one.
 */
export function inlineCode(text: string): { text: string; code: boolean }[] {
  const out: { text: string; code: boolean }[] = [];
  const re = /(`+)(?!`)([\s\S]*?[^`])\1(?!`)/g;
  let at = 0;
  for (const m of text.matchAll(re)) {
    if (m.index > 0 && text[m.index - 1] === '`') continue;
    if (m.index > at) out.push({ text: text.slice(at, m.index), code: false });
    let code = m[2]!;
    if (code.length > 2 && code.startsWith(' ') && code.endsWith(' ') && code.trim()) code = code.slice(1, -1);
    out.push({ text: code, code: true });
    at = m.index + m[0].length;
  }
  if (at < text.length) out.push({ text: text.slice(at), code: false });
  return out;
}

/**
 * Splits file output printed with line numbers, as `cat -n` and Claude Code's
 * Read tool print it, into numbers and text. Null when the text isn't numbered.
 */
export function numberedLines(text: string): { n: string; text: string }[] | null {
  const lines = text.replace(/\n$/, '').split('\n');
  const out: { n: string; text: string }[] = [];
  for (const line of lines) {
    const m = /^\s*(\d+)(?:→|\t)(.*)$/.exec(line);
    if (!m) return null;
    out.push({ n: m[1]!, text: m[2]! });
  }
  return out.length > 0 ? out : null;
}
