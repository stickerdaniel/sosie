<script lang="ts">
  import type { Image, Theme } from "../../plugins/slots.ts";

  let {
    images,
    alt,
    lazy = true,
    class: extra = "",
  }: { images: Partial<Record<Theme, Image>>; alt: string; lazy?: boolean; class?: string } = $props();

  const shown = { light: "dark:hidden", dark: "hidden dark:block" } satisfies Record<Theme, string>;
</script>

{#each Object.values(images) as image (image.src)}
  <img
    src={image.src}
    width={image.width}
    height={image.height}
    {alt}
    loading={lazy ? "lazy" : undefined}
    fetchpriority={lazy ? "low" : undefined}
    decoding="async"
    data-theme-image={image.theme}
    class={["block h-auto max-w-full", shown[image.theme], extra]}
  />
{/each}
