<script lang="ts" module>
  const ICONS = {
    download: { d: "M8 2v8.2M4.6 7.1 8 10.5l3.4-3.4M2.5 13.5h11", fill: false },
    copy: { d: "M10.5 3.2v-.1A1.6 1.6 0 0 0 8.9 1.5H3.1A1.6 1.6 0 0 0 1.5 3.1v5.8a1.6 1.6 0 0 0 1.6 1.6h.1M7.1 5.5h4.8a1.6 1.6 0 0 1 1.6 1.6v4.8a1.6 1.6 0 0 1-1.6 1.6H7.1a1.6 1.6 0 0 1-1.6-1.6V7.1a1.6 1.6 0 0 1 1.6-1.6Z", fill: false },
    check: { d: "m3 8.5 3.2 3L13 4.5", fill: false },
    sun: { d: "M8 1.2v1.5M8 13.3v1.5M1.2 8h1.5M13.3 8h1.5M3.2 3.2l1.05 1.05M11.75 11.75l1.05 1.05M3.2 12.8l1.05-1.05M11.75 4.25l1.05-1.05M10.9 8a2.9 2.9 0 1 1-5.8 0 2.9 2.9 0 0 1 5.8 0Z", fill: false },
    moon: { d: "M13.6 9.9A5.9 5.9 0 0 1 6.1 2.4a5.9 5.9 0 1 0 7.5 7.5Z", fill: false },
    tag: { d: "M1.8 2.6c0-.44.36-.8.8-.8h4.57c.21 0 .42.08.57.23l6.2 6.2a.8.8 0 0 1 0 1.14l-4.57 4.57a.8.8 0 0 1-1.14 0l-6.2-6.2a.8.8 0 0 1-.23-.57ZM5 4.6v.8", fill: false },
    chev: { d: "m6 4 4 4-4 4", fill: false },
    file: { d: "M3.5 1.8h5.6l3.4 3.4v8.2a.8.8 0 0 1-.8.8H3.5a.8.8 0 0 1-.8-.8V2.6a.8.8 0 0 1 .8-.8ZM9 1.8v3.6h3.5", fill: false },
    pull: { d: "M4.5 5.5v5M4.5 5.5a1.75 1.75 0 1 0 0-3.5 1.75 1.75 0 0 0 0 3.5Zm0 5a1.75 1.75 0 1 0 0 3.5 1.75 1.75 0 0 0 0-3.5Zm7 0V6.5A2 2 0 0 0 9.5 4.5H7M8.5 3 7 4.5 8.5 6m3 4.5a1.75 1.75 0 1 0 0 3.5 1.75 1.75 0 0 0 0-3.5Z", fill: false },
    github: { d: "M8 0c4.42 0 8 3.58 8 8a8.013 8.013 0 0 1-5.45 7.59c-.4.08-.55-.17-.55-.38 0-.27.01-1.13.01-2.2 0-.75-.25-1.23-.54-1.48 1.78-.2 3.65-.88 3.65-3.95 0-.88-.31-1.59-.82-2.15.08-.2.36-1.02-.08-2.12 0 0-.67-.22-2.2.82-.64-.18-1.32-.27-2-.27-.68 0-1.36.09-2 .27-1.53-1.03-2.2-.82-2.2-.82-.44 1.1-.16 1.92-.08 2.12-.51.56-.82 1.28-.82 2.15 0 3.06 1.86 3.75 3.64 3.95-.23.2-.44.55-.51 1.07-.46.21-1.61.55-2.33-.66-.15-.24-.6-.83-1.23-.82-.67.01-.27.38.01.53.34.19.73.9.82 1.13.16.45.68 1.31 2.69.94 0 .67.01 1.3.01 1.49 0 .21-.15.45-.55.38A7.995 7.995 0 0 1 0 8c0-4.42 3.58-8 8-8Z", fill: true },
  } as const satisfies Record<string, { d: string; fill: boolean }>;

  export type Name = keyof typeof ICONS | "logo";
</script>

<script lang="ts">
  let { name, size = 16 }: { name: Name; size?: number } = $props();
</script>

{#if name === "logo"}
  <svg viewBox="0 0 24 24" width={size} height={size} fill="none" aria-hidden="true" class="shrink-0">
    <rect x="1.75" y="1.75" width="14.5" height="14.5" rx="4" stroke="currentColor" stroke-opacity=".55" stroke-width="1.5" stroke-dasharray="2.6 2.6" />
    <rect x="7" y="7" width="16" height="16" rx="4.5" fill="currentColor" />
  </svg>
{:else}
  {@const icon = ICONS[name]}
  <svg
    viewBox="0 0 16 16"
    width={size}
    height={size}
    fill={icon.fill ? "currentColor" : "none"}
    stroke={icon.fill ? undefined : "currentColor"}
    stroke-width="1.5"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
    class="shrink-0"
  >
    <path d={icon.d} />
  </svg>
{/if}
