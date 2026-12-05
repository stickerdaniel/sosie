<script lang="ts">
  import { ToggleGroup } from "bits-ui";
  import { mode, systemPrefersMode } from "mode-watcher";
  import { onDestroy, onMount } from "svelte";
  import { replaceState } from "$app/navigation";
  import { page } from "$app/state";
  import type { PackFile } from "#lib/sosie/assets.ts";
  import type { Redrawn } from "#lib/sosie/client.ts";
  import type { ErrorFields, Fallback, Progress, Theme, View } from "#lib/sosie/job.ts";
  import CardFrame from "#lib/card-frame.svelte";
  import Icon from "#lib/icon.svelte";
  import type { HeroProps } from "../seam.ts";
  import { CHIPS } from "./chips.ts";
  import { errorCopy, FALLBACK_COPY, warningCopy } from "./copy.ts";
  import { accepted } from "./link.ts";
  import { cancel, redraw, run, takeAddress, warm } from "./session.ts";
  import Stop from "./stop.svelte";

  let { renders, alt }: HeroProps = $props();

  const NARROW = 390;
  const WIDE = 1011;
  const THEMES: Record<Theme, string> = { dark: "Dark", light: "Light" };
  const WIDTHS: Record<number, string> = { [NARROW]: "Narrow", [WIDE]: "Wide" };
  const KINDS: Record<string, string> = { comment: "Comment", markdown: "Body only", "review-comment": "Review comment", review: "Review" };
  const PACKS: Record<PackFile, string> = {
    "NotoColorEmoji.ttf": "the emoji font",
    "NotoSansCJK-Regular.ttc": "the CJK font",
    "NotoSansArabic-Regular.ttf": "the Arabic font",
    "NotoSansHebrew-Regular.ttf": "the Hebrew font",
    "LiberationMono-Italic.ttf": "the italic code font",
    "LiberationMono-BoldItalic.ttf": "the bold italic code font",
  };
  const RATE = new Set(["rate-limited", "rate-limited-secondary"]);

  type Rendered = { url: string; pixels: { width: number; height: number }; view: View; label: string; source: string };
  type Stage = { kind: "hero" } | { kind: "busy" } | { kind: "empty" } | { kind: "text"; text: string } | ({ kind: "image" } & Rendered);
  type Banner = { kind: "error"; error: ErrorFields } | { kind: "warnings"; codes: string[] } | { kind: "fallback"; fallback: Fallback };

  let input = $state("");
  let strip = $state<{ line: string; percent: number }>();
  let said = $state("");
  let banner = $state<Banner>();
  let stage = $state<Stage>({ kind: "hero" });
  let chosenTheme = $state<Theme>();
  let chosenWidth = $state<number>();
  let auto = $state<number>();
  let mounted = $state(false);
  let link = $state<string>();
  let current = 0;
  let alive = true;
  let owned: string | undefined;
  let pending: string | undefined;

  const theme = $derived<Theme | undefined>(chosenTheme ?? (mounted ? (mode.current ?? "light") : undefined));
  const width = $derived(chosenWidth ?? auto);
  const view = (): View => ({ theme: theme ?? "light", width: width ?? NARROW });
  const shownTheme = $derived(stage.kind === "image" ? stage.view.theme : theme);
  const shownWidth = $derived(stage.kind === "image" ? stage.view.width : width);
  const forced = $derived(chosenWidth !== undefined || (theme && systemPrefersMode.current && theme !== systemPrefersMode.current));
  const prebuilt = $derived(renders.images[width ?? WIDE]![theme ?? "light"]);
  const narrow = $derived(renders.images[NARROW]!);
  const wide = $derived(renders.images[WIDE]!);
  const mb = (bytes: number) => (bytes / 1e6).toFixed(1);
  const requests = (count: number) => `${count} GitHub ${count === 1 ? "request" : "requests"}`;

  function revoke(): void {
    if (owned) URL.revokeObjectURL(owned);
    owned = undefined;
  }

  function dropPending(): void {
    if (pending) URL.revokeObjectURL(pending);
    pending = undefined;
  }

  function writeAddress(next: string): void {
    const address = new URL(location.href);
    address.searchParams.set("url", next);
    replaceState(address, page.state);
  }

  function progress(update: Progress): void {
    if (update.stage === "module") {
      strip = { line: `Loading the renderer, ${mb(update.loaded)} of ${mb(update.total)} MB`, percent: Math.round((70 * update.loaded) / update.total) };
      said = "Loading the renderer";
    } else if (update.stage === "resolve") {
      strip = { line: `Fetching from GitHub, ${requests(update.fetches)}`, percent: Math.min(90, 70 + 4 * update.fetches) };
      said = "Fetching from GitHub";
    } else if (update.stage === "text") {
      stage = { kind: "text", text: update.text };
      strip = { line: `Showing the text while ${PACKS[update.pending[0]!]} loads`, percent: 0 };
      said = "Showing the text";
    } else if (update.stage === "pack") {
      strip = { line: `Loading ${PACKS[update.file]}, ${mb(update.loaded)} of ${mb(update.total)} MB`, percent: Math.round((100 * update.loaded) / update.total) };
      said = `Loading ${PACKS[update.file]}`;
    } else if (update.stage === "render") {
      strip = { line: "Drawing", percent: 95 };
      said = "Drawing";
    }
  }

  function failed(error: ErrorFields): void {
    revoke();
    strip = undefined;
    said = "";
    stage = { kind: "empty" };
    banner = { kind: "error", error };
  }

  async function show(token: number, drawn: Extract<Redrawn, { kind: "image" }>): Promise<void> {
    dropPending();
    const url = URL.createObjectURL(drawn.image.png);
    pending = url;
    const probe = new Image();
    probe.src = url;
    let decoded = true;
    try {
      await probe.decode();
    } catch {
      decoded = false;
    }
    if (pending === url) pending = undefined;
    if (token !== current || !alive) {
      URL.revokeObjectURL(url);
      return;
    }
    if (!decoded) {
      URL.revokeObjectURL(url);
      failed({ code: "png-invalid", message: "", sosieError: false });
      return;
    }
    revoke();
    owned = url;
    const kind = String((JSON.parse(drawn.resolved) as { kind?: unknown }).kind);
    const label = `${KINDS[kind] ?? "Comment"}, ${requests(drawn.counts.fetches)}`;
    stage = { kind: "image", url, pixels: drawn.image.pixels, view: drawn.image.view, label, source: kind };
    strip = undefined;
    const codes = [...new Set(drawn.image.warnings.map((warning) => warning.code))];
    banner = codes.length ? { kind: "warnings", codes } : undefined;
    performance.mark("sosie-image");
    said = "Image ready";
  }

  async function start(text: string): Promise<void> {
    const next = accepted(text);
    const token = ++current;
    if (!next) {
      cancel();
      failed({ code: "url-unsupported", message: "", sosieError: false });
      return;
    }
    performance.mark("sosie-enter");
    strip = { line: "Loading the renderer", percent: 0 };
    said = "Loading the renderer";
    dropPending();
    revoke();
    stage = { kind: "busy" };
    banner = undefined;
    link = next;
    input = next;
    writeAddress(next);
    let first = true;
    const shown = await run(next, view(), (update) => {
      if (token !== current || !alive) return;
      if (first) performance.mark("sosie-progress");
      first = false;
      progress(update);
    });
    if (token !== current || !alive) return;
    if (shown.kind === "image") await show(token, shown);
    else if (shown.kind === "text") {
      stage = { kind: "text", text: shown.fallback.text };
      strip = undefined;
      banner = { kind: "fallback", fallback: shown.fallback };
      said = "Showing the text";
    } else if (shown.kind === "error") failed(shown.error);
  }

  async function changeView(next: Partial<View>): Promise<void> {
    if (stage.kind !== "image") return;
    const token = ++current;
    dropPending();
    const drawn = await redraw({ ...stage.view, ...next });
    if (token !== current || !alive) return;
    if (drawn.kind === "image") await show(token, drawn);
    else if (drawn.kind === "error") failed(drawn.error);
  }

  onMount(() => {
    const narrowViewport = matchMedia("(max-width: 899px)");
    const follow = () => (auto = narrowViewport.matches ? NARROW : WIDE);
    follow();
    narrowViewport.addEventListener("change", follow);
    mounted = true;
    warm();
    if (takeAddress()) {
      const values = new URL(location.href).searchParams.getAll("url");
      if (values.length === 1 && accepted(values[0]!)) {
        input = values[0]!;
        void start(values[0]!);
      }
    }
    return () => narrowViewport.removeEventListener("change", follow);
  });

  onDestroy(() => {
    alive = false;
    cancel();
    dropPending();
    revoke();
  });
