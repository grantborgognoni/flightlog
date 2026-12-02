<!-- Line icons on a 16px grid, drawn with a 1.5px stroke. -->
<script lang="ts" module>
  const PATHS = {
    sessions: 'M2.75 4h10.5M2.75 8h10.5M2.75 12h6.5',
    search: 'M7 12.25A5.25 5.25 0 1 0 7 1.75a5.25 5.25 0 0 0 0 10.5ZM10.75 10.75l3.5 3.5',
    usage: 'M3 13.25V9.5M6.5 13.25V3.5M10 13.25V7M13.5 13.25V5',
    prompt: 'M8 7.5a2.75 2.75 0 1 0 0-5.5 2.75 2.75 0 0 0 0 5.5ZM3 14c.6-2.6 2.6-4 5-4s4.4 1.4 5 4',
    assistant: 'M8 1.75 9.4 6.6l4.85 1.4L9.4 9.4 8 14.25 6.6 9.4 1.75 8 6.6 6.6 8 1.75Z',
    thinking: 'M4 8h.01M8 8h.01M12 8h.01',
    terminal: 'M2.5 3.25h11v9.5h-11zM5 6.5 7 8l-2 1.5M8.5 10h2.5',
    edit: 'M10.5 2.75l2.75 2.75L6 12.75H3.25V10l7.25-7.25Z',
    file: 'M4 1.75h5l3 3v9.5H4zM9 1.75v3h3',
    agent: 'M4.5 2.5v5.25a2.25 2.25 0 0 0 2.25 2.25h4.75M9.5 7.75 11.75 10 9.5 12.25M4.5 2.5h.01',
    globe: 'M8 14.25A6.25 6.25 0 1 0 8 1.75a6.25 6.25 0 0 0 0 12.5ZM1.75 8h12.5M8 1.75c1.6 1.7 2.4 3.8 2.4 6.25S9.6 12.55 8 14.25C6.4 12.55 5.6 10.45 5.6 8S6.4 3.45 8 1.75Z',
    alert: 'M8 5.5v3.25M8 11h.01M7.1 2.4 1.9 11.6c-.4.7.1 1.65.9 1.65h10.4c.8 0 1.3-.95.9-1.65L8.9 2.4a1 1 0 0 0-1.8 0Z',
    stop: 'M8 14.25A6.25 6.25 0 1 0 8 1.75a6.25 6.25 0 0 0 0 12.5ZM6 6h4v4H6z',
    info: 'M8 14.25A6.25 6.25 0 1 0 8 1.75a6.25 6.25 0 0 0 0 12.5ZM8 7.25v4M8 4.75h.01',
    command: 'M5.5 5.5h5v5h-5zM5.5 5.5V4a1.5 1.5 0 1 0-1.5 1.5h1.5Zm5 0V4A1.5 1.5 0 1 1 12 5.5h-1.5Zm0 5V12a1.5 1.5 0 1 0 1.5-1.5h-1.5Zm-5 0V12A1.5 1.5 0 1 1 4 10.5h1.5Z',
    sun: 'M8 10.75a2.75 2.75 0 1 0 0-5.5 2.75 2.75 0 0 0 0 5.5ZM8 1.5v1.25M8 13.25v1.25M1.5 8h1.25M13.25 8h1.25M3.4 3.4l.9.9M11.7 11.7l.9.9M3.4 12.6l.9-.9M11.7 4.3l.9-.9',
    moon: 'M13.5 9.6A5.75 5.75 0 0 1 6.4 2.5a5.75 5.75 0 1 0 7.1 7.1Z',
    monitor: 'M2 3h12v8H2zM6 14h4M8 11v3',
    eye: 'M1.75 8S4 3.5 8 3.5 14.25 8 14.25 8 12 12.5 8 12.5 1.75 8 1.75 8ZM8 10a2 2 0 1 0 0-4 2 2 0 0 0 0 4Z',
    eyeOff: 'M2 2l12 12M6.6 6.6a2 2 0 0 0 2.8 2.8M4.3 4.4C2.7 5.5 1.75 8 1.75 8S4 12.5 8 12.5c1.3 0 2.4-.4 3.4-1M7 3.6c.3 0 .7-.1 1-.1 4 0 6.25 4.5 6.25 4.5s-.5 1-1.4 2.1',
    chevronLeft: 'M10 3.5 5.5 8l4.5 4.5',
    chevronRight: 'M6 3.5 10.5 8 6 12.5',
    chevronDown: 'M3.5 6 8 10.5 12.5 6',
    arrowUp: 'M8 13V3M4 7l4-4 4 4',
    arrowDown: 'M8 3v10M4 9l4 4 4-4',
    check: 'M3 8.5 6.5 12 13 4.5',
    x: 'M4 4l8 8M12 4l-8 8',
    trash: 'M2.75 4.25h10.5M6.25 4.25v-1.5h3.5v1.5M4 4.25l.6 9.5h6.8l.6-9.5M6.75 7v4M9.25 7v4',
    diff: 'M5 2.5v7M1.5 6h7M8.5 11.5h6M10.5 2.5l3 3-3 3',
    beaker: 'M6 1.75v4.5L2.5 12.5c-.5.85.1 1.75 1 1.75h9c.9 0 1.5-.9 1-1.75L10 6.25v-4.5M5 1.75h6M4.25 9.75h7.5',
    folder: 'M1.75 4.25c0-.55.45-1 1-1h3.5l1.5 1.75h5.5c.55 0 1 .45 1 1v6.75c0 .55-.45 1-1 1H2.75c-.55 0-1-.45-1-1z',
    clock: 'M8 14.25A6.25 6.25 0 1 0 8 1.75a6.25 6.25 0 0 0 0 12.5ZM8 4.5V8l2.25 1.5',
    receipt: 'M4 1.75h8v12.5l-2-1.25-2 1.25-2-1.25-2 1.25zM6 5.5h4M6 8.5h4',
    branch: 'M4.5 2.5v11M11.5 2.5v3a3 3 0 0 1-3 3h-4M4.5 2.5h.01M11.5 2.5h.01',
  } as const;

  export type IconName = keyof typeof PATHS;
</script>

<script lang="ts">
  interface Props {
    name: IconName;
    size?: number;
    stroke?: number;
  }

  let { name, size = 16, stroke = 1.5 }: Props = $props();
</script>

<svg
  width={size}
  height={size}
  viewBox="0 0 16 16"
  fill="none"
  stroke="currentColor"
  stroke-width={stroke}
  stroke-linecap="round"
  stroke-linejoin="round"
  aria-hidden="true"
  class="icon"
>
  <path d={PATHS[name]} />
</svg>

<style>
  .icon {
    flex: none;
    display: block;
  }
</style>
