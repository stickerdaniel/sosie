<script lang="ts">
  import "virtual:sosie/primer.css";
  import "virtual:sosie/critical-font.css";
  import "../app.css";
  import { ModeWatcher } from "mode-watcher";
  import type { Snippet } from "svelte";
  import SiteFooter from "#lib/site-footer.svelte";
  import SiteHeader from "#lib/site-header.svelte";
  import { enabled, Status } from "virtual:sosie/demo";
  import { build, release } from "virtual:sosie/identity";

  let { children }: { children: Snippet } = $props();
</script>

<svelte:head>
  <meta name="sosie-release" content={release.version} />
  <meta name="sosie-build" content={build} />
  <meta name="sosie-demo" content={enabled ? "on" : "off"} />
</svelte:head>

<ModeWatcher disableTransitions={false} />

<div class="flex min-h-dvh flex-col">
  <SiteHeader />
  {#if Status}<Status />{/if}
  <main class="flex-1">
    {@render children()}
  </main>
  <SiteFooter />
</div>
