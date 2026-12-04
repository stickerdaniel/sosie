<script lang="ts">
  import { onMount } from "svelte";
  import type { Image, Theme } from "../../plugins/slots.ts";

  let { images, alt }: { images: Partial<Record<Theme, Image>>; alt: string } = $props();

  const shown = { light: "dark:hidden", dark: "hidden dark:block" } satisfies Record<Theme, string>;

  let loaded = $state(false);
  onMount(() => {
    const ready = () => (loaded = true);
    if (document.readyState === "complete") ready();
    else addEventListener("load", ready, { once: true });
    return () => removeEventListener("load", ready);
  });
</script>

{#each Object.values(images) as image (image.webp)}
  {#if loaded}
    <img
      src={image.webp}
      width={image.width}
      height={image.height}
      {alt}
      loading="lazy"
      fetchpriority="low"
      decoding="async"
      data-theme-image={image.theme}
      class={["block h-auto max-w-full", shown[image.theme]]}
    />
  {:else}
    <svg
      aria-hidden="true"
      viewBox="0 0 {image.width} {image.height}"
      width={image.width}
      height={image.height}
      class={["block h-auto max-w-full [@media(scripting:none)]:hidden", shown[image.theme]]}
    ></svg>
    {#if image.theme === "light"}
      <noscript
        ><img
          src={image.webp}
          width={image.width}
          height={image.height}
          {alt}
          decoding="async"
          data-theme-image={image.theme}
          class="block h-auto max-w-full"
        /></noscript
      >
    {/if}
  {/if}
{/each}
