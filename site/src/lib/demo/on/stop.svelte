<script lang="ts">
  import type { Snippet } from "svelte";
  import type { ErrorFields } from "#lib/sosie/job.ts";
  import { minutes } from "./copy.ts";

  let { error, after }: { error: ErrorFields; after?: Snippet } = $props();

  const wait = $derived(error.waitSeconds === undefined ? undefined : minutes(error.waitSeconds));
  const left = $derived(error.remaining && error.remaining > 0 ? error.remaining : undefined);
</script>

<span class="min-w-0 flex-1">
  {#if error.code === "rate-limited-secondary"}
    <b>{wait ? `Try again in ${wait}.` : "Try again in a few minutes."}</b> GitHub asked for a pause after too many requests in a short time. Signing in does not lift this pause.
  {:else}
    <b>{wait ? `Try again in ${wait}.` : "Try again later."}</b> GitHub allows 60 requests an hour per network address without sign-in, shared by everyone on your network.{#if left}
      {` ${left} ${left === 1 ? "request is" : "requests are"} left, fewer than this link needs.`}{/if}
  {/if}
  {@render after?.()}
</span>
