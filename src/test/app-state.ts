// Stands in for SvelteKit's `$app/state` in unit tests, which replace it with `vi.mock`.
export const page = { state: {}, url: new URL('http://localhost/') };
