<script lang="ts">
  import { onMount } from "svelte";
  import Icon from "#lib/icon.svelte";
  import { type Account, useAccount } from "./account.svelte.ts";

  let account = $state<Account>();

  onMount(() => {
    account = useAccount();
  });

  const view = $derived(account?.view);
  const shown = $derived(view?.tab.kind === "signed-in" || view?.tab.kind === "unavailable");
</script>

{#if account && view}
  <div
    hidden={!shown}
    class="mx-2 flex flex-wrap items-center justify-between gap-x-3 gap-y-1.5 border-t border-dashed border-line-muted pt-[9px] pb-2.5 text-[13px] min-[900px]:mx-[13px]"
    data-auth-tab={view.tab.kind}
    data-auth-out={view.out}
    data-auth-notice={view.notice ?? ""}
    data-auth-busy={view.busy}
    data-auth-login={account.login ?? ""}
  >
    {#if view.tab.kind === "signed-in"}
      <span class="inline-flex min-w-0 items-center gap-1.5 text-fg-muted">
        <Icon name="person" size={14} />
        <span class="truncate">Signed in as <b class="font-semibold text-fg">{view.tab.login}</b></span>
      </span>
    {:else if view.tab.kind === "unavailable"}
      <span class="min-w-0 flex-1 text-fg-muted">The GitHub sign-in is temporarily unavailable.</span>
    {/if}
    <span class="flex items-center gap-3">
      {#if view.tab.kind === "unavailable"}
        <button type="button" class="auth-ghost" data-auth="retry" disabled={view.busy} onclick={account.retry}>Retry</button>
      {/if}
      {#if shown}
        <button type="button" class="auth-ghost" data-auth="sign-out" onclick={account.signOut}>Sign out</button>
      {/if}
    </span>
    {#if view.tab.kind === "signed-in" && view.out === "unknown"}
      <p class="basis-full text-fg-muted">This browser is signed in. The sign-out you asked for is not confirmed.</p>
    {/if}
  </div>
{/if}
