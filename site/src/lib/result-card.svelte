<script lang="ts">
  import { ToggleGroup } from "bits-ui";
  import { mode, systemPrefersMode } from "mode-watcher";
  import { onMount, type Snippet } from "svelte";
  import type { Slot, Theme } from "../../plugins/slots.ts";
  import GuideRule from "#lib/guide-rule.svelte";
  import GuideSides from "#lib/guide-sides.svelte";
  import Icon from "#lib/icon.svelte";

  let { renders, alt, header }: { renders: Slot; alt: Record<Theme, string>; header: Snippet } = $props();

  const NARROW = 390;
  const WIDE = 1011;
  const NAMES: Record<Theme, string> = { dark: "Dark", light: "Light" };
  const FALLBACK: Theme = "light";

  let chosen = $state<Theme>();
  let mounted = $state(false);
  onMount(() => (mounted = true));
  const theme = $derived<Theme | undefined>(mounted ? (chosen ?? mode.current) : undefined);
  const forced = $derived(theme && systemPrefersMode.current && theme !== systemPrefersMode.current ? theme : undefined);
  const narrow = $derived(renders.images[NARROW]!);
  const wide = $derived(renders.images[WIDE]!);
</script>

<div>
  <div class="relative">
    <GuideSides />
    {@render header()}
  </div>
  <GuideRule />
  <div class="relative px-2 py-[7px] min-[900px]:px-[13px] min-[900px]:py-3">
    <GuideSides />
    <div
      data-render-theme={theme}
      class="dot-grid flex justify-center rounded-[15px] bg-canvas-muted px-4 py-7 min-[900px]:px-10 min-[900px]:pt-[52px] min-[900px]:pb-14"
    >
      <picture>
        {#if forced}
          <source media="(max-width: 899px)" srcset={narrow[forced].webp} width={narrow[forced].width} height={narrow[forced].height} />
        {:else}
          <source media="(prefers-color-scheme: dark) and (max-width: 899px)" srcset={narrow.dark.webp} width={narrow.dark.width} height={narrow.dark.height} />
          <source media="(prefers-color-scheme: dark)" srcset={wide.dark.webp} width={wide.dark.width} height={wide.dark.height} />
          <source media="(max-width: 899px)" srcset={narrow.light.webp} width={narrow.light.width} height={narrow.light.height} />
        {/if}
        <img
          src={wide[forced ?? FALLBACK].webp}
          width={wide.light.width}
          height={wide.light.height}
          alt={alt[theme ?? FALLBACK]}
          fetchpriority="high"
          data-hero
          class="render"
        />
      </picture>
    </div>
  </div>
  <GuideRule />
  <div class="relative flex items-center justify-between gap-2.5 px-2 py-2.5 min-[900px]:px-[13px]">
    <GuideSides />
    <ToggleGroup.Root
      type="single"
      value={theme}
      onValueChange={(value) => {
        if (value === "light" || value === "dark") chosen = value;
      }}
      aria-label="Render theme"
      class="inline-flex rounded-[9px] border border-line-muted bg-inset p-[3px]"
    >
      {#each ["dark", "light"] as const as item (item)}
        <ToggleGroup.Item
          value={item}
          class="render-toggle"
          >{NAMES[item]}</ToggleGroup.Item
        >
      {/each}
    </ToggleGroup.Root>
    {#each [{ images: narrow, only: "min-[900px]:hidden" }, { images: wide, only: "max-[899px]:hidden" }] as size (size.only)}
      <a
        href={size.images[theme ?? FALLBACK].png}
        download="thread-{theme ?? FALLBACK}.png"
        class={["render-download", size.only]}><Icon name="download" size={14} />Download PNG</a
      >
    {/each}
  </div>
</div>
