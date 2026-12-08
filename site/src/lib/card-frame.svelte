<script lang="ts">
  import type { Snippet } from "svelte";
  import GuideRule from "#lib/guide-rule.svelte";

  let { children }: { children: Snippet } = $props();
</script>

<GuideRule bleed />
{@render children()}
<GuideRule bleed />
