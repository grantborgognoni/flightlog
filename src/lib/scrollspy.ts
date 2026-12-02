// Picks the selected edit from the scroll position in Diffs.

export interface BandEntry {
  seq: number;
  /** True when the edit's section crosses the band at the top of the stack. */
  inBand: boolean;
}

/**
 * The first edit in the top band is the selected one, except after a jump.
 * A jump (a key, a rail click) pins its edit until the user scrolls by hand,
 * because a short last edit can't reach the band and an earlier one would
 * win it back.
 */
export class ScrollSpy {
  private band = new Set<number>();
  private pinned: number | null = null;
  /** True while the jump's own scroll is under way. Its scroll events don't release the pin. */
  private jumping = false;

  /** A jump to `seq` is scrolling the stack. Call `jumpDone` once that scroll has happened. */
  pin(seq: number) {
    this.pinned = seq;
    this.jumping = true;
  }

  /** The jump's own scroll is over. Scroll events after this one come from the user. */
  jumpDone() {
    this.jumping = false;
  }

  /** The user scrolled by hand. */
  release() {
    this.pinned = null;
    this.jumping = false;
  }

  /** The stack scrolled. Unless a jump is scrolling it, the user did, such as with the scrollbar. */
  scrolled() {
    if (!this.jumping) this.release();
  }

  /** Applies observer entries. Returns the edit to select, or null to keep the selection. */
  update(entries: readonly BandEntry[], order: readonly number[], selected: number | null): number | null {
    for (const e of entries) {
      if (e.inBand) this.band.add(e.seq);
      else this.band.delete(e.seq);
    }
    if (this.pinned !== null) return null;
    const first = order.find((seq) => this.band.has(seq));
    return first !== undefined && first !== selected ? first : null;
  }

  clear() {
    this.band.clear();
  }
}
