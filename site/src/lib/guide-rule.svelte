<script lang="ts">
  let { bleed = false }: { bleed?: boolean } = $props();
</script>

<div aria-hidden="true" class="pointer-events-none relative h-px">
  <span class={["guide-h absolute inset-y-0", bleed ? "-inset-x-[100vw]" : "inset-x-0"]}></span>
  {#each ["-left-1.5", "-right-1.5"] as rail (rail)}
    <svg class="absolute -top-1.5 z-10 size-[13px] {rail}" viewBox="0 0 13 13">
      <circle cx="6.5" cy="6.5" r="5.5" class="fill-canvas stroke-dot-line" />
    </svg>
  {/each}
  {#if !bleed}
    <svg class="absolute -top-[3px] left-1/2 z-10 -ml-3 h-[7px] w-6" viewBox="0 0 24 7">
      <rect x="0.5" y="1" width="23" height="5" rx="2.5" class="fill-canvas stroke-dot-line" />
    </svg>
  {/if}
</div>
