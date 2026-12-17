<script lang="ts">
  import { Account } from "virtual:sosie/demo";
  import { release } from "virtual:sosie/identity";
  import Icon from "#lib/icon.svelte";
  import ThemeToggle from "#lib/theme-toggle.svelte";
</script>

<header class="flex items-center justify-between gap-3 px-3 py-[17px] min-[900px]:px-5">
  <a href="/" aria-label="sosie home" class="ml-2 inline-flex items-center gap-[9px] text-[22px] leading-none font-[680] tracking-[-0.025em] text-fg min-[900px]:ml-0">
    <Icon name="logo" size={22} />sosie
  </a>
  <div class="flex items-center gap-1">
    <a href={release.repository} aria-label="sosie on GitHub" class="header-icon">
      <Icon name="github" size={20} />
    </a>
    <ThemeToggle />
    {#if Account}<Account />{/if}
  </div>
</header>
