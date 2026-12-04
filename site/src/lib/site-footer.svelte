<script lang="ts">
  import { onMount } from "svelte";
  import { release, year as built } from "virtual:sosie/identity";

  let year = $state(built);
  onMount(() => (year = new Date().getFullYear()));

  const links = [
    { href: "/llms.txt", label: "LLMs" },
    { href: release.repository, label: "GitHub" },
    { href: `${release.repository}/releases/latest`, label: "Releases" },
  ];
</script>

<footer class="flex justify-between gap-3 border-t border-hairline px-[22px] pt-6 pb-10 text-sm leading-[1.4] font-medium text-fg-muted">
  <p class="flex items-center gap-2 tabular-nums min-[900px]:gap-3">
    <span aria-hidden="true" class="size-3 rounded-full bg-fg/20"></span>{year} Daniel Sticker
  </p>
  <ul class="flex items-center gap-3 min-[900px]:gap-[26px]">
    {#each links as link (link.href)}
      <li><a href={link.href} class="hover:text-fg">{link.label}</a></li>
    {/each}
  </ul>
</footer>
