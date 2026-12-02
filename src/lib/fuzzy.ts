// Matching for the command palette and filter menus. Each word of the query
// must appear in the text, either at the start of a word or as a contiguous
// run. Word-start matches score higher, and earlier matches beat later ones.
// Scattered letters don't match: "foot" doesn't find "TestCompaction".

const BOUNDARY = /[\s\-_/.:#()[\]]/;

export function matchScore(query: string, text: string): number | null {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (words.length === 0) return 0;
  const t = text.toLowerCase();
  let score = 0;
  for (const w of words) {
    let best: number | null = null;
    let from = 0;
    for (;;) {
      const at = t.indexOf(w, from);
      if (at < 0) break;
      const wordStart = at === 0 || BOUNDARY.test(t[at - 1] ?? '');
      const s = (wordStart ? 10 : 3) + (at === 0 ? 4 : 0) - Math.min(at, 60) / 30;
      if (best === null || s > best) best = s;
      from = at + 1;
    }
    if (best === null) return null;
    score += best + w.length * 0.5;
  }
  return score;
}
