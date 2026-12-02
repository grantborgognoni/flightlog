// The app's one confirm dialog. `ask` shows it and resolves to true when
// the action is confirmed, or false when it is cancelled.

export interface ConfirmRequest {
  title: string;
  body: string;
  /** The confirm button's text. Without one the dialog only informs, with a Close button. */
  action?: string;
}

class Confirmation {
  request = $state<ConfirmRequest | null>(null);
  private resolve: ((ok: boolean) => void) | null = null;

  ask(request: ConfirmRequest): Promise<boolean> {
    this.settle(false);
    this.request = request;
    return new Promise((resolve) => (this.resolve = resolve));
  }

  settle(ok: boolean) {
    const resolve = this.resolve;
    this.resolve = null;
    this.request = null;
    resolve?.(ok);
  }
}

export const confirmation = new Confirmation();

/**
 * A keydown handler for the dialog. An auto-repeated key, such as Enter
 * held since before the dialog opened, never presses its buttons.
 */
export function holdRepeat(e: Pick<KeyboardEvent, 'repeat' | 'preventDefault' | 'stopPropagation'>) {
  if (!e.repeat) return;
  e.preventDefault();
  e.stopPropagation();
}
