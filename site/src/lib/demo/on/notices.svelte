<script lang="ts">
  import { onMount } from "svelte";
  import Icon from "#lib/icon.svelte";
  import { type Account, NOTICE_COPY, SETTINGS, useAccount } from "./account.svelte.ts";

  let account = $state<Account>();

  onMount(() => {
    account = useAccount();
  });

  const view = $derived(account?.view);
  const unknown = $derived(view?.out === "unknown" && view.tab.kind !== "signed-in");
</script>

{#if account && view}
  {#if view.out === "clicked"}
    <div role="status" class="demo-banner bg-accent-muted" data-auth-banner="out">
      <span class="text-accent"><Icon name="info" /></span>
      <span class="min-w-0 flex-1">Signing out…</span>
    </div>
  {:else if view.out === "confirmed"}
    <div role="status" class="demo-banner bg-accent-muted" data-auth-banner="out">
      <span class="text-accent"><Icon name="check" /></span>
      <span class="min-w-0 flex-1"><b>Signed out.</b> To remove sosie.page's access on every device, open <a class="auth-link" href={SETTINGS} target="_blank" rel="noreferrer">GitHub settings</a>.</span>
    </div>
  {:else if view.out === "unconfirmed"}
    <div role="status" class="demo-banner bg-accent-muted" data-auth-banner="out">
      <span class="text-accent"><Icon name="info" /></span>
      <span class="min-w-0 flex-1">Sign-out is not confirmed yet.</span>
      <button type="button" class="auth-ghost" data-auth="retry" disabled={view.busy} onclick={account.retry}>Retry</button>
    </div>
  {:else if unknown}
    <div role="status" class="demo-banner flex-wrap bg-accent-muted" data-auth-banner="out">
      <span class="text-accent"><Icon name="info" /></span>
      <span class="min-w-0 flex-1"
        ><b>Sign-out is not confirmed in this tab.</b> If it stays, clear this site's data or remove the app in
        <a class="auth-link" href={SETTINGS} target="_blank" rel="noreferrer">GitHub settings</a>.</span
      >
      <button type="button" class="auth-ghost" data-auth="sign-out-again" onclick={account.signOut}>Sign out again</button>
    </div>
  {/if}
  {#if view.notice}
    <div role="status" class="demo-banner bg-accent-muted" data-auth-banner="notice">
      <span class="text-accent"><Icon name="info" /></span>
      <span class="min-w-0 flex-1">{NOTICE_COPY[view.notice]}</span>
    </div>
  {/if}
{/if}
