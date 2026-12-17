<script lang="ts">
  let { url }: { url: string } = $props();
</script>

<div class="flex px-2 py-3 min-[900px]:px-[13px]">
  <a
    href={url}
    class="field-surface min-w-0 flex-1 rounded-[11px] px-3.5 text-sm leading-none font-medium text-fg shadow-[inset_0_0_0_1px_var(--color-line-muted)] min-[900px]:text-[14.5px]"
  >
    <span class="truncate">{url.replace(/^https:\/\//, "")}</span>
  </a>
</div>
