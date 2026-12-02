import { describe, expect, it } from 'vitest';
import {
  duration,
  inlineCode,
  percent,
  modelName,
  numberedLines,
  sessionTokens,
  tokens,
  totalTokens,
} from './format.ts';

describe('format', () => {
  it('writes durations without spaces inside a unit', () => {
    expect(duration(85)).toBe('85ms');
    expect(duration(4400)).toBe('4.4s');
    expect(duration(49_000)).toBe('49s');
    expect(duration(155_000)).toBe('2m 35s');
    expect(duration(3_780_000)).toBe('1h 03m');
  });

  it('adds up every token kind', () => {
    expect(totalTokens({ input: 1, output: 20, cache_read: 300, cache_write: 4000 })).toBe(4321);
    expect(sessionTokens({ input_tokens: 1, output_tokens: 20, cache_read_tokens: 300, cache_write_tokens: 4000 })).toBe(4321);
  });

  it('writes tokens to three significant figures', () => {
    expect(tokens(845)).toBe('845');
    expect(tokens(9120)).toBe('9,120');
    expect(tokens(72_000)).toBe('72.0K');
    expect(tokens(186_500)).toBe('187K');
    expect(tokens(1_423_000)).toBe('1.42M');
  });

  it('names models as people say them', () => {
    expect(modelName('claude-opus-5-5')).toBe('Opus 5.5');
    expect(modelName('claude-sonnet-4-5-20250929')).toBe('Sonnet 4.5');
    expect(modelName('claude-haiku-5-5')).toBe('Haiku 5.5');
    expect(modelName('gpt-5-codex')).toBe('GPT-5 Codex');
    expect(modelName(null)).toBe('Unknown model');
  });
});

describe('inlineCode', () => {
  it('drops the backticks around code spans', () => {
    expect(inlineCode('Run `cargo test` now')).toEqual([
      { text: 'Run ', code: false },
      { text: 'cargo test', code: true },
      { text: ' now', code: false },
    ]);
  });
  it('handles double-backtick spans that contain a backtick', () => {
    expect(inlineCode('scans for `*`, `` ` `` and `[`')).toEqual([
      { text: 'scans for ', code: false },
      { text: '*', code: true },
      { text: ', ', code: false },
      { text: '`', code: true },
      { text: ' and ', code: false },
      { text: '[', code: true },
    ]);
    expect(inlineCode('``a`b``')).toEqual([{ text: 'a`b', code: true }]);
  });
  it('leaves an unmatched backtick as text', () => {
    expect(inlineCode('a ` b')).toEqual([{ text: 'a ` b', code: false }]);
  });
});

describe('numberedLines', () => {
  it('splits numbered file output into a gutter and text', () => {
    expect(numberedLines('     1→fn main() {\n     2→    run();\n')).toEqual([
      { n: '1', text: 'fn main() {' },
      { n: '2', text: '    run();' },
    ]);
    expect(numberedLines('  9\tlast')).toEqual([{ n: '9', text: 'last' }]);
  });
  it('leaves other output alone', () => {
    expect(numberedLines('test result: ok. 3 passed')).toBeNull();
    expect(numberedLines('     1→a\nnot numbered')).toBeNull();
  });
});

describe('percent', () => {
  it('never shows a real share as 0%', () => {
    expect(percent(0)).toBe('0%');
    expect(percent(0.002)).toBe('<1%');
    expect(percent(0.006)).toBe('1%');
    expect(percent(0.64)).toBe('64%');
  });
});
