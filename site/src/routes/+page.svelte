<script lang="ts">
  import { blocks } from "virtual:sosie/install";
</script>

<svelte:head>
  <title>sosie</title>
  <meta name="description" content="sosie draws GitHub comments, review threads and whole reviews as images, without a browser." />
</svelte:head>

<h1 class="text-3xl font-semibold">sosie</h1>
<p class="mt-4 text-fg-muted">
  sosie draws GitHub issue and pull request comments, review threads with suggested changes and whole reviews as
  images, without a browser.
</p>

<h2 class="mt-12 text-xl font-semibold">Install</h2>
{#each blocks as lines, index (index)}
  <pre class="mt-4 overflow-x-auto rounded-md border border-line-muted bg-canvas-muted p-4 text-sm"><code
      >{lines.join("\n")}</code
    ></pre>
{/each}

