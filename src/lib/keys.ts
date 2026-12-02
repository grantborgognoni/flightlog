// Platform details for showing shortcuts.

export const isMac = typeof navigator !== 'undefined' && /Mac|iPhone|iPad/.test(navigator.userAgent);
export const mod = isMac ? '⌘' : 'Ctrl';
