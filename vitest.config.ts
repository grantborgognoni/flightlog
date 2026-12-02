import { svelte } from '@sveltejs/vite-plugin-svelte';
import { defineConfig } from 'vitest/config';

// Unit tests for frontend logic. The Svelte plugin compiles runes in
// .svelte.ts modules; the app itself builds through vite.config.ts.
export default defineConfig({
  plugins: [svelte()],
  tsconfig: './tsconfig.test.json',
  // Root-relative paths, which Vite resolves against the project root on every OS.
  resolve: {
    alias: {
      '$app/navigation': '/src/test/app-navigation.ts',
      '$app/state': '/src/test/app-state.ts',
    },
  },
  test: {
    include: ['src/**/*.test.ts'],
    environment: 'node',
  },
});
