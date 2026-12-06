<script lang="ts">
  import type { HeroProps } from "../seam.ts";
  import CardFrame from "#lib/card-frame.svelte";
  import LinkField from "#lib/link-field.svelte";
  import ResultCard from "#lib/result-card.svelte";

  let { renders, alt, hero }: HeroProps = $props();
</script>

<CardFrame>
  <ResultCard {renders} {alt}>
    {#snippet header()}<LinkField url={hero.url} />{/snippet}
  </ResultCard>
</CardFrame>
