<script lang="ts">
  import { hero, slots } from "virtual:sosie/home";
  import { release } from "virtual:sosie/identity";
  import Icon from "#lib/icon.svelte";
  import InstallBox from "#lib/install-box.svelte";
  import LinkField from "#lib/link-field.svelte";
  import ResultCard from "#lib/result-card.svelte";
  import { TILES } from "#lib/surfaces.ts";
  import ThemedImage from "#lib/themed-image.svelte";

  const slot = (id: string) => slots.find((s) => s.id === id)!;
  const tileImages = (id: string) => Object.values(slot(id).images)[0]!;
  const heroImages = slot("hero").images;
  const preloads = [
    { media: "(prefers-color-scheme: dark) and (max-width: 899px)", href: heroImages[390]!.dark.webp },
    { media: "(prefers-color-scheme: dark) and (min-width: 900px)", href: heroImages[1011]!.dark.webp },
    { media: "(prefers-color-scheme: light) and (max-width: 899px)", href: heroImages[390]!.light.webp },
    { media: "(prefers-color-scheme: light) and (min-width: 900px)", href: heroImages[1011]!.light.webp },
  ];
  const alt = {
    dark: `A review comment on ${hero.path} with a suggested change that replaces a loop with one iterator, drawn by sosie in GitHub's dark theme`,
    light: `A review comment on ${hero.path} with a suggested change that replaces a loop with one iterator, drawn by sosie in GitHub's light theme`,
  };
</script>

<svelte:head>
  <title>sosie: GitHub comments as images, without a browser</title>
  <meta
    name="description"
    content="sosie draws GitHub comments, review threads and whole reviews as images, the way github.com draws them, without a browser."
  />
  {#each preloads as preload (preload.href)}
    <link rel="preload" as="image" href={preload.href} media={preload.media} fetchpriority="high" />
  {/each}
</svelte:head>

<div class="relative overflow-clip border-b border-hairline">
  <section class="relative px-4 pt-[52px] text-center min-[900px]:pt-[100px]">
    <a
      href="{release.repository}/releases/latest"
      class="inline-flex items-center gap-2.5 rounded-full border border-line bg-canvas-muted py-1.5 pr-[15px] pl-[11px] text-[13px] leading-[1.3] font-medium text-fg shadow-mini"
    >
      <Icon name="tag" size={15} /><span class="border-l border-line pl-2.5">{release.version} is out</span>
    </a>
    <h1
      class="mx-auto mt-[0.34em] mb-[0.36em] max-w-[15ch] text-[38px] leading-[1.03] font-[660] tracking-[-0.03em] min-[900px]:text-[68px]"
    >
      GitHub comments as images, without a browser
    </h1>
    <p class="mx-auto max-w-[31em] text-base leading-normal font-medium text-pretty text-fg-muted min-[900px]:text-lg">
      One Rust binary draws what github.com draws, in light and dark. No Chromium, no screenshots.
    </p>
    <InstallBox id="install" />
  </section>

  <section aria-label="Example render" class="relative mx-auto mt-14 max-w-[1068px] px-4 pb-[72px] min-[900px]:mt-20">
    {#each ["left-4", "right-4"] as side (side)}
      <span aria-hidden="true" class="guide-v pointer-events-none absolute -top-[200px] bottom-0 hidden mask-[linear-gradient(transparent,#000_180px)] min-[900px]:block {side}"></span>
    {/each}
    <div class="relative">
      <span aria-hidden="true" class="guide-h pointer-events-none absolute -top-px -right-[100vw] -left-[100vw]"></span>
      {#each ["left-0", "left-full"] as corner (corner)}
        <span aria-hidden="true" class="absolute top-0 z-10 -mt-1 -ml-1 size-[9px] rounded-full border border-dot-line bg-canvas {corner}"></span>
      {/each}
      <ResultCard slot={slot("hero")} {alt}>
        {#snippet header()}<LinkField url={hero.url} />{/snippet}
      </ResultCard>
    </div>
  </section>
</div>

<section class="mx-auto max-w-[1068px] px-4 py-14 min-[900px]:py-[88px]">
  <div class="mb-7 max-w-[560px] min-[900px]:mb-10">
    <h2 class="text-[27px] leading-[1.16] font-[650] tracking-[-0.022em] min-[900px]:text-[32px]">What can it draw?</h2>
    <p class="mt-2.5 text-fg-muted">Five surfaces from GitHub's API, and one chart that needs no API at all.</p>
  </div>
  <ul class="grid gap-3.5 min-[900px]:grid-cols-6 min-[900px]:gap-[15px]">
    {#each TILES as tile (tile.id)}
      <li data-tile={tile.id} class={["min-[900px]:col-span-2", tile.span === "half" && "min-[900px]:col-span-3", tile.span === "full" && "min-[900px]:col-span-full"]}>
        <figure class="flex h-full flex-col overflow-hidden rounded-[20px] border border-hairline bg-canvas shadow-card">
          <div
            class={[
              "dot-grid relative flex justify-center overflow-hidden",
              tile.span === "full"
                ? "p-[22px] min-[900px]:px-7 min-[900px]:pt-9 min-[900px]:pb-[34px]"
                : "h-[236px] items-start px-[22px] pt-[22px] after:absolute after:inset-x-0 after:bottom-0 after:h-16 after:bg-linear-to-b after:from-transparent after:to-canvas after:to-90%",
            ]}
          >
            <ThemedImage images={tileImages(tile.id)} alt={tile.alt} />
          </div>
          <figcaption class="flex-1 border-t border-hairline bg-canvas-muted px-[18px] pt-[15px] pb-[18px]">
            <h3 class="text-base leading-[1.3] font-[620] tracking-[-0.01em]">{tile.title}</h3>
            <p class="mt-1 text-sm leading-normal text-fg-muted">{tile.text}</p>
          </figcaption>
        </figure>
      </li>
    {/each}
  </ul>
</section>
