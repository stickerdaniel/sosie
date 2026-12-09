<script lang="ts">
  const PERIOD = 10;

  function spread(node: HTMLElement) {
    const observer = new ResizeObserver(([entry]) => {
      const length = entry?.contentRect.height ?? 0;
      node.style.setProperty("--guide-period", `${length / Math.max(1, Math.round(length / PERIOD))}px`);
    });
    observer.observe(node);
    return () => observer.disconnect();
  }
</script>

{#each ["left-0", "right-0"] as side (side)}
  <span aria-hidden="true" class="guide-v pointer-events-none absolute top-[4.5px] bottom-[3.5px] {side}" {@attach spread}></span>
{/each}
