<script lang="ts">
  import { licences } from "virtual:sosie/licences";
</script>

<svelte:head>
  <title>Licences, sosie</title>
</svelte:head>

<h1 class="text-3xl font-semibold">Licences</h1>
<p class="mt-4 text-fg-muted">
  sosie is licensed under the Apache License 2.0. Its fonts are licensed under the SIL Open Font License 1.1.
</p>
<nav class="mt-6">
  <ul class="list-inside list-disc text-accent">
    {#each licences as licence (licence.path)}
      <li><a href="#{licence.path}">{licence.title}</a></li>
    {/each}
  </ul>
</nav>
{#each licences as licence (licence.path)}
  <section id={licence.path} class="mt-10">
    <h2 class="text-xl font-semibold">{licence.title}</h2>
    <p class="mt-1 text-sm text-fg-muted"><code>{licence.path}</code></p>
    <pre class="mt-4 overflow-x-auto rounded-md border border-line-muted bg-canvas-muted p-4 text-xs whitespace-pre-wrap">{licence.text}</pre>
  </section>
{/each}
