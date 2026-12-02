// App-wide preferences. The theme persists in localStorage. The reveal
// switch never persists: secrets are masked again on every launch.

export type Theme = 'system' | 'light' | 'dark';

const THEMES: readonly Theme[] = ['system', 'light', 'dark'];

function loadTheme(): Theme {
  try {
    const v = localStorage.getItem('theme');
    return THEMES.find((t) => t === v) ?? 'system';
  } catch {
    return 'system';
  }
}

const systemDark = typeof matchMedia === 'function' ? matchMedia('(prefers-color-scheme: dark)') : null;
let applied: Theme = 'system';

/**
 * Sets `data-theme` on the root to `light` or `dark`, which the palette in
 * app.css reads. The system theme follows the system as it changes.
 */
export function applyTheme(t: Theme) {
  applied = t;
  const dark = t === 'dark' || (t === 'system' && !!systemDark?.matches);
  document.documentElement.setAttribute('data-theme', dark ? 'dark' : 'light');
}

systemDark?.addEventListener('change', () => applyTheme(applied));

class Prefs {
  theme = $state<Theme>(loadTheme());
  reveal = $state(false);

  setTheme(t: Theme, persist = true) {
    this.theme = t;
    applyTheme(t);
    if (!persist) return;
    try {
      localStorage.setItem('theme', t);
    } catch {
      // Storage can be unavailable. The choice then lasts for this run only.
    }
  }
}

export const prefs = new Prefs();
