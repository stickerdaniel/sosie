<script lang="ts">
  import { ORIGIN } from "#lib/home.ts";

  type Image = { path: string; width: number; height: number; alt: string };
  type Alternate = { type: string; path: string; title: string };

  let {
    title,
    description,
    path,
    image,
    alternates = [],
    noindex = false,
  }: { title: string; description: string; path: string; image?: Image; alternates?: Alternate[]; noindex?: boolean } = $props();

  const url = (to: string) => new URL(to, ORIGIN).href;
</script>

<svelte:head>
  <title>{title}</title>
  <meta name="description" content={description} />
  {#if noindex}
    <meta name="robots" content="noindex" />
  {:else}
    <link rel="canonical" href={url(path)} />
    <meta property="og:url" content={url(path)} />
    {#each alternates as alternate (alternate.path)}
      <link rel="alternate" type={alternate.type} href={url(alternate.path)} title={alternate.title} />
    {/each}
  {/if}
  <meta property="og:type" content="website" />
  <meta property="og:site_name" content="sosie" />
  <meta property="og:locale" content="en_US" />
  <meta property="og:title" content={title} />
  <meta property="og:description" content={description} />
  <meta name="twitter:title" content={title} />
  <meta name="twitter:description" content={description} />
  {#if image}
    <meta property="og:image" content={url(image.path)} />
    <meta property="og:image:width" content={String(image.width)} />
    <meta property="og:image:height" content={String(image.height)} />
    <meta property="og:image:alt" content={image.alt} />
    <meta name="twitter:card" content="summary_large_image" />
    <meta name="twitter:image" content={url(image.path)} />
    <meta name="twitter:image:alt" content={image.alt} />
  {:else}
    <meta name="twitter:card" content="summary" />
  {/if}
</svelte:head>
