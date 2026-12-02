// How timeline rows and session endings look: icons, colors and labels.

import type { Outcome, RowKind, RowStatus, TimelineRow } from './bindings.ts';
import type { IconName } from './components/Icon.svelte';

/** Icons for tools by label. Any other tool, shells included, shows a terminal. */
const TOOL_ICONS: Record<string, IconName> = {
  Read: 'file',
  Edit: 'edit',
  MultiEdit: 'edit',
  Write: 'edit',
  NotebookEdit: 'edit',
  apply_patch: 'edit',
  Grep: 'search',
  Glob: 'search',
  WebFetch: 'globe',
  WebSearch: 'globe',
  web_search: 'globe',
};

export function rowIcon(row: Pick<TimelineRow, 'kind' | 'label' | 'status'>): IconName {
  switch (row.kind) {
    case 'prompt':
      return 'prompt';
    case 'assistant':
      return 'assistant';
    case 'thinking':
      return 'thinking';
    case 'agent':
      return 'agent';
    case 'notice':
      return row.status === 'interrupted' ? 'stop' : row.status === 'error' ? 'alert' : 'info';
    case 'tool':
      return TOOL_ICONS[row.label] ?? 'terminal';
  }
}

/** A CSS color for the row's icon. */
export function rowTone(kind: RowKind, status: RowStatus): string {
  if (status === 'error') return 'var(--err)';
  if (status === 'interrupted') return 'var(--warn)';
  switch (kind) {
    case 'prompt':
      return 'var(--accent)';
    case 'assistant':
      return 'var(--assistant)';
    case 'agent':
      return 'var(--agent)';
    case 'thinking':
      return 'var(--faint)';
    default:
      return 'var(--text-2)';
  }
}

/** A row's status, as the timeline and the detail pane show it. Null for a row that finished without trouble. */
export function rowBadge(row: Pick<TimelineRow, 'kind' | 'status' | 'test'>): Pick<Badge, 'tone' | 'text'> | null {
  if (row.test === 'fail') return { tone: 'err', text: 'Tests failed' };
  if (row.test === 'pass') return { tone: 'ok', text: 'Tests passed' };
  if (row.status === 'error') return { tone: 'err', text: row.kind === 'notice' ? 'Error' : 'Failed' };
  if (row.status === 'pending') return { tone: 'live', text: 'Running' };
  if (row.status === 'interrupted') return { tone: 'warn', text: 'Interrupted' };
  return null;
}

/**
 * What the detail pane calls an event's text. Row labels come from Rust;
 * this names the body under them.
 */
export const BODY_TITLE: Record<RowKind, string> = {
  prompt: 'Prompt',
  assistant: 'Reply',
  thinking: 'Thinking',
  tool: 'Input',
  agent: 'Input',
  notice: 'Message',
};

/** True for rows whose text is prose rather than code or output. */
export function isProse(kind: RowKind): boolean {
  return kind === 'prompt' || kind === 'assistant' || kind === 'thinking';
}

export const OUTCOME_TEXT: Record<Outcome, string> = {
  completed: 'Completed',
  interrupted: 'Interrupted',
  errored: 'Errored',
  unknown: 'Ended mid-turn',
};

const OUTCOME_TONE: Record<Outcome, BadgeTone> = {
  completed: '',
  interrupted: 'warn',
  errored: 'err',
  unknown: '',
};

const OUTCOME_WHY: Record<Outcome, string> = {
  completed: 'The agent finished with a reply',
  interrupted: 'You stopped the agent',
  errored: 'The session ended on an error',
  unknown: 'The log ends partway through a turn',
};

/** A `.status` class: plain, green, amber, red or the accent for live. */
export type BadgeTone = '' | 'ok' | 'warn' | 'err' | 'live';

export interface Badge {
  tone: BadgeTone;
  text: string;
  /** Why, for a tooltip. */
  why: string;
}

/** How a session's ending reads. A live session reads as live, whatever its last events say. */
export function outcomeBadge(outcome: Outcome, live: boolean, detail?: string | null): Badge {
  if (live) return { tone: 'live', text: 'Live', why: 'Written to in the last two minutes' };
  return { tone: OUTCOME_TONE[outcome], text: OUTCOME_TEXT[outcome], why: detail ?? OUTCOME_WHY[outcome] };
}