</script>

<div class="mb-2.5 flex flex-wrap items-center gap-1.5" role="group" aria-label="Example links">
  <span class="mr-0.5 text-[12.5px] leading-none font-semibold text-fg-muted">Try one:</span>
  {#each CHIPS as chip (chip.link)}
    <button
      type="button"
      class="demo-chip"
      disabled={!mounted}
      onclick={() => {
        input = chip.link;
        void start(chip.link);
      }}>{chip.label}</button
    >
  {/each}
</div>

<CardFrame>
  <div class="overflow-hidden rounded-[20px] border border-hairline bg-canvas shadow-card" data-demo-ready={mounted || undefined}>
    <form
      novalidate
      class="border-b border-hairline bg-canvas-muted p-2 min-[900px]:p-2.5"
      onsubmit={(event) => {
        event.preventDefault();
        void start(input);
      }}
    >
      <div class="flex h-[42px] items-center gap-2 rounded-[11px] bg-inset pr-1 pl-3 text-fg-muted shadow-[inset_0_0_0_1px_var(--color-line-muted)]">
        <Icon name="link" />
        <label for="demo-url" class="sr-only">GitHub link</label>
        <input
          id="demo-url"
          type="url"
          inputmode="url"
          name="url"
          autocomplete="off"
          spellcheck="false"
          placeholder="Paste a link to a GitHub comment, review or review comment"
          bind:value={input}
          class="h-full min-w-0 flex-1 rounded-md bg-transparent text-sm font-medium text-fg placeholder:text-fg-muted focus-visible:outline-offset-0 min-[900px]:text-[14.5px]"
        />
        <button type="submit" class="demo-render" disabled={!mounted}>Render</button>
      </div>
    </form>

    <p role="status" class="sr-only">{said}</p>

    {#if strip}
      <div class="grid gap-[7px] border-b border-hairline bg-canvas-muted px-3 py-2.5 text-[13px]" data-demo-strip>
        <span>{strip.line}</span>
        <progress max="100" value={strip.percent} aria-label="Progress" class="demo-track"></progress>
      </div>
    {/if}

    {#if banner?.kind === "error"}
      <div role="alert" class="demo-banner bg-danger-muted" data-demo-banner="error">
        <span class="text-danger"><Icon name={RATE.has(banner.error.code) ? "clock" : "alert"} /></span>
        {#if RATE.has(banner.error.code)}
          <Stop error={banner.error} />
        {:else}
          <span class="min-w-0 flex-1">{errorCopy(banner.error.code)}</span>
        {/if}
      </div>
    {:else if banner?.kind === "warnings"}
      <div class="demo-banner bg-attention-muted" data-demo-banner="warnings">
        <span class="text-attention"><Icon name="alert" /></span>
        <ul class="min-w-0 flex-1">
          {#each banner.codes as code (code)}<li>{warningCopy(code)}</li>{/each}
        </ul>
      </div>
    {:else if banner?.kind === "fallback"}
      <div class="demo-banner bg-accent-muted" data-demo-banner="fallback">
        <span class="text-accent"><Icon name="info" /></span>
        <span class="min-w-0 flex-1">{FALLBACK_COPY[banner.fallback.reason]}</span>
        {#if link}
          <button type="button" class="render-download h-[30px]" onclick={() => link && void start(link)}>Try again</button>
        {/if}
      </div>
    {/if}

    {#if stage.kind === "hero" || stage.kind === "image"}
      <div class="flex flex-wrap items-center gap-2 border-b border-hairline p-2">
        <ToggleGroup.Root
          type="single"
          value={shownTheme}
          onValueChange={(value) => {
            if (value !== "light" && value !== "dark") return;
            chosenTheme = value;
            void changeView({ theme: value });
          }}
          aria-label="Render theme"
          class="inline-flex rounded-[9px] border border-line-muted bg-inset p-[3px]"
        >
          {#each ["dark", "light"] as const as item (item)}
            <ToggleGroup.Item value={item} class="render-toggle">{THEMES[item]}</ToggleGroup.Item>
          {/each}
        </ToggleGroup.Root>
        <ToggleGroup.Root
          type="single"
          value={shownWidth === undefined ? undefined : String(shownWidth)}
          onValueChange={(value) => {
            if (value !== String(NARROW) && value !== String(WIDE)) return;
            chosenWidth = Number(value);
            void changeView({ width: chosenWidth });
          }}
          aria-label="Render width"
          class="inline-flex rounded-[9px] border border-line-muted bg-inset p-[3px]"
        >
          {#each [NARROW, WIDE] as item (item)}
            <ToggleGroup.Item value={String(item)} class="render-toggle">{WIDTHS[item]}</ToggleGroup.Item>
          {/each}
        </ToggleGroup.Root>
      </div>
    {/if}

    <div
      data-render-theme={stage.kind === "image" ? stage.view.theme : theme}
      class="dot-grid flex justify-center overflow-hidden bg-canvas px-3 py-6 min-[900px]:px-10 min-[900px]:pt-[52px] min-[900px]:pb-14"
    >
      {#if stage.kind === "hero"}
        {#if forced}
          <img src={prebuilt.webp} width={prebuilt.width} height={prebuilt.height} alt={alt[theme ?? "light"]} fetchpriority="high" data-hero class="render" />
        {:else}
          <picture>
            <source media="(prefers-color-scheme: dark) and (max-width: 899px)" srcset={narrow.dark.webp} width={narrow.dark.width} height={narrow.dark.height} />
            <source media="(prefers-color-scheme: dark)" srcset={wide.dark.webp} width={wide.dark.width} height={wide.dark.height} />
            <source media="(max-width: 899px)" srcset={narrow.light.webp} width={narrow.light.width} height={narrow.light.height} />
            <img src={wide.light.webp} width={wide.light.width} height={wide.light.height} alt={alt[theme ?? "light"]} fetchpriority="high" data-hero class="render" />
          </picture>
        {/if}
      {:else if stage.kind === "image"}
        <img
          src={stage.url}
          width={stage.view.width}
          height={Math.round((stage.pixels.height * stage.view.width) / stage.pixels.width)}
          alt="{stage.label.split(',')[0]} drawn by sosie in GitHub's {stage.view.theme} theme"
          data-demo-image
          class="render"
        />
      {:else if stage.kind === "text"}
        <div class="w-full max-w-[640px] rounded-[10px] border border-line-muted bg-canvas px-3.5 py-3 text-sm leading-normal whitespace-pre-wrap text-fg" data-demo-text>{stage.text}</div>
      {:else}
        <p class="py-6 text-[13px] text-fg-muted">{stage.kind === "busy" ? "The image appears here." : "No image."}</p>
      {/if}
    </div>

    {#if stage.kind === "hero" || stage.kind === "image"}
      <div class="flex items-center justify-between gap-2.5 border-t border-hairline bg-canvas-muted p-2.5">
        <span class="min-w-0 truncate text-[12.5px] text-fg-muted" data-demo-label>{stage.kind === "image" ? stage.label : "Review comment"}</span>
        {#if stage.kind === "image"}
          <a href={stage.url} download="sosie-{stage.source}-{stage.view.theme}-{stage.view.width}.png" class="render-download"><Icon name="download" size={14} />Download PNG</a>
        {:else}
          <a href={prebuilt.png} download="thread-{theme ?? 'light'}.png" class="render-download"><Icon name="download" size={14} />Download PNG</a>
        {/if}
      </div>
    {/if}
  </div>
</CardFrame>

<p class="mt-2.5 text-[13px] leading-[1.45] text-fg-muted">
  Takes issue comments, pull request comments, review comments and whole reviews at the pull request's current head. sosie reads and posts nothing.
</p>
