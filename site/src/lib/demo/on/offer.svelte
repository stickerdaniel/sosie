<script lang="ts">
  import { onMount } from "svelte";
  import Icon from "#lib/icon.svelte";
  import type { ErrorFields } from "#lib/sosie/job.ts";
  import { type Account, useAccount } from "./account.svelte.ts";

  let { error }: { error: ErrorFields } = $props();
  let account = $state<Account>();

  onMount(() => {
    account = useAccount();
  });
</script>

{#if account?.offer(error)}
  <button
    type="button"
    class="inline-flex h-8 shrink-0 cursor-pointer items-center gap-[7px] rounded-lg bg-fg px-3 text-[13px] leading-none font-semibold whitespace-nowrap text-canvas disabled:cursor-default disabled:opacity-60 max-[899px]:basis-full max-[899px]:justify-center"
    data-auth="sign-in"
    disabled={account.view.busy}
    onclick={account.signIn}><Icon name="github" size={15} />Sign in with GitHub to continue now</button
  >
{/if}
