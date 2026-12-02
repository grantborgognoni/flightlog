// Copy to the clipboard, with a short-lived confirmation or failure message.

export class Copier {
  /** The label of the last copy, and whether it worked. */
  last = $state<{ label: string; ok: boolean } | null>(null);
  private timer: ReturnType<typeof setTimeout> | null = null;

  async copy(label: string, text: string) {
    if (this.timer) clearTimeout(this.timer);
    try {
      await navigator.clipboard.writeText(text);
      this.last = { label, ok: true };
    } catch {
      this.last = { label, ok: false };
    }
    this.timer = setTimeout(() => (this.last = null), 1400);
  }

  /** The button text for `label`: its name, "Copied" or "Couldn't copy". */
  text(label: string, idle: string): string {
    if (this.last?.label !== label) return idle;
    return this.last.ok ? 'Copied' : "Couldn't copy";
  }
}
