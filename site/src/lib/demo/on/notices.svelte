<script lang="ts">
  import { onMount } from "svelte";
  import { type Account, NOTICE_COPY, SETTINGS, useAccount } from "./account.svelte.ts";
  import Banner from "./banner.svelte";

  let account = $state<Account>();

  onMount(() => {
    account = useAccount();
  });

  const view = $derived(account?.view);
  const unknown = $derived(view?.out === "unknown" && view.tab.kind !== "signed-in");
</script>

{#if account && view}
  {@const { retry, signOut } = account}
  {#if view.out === "clicked"}
    <Banner icon="info" role="status" data-auth-banner="out">Signing out…</Banner>
  {:else if view.out === "confirmed"}
    <Banner icon="check" role="status" data-auth-banner="out"
      ><b>Signed out.</b> To remove sosie.page's access on every device, open <a class="auth-link" href={SETTINGS} target="_blank" rel="noreferrer">GitHub settings</a>.</Banner
    >
  {:else if view.out === "unconfirmed"}
    <Banner icon="info" role="status" data-auth-banner="out">
      Sign-out is not confirmed yet.
      {#snippet action()}
        <button type="button" class="auth-ghost" data-auth="retry" disabled={view.busy} onclick={retry}>Retry</button>
      {/snippet}
    </Banner>
  {:else if unknown}
    <Banner icon="info" role="status" class="flex-wrap" data-auth-banner="out">
      <b>Sign-out is not confirmed in this tab.</b> If it stays, clear this site's data or remove the app in
      <a class="auth-link" href={SETTINGS} target="_blank" rel="noreferrer">GitHub settings</a>.
      {#snippet action()}
        <button type="button" class="auth-ghost" data-auth="sign-out-again" onclick={signOut}>Sign out again</button>
      {/snippet}
    </Banner>
  {/if}
  {#if view.notice}
    <Banner icon="info" role="status" data-auth-banner="notice">{NOTICE_COPY[view.notice]}</Banner>
  {/if}
{/if}
