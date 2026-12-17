<script lang="ts">
  import { onMount } from "svelte";
  import Icon from "#lib/icon.svelte";
  import { type Account, useAccount } from "./account.svelte.ts";

  let account = $state<Account>();
  let expanded = $state(false);
  let root = $state<HTMLElement>();
  let pill = $state<HTMLButtonElement>();

  onMount(() => {
    account = useAccount();
  });

  const view = $derived(account?.view);
  const kind = $derived(view?.tab.kind ?? "anon");
  const menu = $derived(kind === "signed-in" || kind === "unavailable");
  const open = $derived(expanded && menu);
  const hidden = $derived(account !== undefined && kind === "anon" && !account.canSignIn);

  function press(): void {
    if (menu) expanded = !open;
    else account?.signIn();
  }

  function close(focus: boolean): void {
    expanded = false;
    if (focus) pill?.focus();
  }

  function outside(event: Event): void {
    if (open && !root?.contains(event.target as Node)) close(false);
  }
</script>

<svelte:window
  onpointerdown={outside}
  onkeydown={(event) => {
    if (open && event.key === "Escape") close(true);
  }}
/>

<div
  bind:this={root}
  {hidden}
  class="relative mr-2 ml-1.5 min-[900px]:mr-0"
  data-auth-tab={view?.tab.kind}
  data-auth-out={view?.out}
  data-auth-notice={view ? (view.notice ?? "") : undefined}
  data-auth-busy={view?.busy}
  data-auth-login={account ? (account.login ?? "") : undefined}
  onfocusout={(event) => {
    if (open && !root?.contains(event.relatedTarget as Node | null)) close(false);
  }}
>
  <button
    bind:this={pill}
    type="button"
    class="inline-flex h-10 cursor-pointer items-center gap-1.5 rounded-full border border-line bg-canvas-muted px-4 text-[13px] leading-[1.3] font-medium whitespace-nowrap text-fg shadow-mini hover:bg-hairline disabled:cursor-default aria-expanded:bg-hairline"
    data-auth="account"
    aria-expanded={menu ? open : undefined}
    aria-controls={menu ? "account-menu" : undefined}
    disabled={kind === "restoring" || (kind === "anon" && view?.busy)}
    onclick={press}
  >
    {#if view?.tab.kind === "signed-in"}
      <span class="max-w-[104px] truncate min-[900px]:max-w-[160px]">{view.tab.login}</span>
    {:else if kind === "unavailable"}
      Account
    {:else}
      Sign in
    {/if}
    {#if menu}
      <span class="inline-flex rotate-90 text-fg-muted"><Icon name="chev" size={12} /></span>
    {/if}
  </button>
  {#if account && view && menu}
    <div
      id="account-menu"
      hidden={!open}
      class="absolute top-[calc(100%+6px)] right-0 z-10 w-[236px] rounded-xl border border-line bg-canvas p-1 text-[13px] leading-[1.4] shadow-float"
    >
      {#if view.tab.kind === "signed-in"}
        <p class="px-2.5 pt-[7px] pb-[9px]">
          <span class="block text-[12.5px] text-fg-muted">Signed in as</span>
          <b class="block truncate text-sm font-[620] text-fg">{view.tab.login}</b>
        </p>
        {#if view.out === "unknown"}
          <p class="px-2.5 pb-2 text-fg-muted">This browser is signed in. The sign-out you asked for is not confirmed.</p>
        {/if}
      {:else}
        <p class="px-2.5 pt-[7px] pb-[9px] text-fg-muted">The GitHub sign-in is temporarily unavailable.</p>
      {/if}
      <hr class="-mx-1 mt-0.5 mb-1 border-hairline" />
      {#if view.tab.kind === "unavailable"}
        <button type="button" class="account-item" data-auth="retry" disabled={view.busy} onclick={account.retry}>Retry</button>
      {/if}
      <button type="button" class="account-item" data-auth="sign-out"
        onclick={() => {
          close(true);
          account?.signOut();
        }}>Sign out</button>
    </div>
  {/if}
</div>
