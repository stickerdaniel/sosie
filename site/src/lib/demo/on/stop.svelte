<script lang="ts">
  import type { ErrorFields } from "#lib/sosie/job.ts";
  import { errorCopy, minutes } from "./copy.ts";

  let { error, offered }: { error: ErrorFields; offered: boolean } = $props();

  const secondary = $derived(error.code === "rate-limited-secondary");
  const left = $derived(!secondary && error.remaining && error.remaining > 0 ? error.remaining : undefined);
  const lead = $derived(left ? `Only ${left} GitHub ${left === 1 ? "request is" : "requests are"} left this hour, fewer than this link needs.` : errorCopy(error.code));
  const wait = $derived(error.waitSeconds === undefined ? (secondary ? "in a few minutes" : "later") : `in ${minutes(error.waitSeconds)}`);
</script>

<span class="min-w-0">
  <b class="font-semibold">{lead}</b>
  {#if offered}
    Sign in to continue now, or try again <span class="whitespace-nowrap">{wait}.</span>
  {:else}
    Try again <span class="whitespace-nowrap">{wait}.</span>{#if secondary}{" "}Signing in does not lift this pause.{/if}
  {/if}
</span>
