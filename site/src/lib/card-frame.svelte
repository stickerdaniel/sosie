<script lang="ts">
  import type { Snippet } from "svelte";

  let { children }: { children: Snippet } = $props();
</script>

<div class="relative">
  <span aria-hidden="true" class="guide-h pointer-events-none absolute -top-px -right-[100vw] -left-[100vw]"></span>
  {#each ["left-0", "left-full"] as corner (corner)}
    <span aria-hidden="true" class="absolute top-0 z-10 -mt-1 -ml-1 size-[9px] rounded-full border border-dot-line bg-canvas {corner}"></span>
  {/each}
  {@render children()}
</div>
