<script lang="ts">
  import { Toggle } from "bits-ui";
  import { mode, setMode } from "mode-watcher";
</script>

<Toggle.Root
  pressed={mode.current === "dark"}
  onPressedChange={(dark) => setMode(dark ? "dark" : "light")}
  class="rounded-md border border-line px-3 py-1.5 text-sm text-fg-muted hover:text-fg focus-visible:outline-2 focus-visible:outline-accent"
>
  Dark theme
</Toggle.Root>
