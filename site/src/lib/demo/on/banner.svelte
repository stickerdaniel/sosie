<script lang="ts">
  import type { Snippet } from "svelte";
  import type { ClassValue } from "svelte/elements";
  import Icon, { type Name } from "#lib/icon.svelte";

  type Props = {
    icon: Name;
    role?: "status";
    class?: ClassValue;
    children: Snippet;
    action?: Snippet;
  } & { [attribute: `data-${string}`]: string };

  let { icon, role, class: extra, children, action, ...data }: Props = $props();
</script>

<div {role} class={["demo-banner bg-accent-muted", extra]} {...data}>
  <span class="flex min-w-6.5 flex-1 items-start gap-2.5">
    <span class="mt-px text-accent"><Icon name={icon} /></span>
    <span class="min-w-0">{@render children()}</span>
  </span>
  {@render action?.()}
</div>
