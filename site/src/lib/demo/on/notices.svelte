<script lang="ts">
  import { onMount } from "svelte";
  import { type Account, NOTICE_COPY, useAccount } from "./account.svelte.ts";
  import Banner from "./banner.svelte";

  let account = $state<Account>();

  onMount(() => {
    account = useAccount();
  });

  const notice = $derived(account?.view.notice);
</script>

{#if notice}
  <Banner icon="info" role="status" data-auth-banner="notice">{NOTICE_COPY[notice]}</Banner>
{/if}
