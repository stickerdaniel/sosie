<script lang="ts">
  import { ToggleGroup } from "bits-ui";
  import { mode, systemPrefersMode } from "mode-watcher";
  import { onMount, type Snippet } from "svelte";
  import type { Slot, Theme } from "../../plugins/slots.ts";
  import Icon from "#lib/icon.svelte";

  let { slot, alt, header }: { slot: Slot; alt: Record<Theme, string>; header: Snippet } = $props();

  const NARROW = 390;
  const WIDE = 1011;
  const NAMES: Record<Theme, string> = { dark: "Dark", light: "Light" };
  const FALLBACK: Theme = "light";

  let chosen = $state<Theme>();
  let mounted = $state(false);
  onMount(() => (mounted = true));
  const theme = $derived<Theme | undefined>(mounted ? (chosen ?? mode.current) : undefined);
  const forced = $derived(theme && systemPrefersMode.current && theme !== systemPrefersMode.current ? theme : undefined);
  const narrow = $derived(slot.images[NARROW]!);
  const wide = $derived(slot.images[WIDE]!);
</script>

<div class="rounded-[20px] border border-hairline bg-canvas shadow-card">
  <div class="rounded-t-[19px] border-b border-hairline bg-canvas-muted">{@render header()}</div>
  <div data-render-theme={theme} class="dot-grid flex justify-center bg-canvas px-4 py-7 min-[900px]:px-10 min-[900px]:pt-[52px] min-[900px]:pb-14">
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
        class="block h-auto max-w-full"
      />
    </picture>
  </div>
  <div class="flex items-center justify-between gap-2.5 rounded-b-[19px] border-t border-hairline bg-canvas-muted p-2.5">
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
          class="cursor-pointer rounded-md px-3 py-[5px] text-[13px] leading-[1.2] font-[550] text-fg-muted data-[state=on]:bg-raised data-[state=on]:text-fg data-[state=on]:shadow-mini"
          >{NAMES[item]}</ToggleGroup.Item
        >
      {/each}
    </ToggleGroup.Root>
    {#each [{ images: narrow, only: "min-[900px]:hidden" }, { images: wide, only: "max-[899px]:hidden" }] as size (size.only)}
      <a
        href={size.images[theme ?? FALLBACK].png}
        download="thread-{theme ?? FALLBACK}.png"
        class={[
          "inline-flex h-8 items-center gap-2 rounded-[7px] border border-line px-3 text-[13px] leading-none font-semibold tracking-[0.01em] whitespace-nowrap text-fg",
          size.only,
        ]}><Icon name="download" size={14} />Download PNG</a
      >
    {/each}
  </div>
</div>
