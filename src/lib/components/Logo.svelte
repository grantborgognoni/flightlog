<!--
  The Flightlog mark: a trace that runs level, then takes off. The app icon
  uses the same path on an accent tile; the sidebar shows it in one color.
-->
<script lang="ts">
  let { size = 20 }: { size?: number } = $props();
</script>

<svg width={size} height={size} viewBox="0 0 20 20" aria-hidden="true" class="logo">
  <rect width="20" height="20" rx="5.5" class="tile" />
  <path d="M3.6 13.6H8.2C11 13.6 12.4 10.6 15.6 6.4" class="trace" />
  <circle cx="15.8" cy="6.2" r="1.6" class="tip" />
</svg>

<style>
  .logo {
    flex: none;
    display: block;
  }

  .tile {
    fill: var(--text);
  }

  .trace {
    fill: none;
    stroke: var(--bg);
    stroke-width: 1.9;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .tip {
    fill: var(--bg);
  }
</style>
