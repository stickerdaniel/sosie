<script lang="ts">
  import { Tabs } from "bits-ui";
  import { release } from "virtual:sosie/identity";
  import { tabs, widest } from "virtual:sosie/install";
  import Icon from "#lib/icon.svelte";

  let { id }: { id?: string } = $props();

  let active = $state(tabs[0]!.label);
  let copied = $state<string>();
  const parts = (command: string) => command.split(/(https:\/\/\S+)/).filter(Boolean);

  function fade(node: HTMLElement) {
    const update = () => node.toggleAttribute("data-more", node.scrollLeft + node.clientWidth < node.scrollWidth - 1);
    const resize = new ResizeObserver(update);
    resize.observe(node);
    node.addEventListener("scroll", update, { passive: true });
    return {
      destroy() {
        resize.disconnect();
        node.removeEventListener("scroll", update);
      },
    };
  }

  async function copy() {
    await navigator.clipboard.writeText(tabs.find((tab) => tab.label === active)!.command);
    copied = active;
  }
</script>

<Tabs.Root {id} bind:value={active} class="mx-auto mt-[30px] w-fit max-w-full scroll-mt-6 text-left min-[900px]:mt-10">
  <div class="mb-2 flex flex-wrap items-center gap-0.5">
    <Tabs.List aria-label="Install" class="flex gap-0.5">
      {#each tabs as tab (tab.label)}
        <Tabs.Trigger
          value={tab.label}
          class="cursor-pointer rounded-full px-[11px] py-1.5 max-[359px]:px-2 text-[13px] leading-[1.2] font-[550] text-fg-muted hover:text-fg data-[state=active]:bg-hairline data-[state=active]:text-fg"
          >{tab.label}</Tabs.Trigger
        >
      {/each}
    </Tabs.List>
    <a
      href="{release.repository}/releases/latest"
      aria-label="All archives"
      class="ml-auto inline-flex items-center gap-1 px-0.5 py-1.5 text-[13px] leading-[1.2] font-medium text-fg-muted hover:text-fg"
      >All<span class="max-[399px]:hidden">&nbsp;archives</span><Icon name="chev" size={12} /></a
    >
  </div>
  <div class="relative flex items-center rounded-xl border border-line-muted bg-canvas-muted shadow-card">
    <div class="min-w-0 flex-1">
      <span aria-hidden="true" class="invisible block h-0 overflow-hidden pl-4 font-mono text-[13px] font-medium whitespace-pre">$ {widest}</span>
      {#each tabs as tab (tab.label)}
        <Tabs.Content
          value={tab.label}
          class="w-0 min-w-full overflow-x-auto rounded-l-xl [scrollbar-width:none] data-more:not-focus-visible:mask-r-from-[calc(100%-40px)]"
        >
          {#snippet child({ props })}
            <div {...props} use:fade>
              <pre
            class="py-[13px] pl-4 font-mono text-[13px] leading-normal font-medium whitespace-pre text-fg"><code
              ><span class="text-fg-muted select-none">$ </span>{#each parts(tab.command) as part, index (index)}{#if part.startsWith("https://")}<span
                    class="text-string">{part}</span
                  >{:else}{part}{/if}{/each}</code
            ></pre>
            </div>
          {/snippet}
        </Tabs.Content>
      {/each}
    </div>
    <button
      type="button"
      onclick={copy}
      aria-label={copied === active ? "Copied" : "Copy"}
      class="mr-1.5 ml-1 inline-flex size-[34px] shrink-0 cursor-pointer items-center justify-center rounded-lg bg-raised text-fg-muted shadow-[inset_0_0_0_1px_var(--color-hairline)] hover:text-fg"
    >
      <Icon name={copied === active ? "check" : "copy"} size={15} />
    </button>
  </div>
</Tabs.Root>
