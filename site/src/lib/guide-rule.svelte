<script lang="ts">
  import { benchHandle, type BenchResize } from "#lib/bench.ts";

  let { bleed = false, resize }: { bleed?: boolean; resize?: BenchResize } = $props();
</script>

<div class="pointer-events-none relative h-px">
  <span aria-hidden="true" class={["guide-h absolute inset-y-0", bleed ? "-inset-x-[100vw]" : "inset-x-0"]}></span>
  {#each ["-left-1.5", "-right-1.5"] as rail (rail)}
    <svg aria-hidden="true" class="absolute -top-1.5 z-10 size-[13px] {rail}" viewBox="0 0 13 13">
      <circle cx="6.5" cy="6.5" r="5.5" class="fill-canvas stroke-dot-line" />
    </svg>
  {/each}
  {#if !bleed}
    <svg aria-hidden="true" class="absolute -top-[3px] left-1/2 z-10 -ml-3 h-[7px] w-6" viewBox="0 0 24 7">
      <rect x="0.5" y="1" width="23" height="5" rx="2.5" class="fill-canvas stroke-dot-line" />
    </svg>
  {/if}
  {#if resize}
    <div
      role="separator"
      aria-orientation="horizontal"
      aria-label="Resize the preview"
      title="Drag to resize. Double-click, double-tap or press Enter to reset."
      class="pointer-events-auto absolute -top-3 left-1/2 z-20 -ml-6 h-6 w-12 cursor-ns-resize touch-none rounded-md not-data-pointer:focus:outline-2 not-data-pointer:focus:outline-accent not-data-pointer:focus:outline-offset-2 data-pointer:outline-none"
      {@attach benchHandle(resize)}
    ></div>
  {/if}
</div>
