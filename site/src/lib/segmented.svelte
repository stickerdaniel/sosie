<script lang="ts">
  import { ToggleGroup } from "bits-ui";

  let {
    items,
    label,
    value = $bindable(),
    onValueChange,
    disabled = false,
    compact = false,
  }: {
    items: Record<string, string>;
    label: string;
    value?: string;
    onValueChange?: (value: string) => void;
    disabled?: boolean;
    compact?: boolean;
  } = $props();
</script>

<ToggleGroup.Root
  type="single"
  bind:value
  {onValueChange}
  aria-label={label}
  {disabled}
  class="inline-flex rounded-[9px] border border-line-muted bg-inset p-[3px] {compact ? '@max-[416px]:p-0.5' : ''}"
>
  {#each Object.entries(items) as [item, name] (item)}
    <ToggleGroup.Item value={item} class="render-toggle {compact ? '@max-[416px]:px-1.5' : ''}">{name}</ToggleGroup.Item>
  {/each}
</ToggleGroup.Root>
