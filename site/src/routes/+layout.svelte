<script lang="ts">
  import "virtual:sosie/primer.css";
  import "../app.css";
  import { ModeWatcher } from "mode-watcher";
  import type { Snippet } from "svelte";
  import ThemeToggle from "#lib/theme-toggle.svelte";

  let { children }: { children: Snippet } = $props();
</script>

<ModeWatcher disableTransitions={false} />

<div class="mx-auto flex min-h-dvh max-w-3xl flex-col px-4 sm:px-6">
  <header class="flex items-center justify-between border-b border-line-muted py-4">
    <a href="/" class="text-lg font-semibold">sosie</a>
    <ThemeToggle />
  </header>
  <main class="flex-1 py-10">
    {@render children()}
  </main>
  <footer class="flex gap-4 border-t border-line-muted py-6 text-sm text-fg-muted">
    <a href="https://github.com/stickerdaniel/sosie" class="hover:text-fg">Source on GitHub</a>
    <a href="/licences" class="hover:text-fg">Licences</a>
  </footer>
</div>
