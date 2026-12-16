<script lang="ts">
  import { Switch } from "bits-ui";
  import { mode, setMode } from "mode-watcher";
  import Icon from "#lib/icon.svelte";
</script>

<Switch.Root
  checked={mode.current === "dark"}
  onCheckedChange={(dark) => setMode(dark ? "dark" : "light")}
  aria-label="Dark theme"
  class="header-icon cursor-pointer"
>
  <span class="hidden dark:inline"><Icon name="sun" size={22} /></span>
  <span class="dark:hidden"><Icon name="moon" size={20} /></span>
</Switch.Root>
