<script lang="ts">
  import SeoHead from "#lib/seo-head.svelte";
  import type { Page } from "#lib/pages.ts";

  let { page }: { page: Page } = $props();
</script>

<SeoHead
  title={page.title}
  description={page.description}
  path={page.path}
  alternates={[{ type: "text/markdown", path: `${page.path}.md`, title: "This page as Markdown" }]}
/>

<article class="mx-auto max-w-[640px] px-4 pt-[52px] pb-[88px] min-[900px]:pt-[100px] min-[900px]:pb-[120px]">
  <h1 class="text-[38px] leading-[1.05] font-[660] tracking-[-0.03em] min-[900px]:text-[52px]">{page.headline}</h1>
  {#each page.blocks as block (block.heading)}
    <section class="mt-10 min-[900px]:mt-12">
      <h2 class="text-[21px] leading-[1.2] font-[650] tracking-[-0.02em]">{block.heading}</h2>
      {#each block.paragraphs as paragraph, index (index)}
        <p class="mt-2.5 text-fg-muted">
          {#each paragraph as part, at (at)}{#if typeof part === "string"}{part}{:else}<a href={part.href} class="text-fg underline decoration-line underline-offset-[3px] hover:decoration-fg">{part.text}</a>{/if}{/each}
        </p>
      {/each}
    </section>
  {/each}
</article>
