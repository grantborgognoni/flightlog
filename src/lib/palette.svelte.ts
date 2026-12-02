// Open state for the command palette.

class Palette {
  open = $state(false);
  toggle() {
    this.open = !this.open;
  }
}

export const palette = new Palette();
