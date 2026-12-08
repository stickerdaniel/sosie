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
  import GuideRule from "#lib/guide-rule.svelte";
  import Icon from "#lib/icon.svelte";
  import type { HeroProps } from "../seam.ts";
  import { cachedImage, saveImage, type CachedImage } from "./cache.ts";
  import { CHIPS } from "./chips.ts";
  import { errorCopy, FALLBACK_COPY, warningCopy } from "./copy.ts";
  import { accepted } from "./link.ts";
  import Reveal, { type Phase } from "./reveal.svelte";
  import { cancel, redraw, run, takeAddress, warm } from "./session.ts";
  import { slot } from "./slot.ts";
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

  type Rendered = { url: string; pixels: { width: number; height: number }; view: View; source: string; restored?: string };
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
  let pendingView: View | undefined;
  let fullSize = $state<HTMLDialogElement>();
  let frame = $state<HTMLDivElement>();
  let job = $state(0);
  let field = $state<{ width: number; height: number }>();
  let phase = $state<Phase>("done");

  const theme = $derived<Theme | undefined>(chosenTheme ?? (mounted ? (mode.current ?? "light") : undefined));
  const width = $derived(chosenWidth ?? auto);
  const view = (): View => ({ theme: theme ?? "light", width: width ?? NARROW });
  const shownTheme = $derived(stage.kind === "image" ? stage.view.theme : theme);
  const shownWidth = $derived(stage.kind === "image" ? stage.view.width : width);
  const swap = $derived(stage.kind === "busy" ? "loading" : phase === "revealed" || phase === "done" ? phase : "sizing");
  const controlsReady = $derived(stage.kind === "hero" || stage.kind === "image");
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
    dropPending();
    revoke();
    pendingView = undefined;
    strip = undefined;
    said = "";
    stage = { kind: "empty" };
    banner = { kind: "error", error };
  }

  async function show(token: number, image: CachedImage, reuse: boolean): Promise<boolean> {
    dropPending();
    const url = URL.createObjectURL(image.png);
    pending = url;
    const probe = new Image();
    probe.src = url;
    try {
      await probe.decode();
    } catch {
      if (pending === url) dropPending();
      return false;
    }
    if (token !== current || !alive) return false;
    if (!reuse && link) await saveImage(link, image);
    if (token !== current || !alive) return false;
    if (pending === url) pending = undefined;
    revoke();
    owned = url;
    const { view, source, codes, resolved } = image;
    const pixels = { width: probe.naturalWidth, height: probe.naturalHeight };
    if (reuse) {
      chosenTheme = view.theme;
      chosenWidth = view.width;
    }
    stage = { kind: "image", url, pixels, view, source, ...(reuse ? { restored: resolved } : {}) };
    banner = codes.length ? { kind: "warnings", codes } : undefined;
    performance.mark("sosie-image");
    said = "Image ready";
    return true;
  }

  async function showDrawn(token: number, drawn: Extract<Redrawn, { kind: "image" }>): Promise<void> {
    const { resolved, image: { png, view, warnings } } = drawn;
    const source = String((JSON.parse(resolved) as { kind?: unknown }).kind);
    const codes = [...new Set(warnings.map((warning) => warning.code))];
    const shown = await show(token, { png, view, resolved, source, codes }, false);
    if (!shown && token === current && alive) failed({ code: "png-invalid", message: "", sosieError: false });
  }

  async function start(text: string, reuse = false): Promise<void> {
    const target = accepted(text);
    const token = ++current;
    pendingView = undefined;
    if (!target) {
      cancel();
      failed({ code: "url-unsupported", message: "", sosieError: false });
      return;
    }
    const next = target.link;
    performance.mark("sosie-enter");
    dropPending();
    revoke();
    job += 1;
    field = reuse ? undefined : slot(target.shape, view().width);
    stage = { kind: "busy" };
    banner = undefined;
    link = next;
    input = next;
    writeAddress(next);
    if (reuse) {
      cancel();
      strip = undefined;
      said = "";
      const saved = await cachedImage(next);
      if (token !== current || !alive) return;
      field = slot(target.shape, (saved?.view ?? view()).width);
      if (saved && await show(token, saved, true)) return;
      if (token !== current || !alive) return;
    }
    strip = { line: "Loading the renderer", percent: 0 };
    said = "Loading the renderer";
    let first = true;
    const shown = await run(reuse ? { link: next } : { link: next, refresh: true }, view(), (update) => {
      if (token !== current || !alive) return;
      if (first) performance.mark("sosie-progress");
      first = false;
      progress(update);
    });
    if (token !== current || !alive) return;
    if (shown.kind === "image") await showDrawn(token, shown);
    else if (shown.kind === "text") {
      stage = { kind: "text", text: shown.fallback.text };
      strip = undefined;
      banner = { kind: "fallback", fallback: shown.fallback };
      said = "Showing the text";
    } else if (shown.kind === "error") failed(shown.error);
  }

  async function changeView(next: Partial<View>): Promise<void> {
    if (stage.kind !== "image") return;
    const previous = pendingView ?? stage.view;
    const target = { ...previous, ...next };
    if (target.theme === previous.theme && target.width === previous.width) return;
    const token = ++current;
    dropPending();
    pendingView = target;
    const drawn = stage.restored ? await run({ resolved: stage.restored }, target, () => undefined) : await redraw(target);
    if (token !== current || !alive) return;
    if (drawn.kind === "image") await showDrawn(token, drawn);
    else if (drawn.kind === "error") failed(drawn.error);
    if (token === current) pendingView = undefined;
  }

  onMount(() => {
    const narrowViewport = matchMedia("(max-width: 899px)");
    const follow = () => (auto = narrowViewport.matches ? NARROW : WIDE);
    follow();
    narrowViewport.addEventListener("change", follow);
    mounted = true;
    const values = takeAddress() ? new URL(location.href).searchParams.getAll("url") : [];
    if (values.length === 1 && accepted(values[0]!)) void start(values[0]!, true);
    else warm();
    return () => narrowViewport.removeEventListener("change", follow);
  });

  onDestroy(() => {
    alive = false;
    cancel();
    dropPending();
    revoke();
  });
</script>

<CardFrame>
  <div data-demo-ready={mounted || undefined}>
    <form
      novalidate
      class="px-2 py-3 min-[900px]:px-[13px]"
      onsubmit={(event) => {
        event.preventDefault();
        void start(input);
      }}
    >
      <div class="flex h-[42px] items-center gap-2 rounded-[11px] bg-inset pr-1 pl-3 text-fg-muted shadow-[inset_0_0_0_1px_var(--color-line-muted)] focus-within:outline-2 focus-within:outline-offset-1 focus-within:outline-accent">
        <Icon name="link" />
        <label for="demo-url" class="sr-only">GitHub link</label>
        <input
          id="demo-url"
          type="url"
          inputmode="url"
          name="url"
          autocomplete="off"
          spellcheck="false"
          placeholder="Paste a GitHub link"
          bind:value={input}
          class="h-full min-w-0 flex-1 bg-transparent text-sm font-medium text-fg outline-none placeholder:text-fg-muted focus-visible:outline-none min-[900px]:text-[14.5px]"
        />
        <button type="submit" class="demo-render focus-visible:-outline-offset-4 focus-visible:outline-canvas" disabled={!mounted}>Render</button>
      </div>
      <div class="mt-2 flex gap-1.5 overflow-x-auto [scrollbar-width:none]" role="group" aria-label="Example links" tabindex="-1">
        {#each CHIPS as chip (chip.link)}
          <button
            type="button"
            class="demo-chip"
            disabled={!mounted}
            onclick={() => void start(chip.link, true)}>{chip.label}</button
          >
        {/each}
      </div>
    </form>

    <p role="status" class="sr-only">{said}</p>
    <GuideRule resize={{ edge: "top", frame: () => frame }} />

    <div
      data-render-theme={stage.kind === "image" ? stage.view.theme : theme}
      bind:this={frame}
      class="dot-grid mx-2 my-[7px] grid h-[var(--bench-h,342px)] max-h-[max(90svh,240px)] min-h-[240px] grid-rows-[auto_minmax(0,1fr)] overflow-hidden rounded-[15px] bg-canvas-muted min-[900px]:mx-[13px] min-[900px]:my-3 min-[900px]:h-[var(--bench-h,472px)]"
      data-demo-frame
    >
      {#if banner?.kind === "error"}
        <div role="alert" class="demo-banner bg-danger-muted" data-demo-banner="error">
          <span class="text-danger"><Icon name={RATE.has(banner.error.code) ? "clock" : "alert"} /></span>
          {#if RATE.has(banner.error.code)}
            <Stop error={banner.error} />
          {:else}
            <span class="min-w-0 flex-1">{errorCopy(banner.error.code)}</span>
          {/if}
        </div>
      {:else if banner?.kind === "fallback"}
        <div class="demo-banner bg-accent-muted" data-demo-banner="fallback">
          <span class="text-accent"><Icon name="info" /></span>
          <span class="min-w-0 flex-1">{FALLBACK_COPY[banner.fallback.reason]}</span>
          {#if link}
            <button type="button" class="render-download h-[30px]" onclick={() => link && void start(link)}>Try again</button>
          {/if}
        </div>
      {:else if stage.kind === "image" || stage.kind === "busy"}
        <div class="demo-banner relative min-h-[52px] justify-end bg-canvas-muted py-1.5" data-swap={swap}>
          {#if swap !== "done"}
            <div class="status" aria-hidden={stage.kind === "image" || undefined} data-demo-strip>
              <span>{strip?.line ?? "Loading image…"}</span>
              {#if strip}<progress max="100" value={strip.percent} aria-label="Progress" class="demo-track"></progress>{/if}
            </div>
          {/if}
          {#if stage.kind === "image"}
            <div class="swap flex min-w-0 flex-1 items-center justify-end gap-2.5" inert={swap !== "done"}>
              {#if banner?.kind === "warnings"}
                {@const manyWarnings = banner.codes.length > 2}
                <div class="flex min-w-0 flex-1 items-center gap-2 text-attention" data-demo-banner="warnings">
                  <Icon name="alert" />
                  <div class="max-h-24 overflow-y-auto focus-visible:-outline-offset-2" role="region" aria-label="Render warnings" {@attach (node) => { node.tabIndex = manyWarnings ? 0 : -1; }}>
                    <ul>
                      {#each banner.codes as code (code)}<li>{warningCopy(code)}</li>{/each}
                    </ul>
                  </div>
                </div>
              {/if}
              <button type="button" class="render-download shrink-0 max-[480px]:px-2" aria-label="Open full size" title="Open full size" onclick={(event) => { event.currentTarget.focus(); fullSize?.showModal(); }}>
                <Icon name="expand" size={14} /><span class="max-[480px]:hidden">Open full size</span>
              </button>
            </div>
          {/if}
        </div>
      {/if}

      <div
        class="row-start-2 min-h-0 overflow-y-auto overscroll-y-contain rounded-[15px] px-3 py-3.5 focus-visible:-outline-offset-2 min-[900px]:px-6 min-[900px]:py-4"
        role="region"
        aria-label="Image preview"
        {@attach (node) => { node.tabIndex = stage.kind === "image" || stage.kind === "text" ? 0 : -1; }}
      >
        {#if stage.kind === "hero"}
          {#if forced}
            <img src={prebuilt.webp} width={prebuilt.width} height={prebuilt.height} alt={alt[theme ?? "light"]} fetchpriority="high" data-hero class="render mx-auto max-h-full object-contain" />
          {:else}
            <picture>
              <source media="(prefers-color-scheme: dark) and (max-width: 899px)" srcset={narrow.dark.webp} width={narrow.dark.width} height={narrow.dark.height} />
              <source media="(prefers-color-scheme: dark)" srcset={wide.dark.webp} width={wide.dark.width} height={wide.dark.height} />
              <source media="(max-width: 899px)" srcset={narrow.light.webp} width={narrow.light.width} height={narrow.light.height} />
              <img src={wide.light.webp} width={wide.light.width} height={wide.light.height} alt={alt[theme ?? "light"]} fetchpriority="high" data-hero class="render mx-auto max-h-full object-contain" />
            </picture>
          {/if}
        {:else if stage.kind === "image" || stage.kind === "busy"}
          {#key job}
            {#if field}
              <Reveal
                slot={field}
                tone={stage.kind === "image" ? stage.view.theme : theme}
                image={stage.kind === "image"
                  ? { url: stage.url, width: Math.round(stage.pixels.width / 2), height: Math.round(stage.pixels.height / 2), alt: `${KINDS[stage.source] ?? "Comment"} drawn by sosie in GitHub's ${stage.view.theme} theme` }
                  : undefined}
                bind:phase
              />
            {/if}
          {/key}
        {:else if stage.kind === "text"}
          <div class="mx-auto w-full max-w-[640px] rounded-[10px] border border-line-muted bg-canvas px-3.5 py-3 text-sm leading-normal whitespace-pre-wrap text-fg" data-demo-text>{stage.text}</div>
        {:else}
          <p class="grid h-full place-items-center text-[13px] text-fg-muted">No image.</p>
        {/if}

        {#if stage.kind === "text" && strip}
          <div class="mx-auto mt-3 grid w-full max-w-[640px] gap-2 rounded-[10px] border border-line-muted bg-canvas p-3 text-[13px]" data-demo-strip>
            <span>{strip.line}</span>
            <progress max="100" value={strip.percent} aria-label="Progress" class="demo-track"></progress>
          </div>
        {/if}
      </div>
    </div>

    <GuideRule resize={{ edge: "bottom", frame: () => frame }} />
    <div class="@container flex flex-wrap items-center justify-between gap-2.5 px-2 py-2.5 max-[480px]:gap-1.5 min-[900px]:px-[13px]">
      <div class="flex max-w-full flex-wrap items-center gap-2 min-[900px]:gap-3.5 @max-[334px]:gap-1.5" class:opacity-50={!controlsReady}>
        <ToggleGroup.Root
          type="single"
          bind:value={() => shownTheme ?? "", (value) => {
            const selected = value || (pendingView && shownTheme);
            if (selected !== "light" && selected !== "dark") return;
            chosenTheme = selected;
            void changeView({ theme: selected });
          }}
          aria-label="Render theme"
          disabled={!controlsReady}
          class="inline-flex rounded-[9px] border border-line-muted bg-inset p-[3px] @max-[334px]:p-0.5"
        >
          {#each ["dark", "light"] as const as item (item)}
            <ToggleGroup.Item value={item} class="render-toggle @max-[334px]:px-1.5">{THEMES[item]}</ToggleGroup.Item>
          {/each}
        </ToggleGroup.Root>
        <ToggleGroup.Root
          type="single"
          bind:value={() => shownWidth?.toString() ?? "", (value) => {
            const selected = value || (pendingView && shownWidth?.toString());
            if (selected !== String(NARROW) && selected !== String(WIDE)) return;
            chosenWidth = Number(selected);
            void changeView({ width: chosenWidth });
          }}
          aria-label="Render width"
          disabled={!controlsReady}
          class="inline-flex rounded-[9px] border border-line-muted bg-inset p-[3px] @max-[334px]:p-0.5"
        >
          {#each [NARROW, WIDE] as item (item)}
            <ToggleGroup.Item value={String(item)} class="render-toggle @max-[334px]:px-1.5">{WIDTHS[item]}</ToggleGroup.Item>
          {/each}
        </ToggleGroup.Root>
      </div>
      <a
        href={stage.kind === "image" ? stage.url : stage.kind === "hero" ? prebuilt.png : undefined}
        download={stage.kind === "image" ? `sosie-${stage.source}-${stage.view.theme}-${stage.view.width}.png` : `thread-${theme ?? "light"}.png`}
        class="render-download shrink-0 @max-[416px]:gap-[5px] @max-[416px]:px-[7px]"
        aria-label={controlsReady ? "Download PNG" : undefined}
        aria-disabled={controlsReady ? undefined : "true"}
        class:opacity-50={!controlsReady}
      ><Icon name="download" size={14} /><span class="@min-[416px]:hidden">PNG</span><span class="hidden @min-[416px]:inline">Download PNG</span></a>
    </div>
  </div>
</CardFrame>

{#if stage.kind === "image"}
  <dialog bind:this={fullSize} aria-label="Full-size image" class="m-auto max-h-[90dvh] max-w-[94vw] overflow-auto rounded-[12px] border border-line bg-canvas text-fg backdrop:bg-black/70">
    <div class="sticky top-0 left-0 flex justify-end border-b border-hairline bg-canvas-muted p-2">
      <button type="button" class="render-download" onclick={() => fullSize?.close()}>Close</button>
    </div>
    <img src={stage.url} width={stage.pixels.width} height={stage.pixels.height} alt="{KINDS[stage.source] ?? 'Comment'} drawn by sosie in GitHub's {stage.view.theme} theme" class="max-w-none" />
  </dialog>
{/if}

<style>
  .status {
    position: absolute;
    inset: 0 12px;
    display: flex;
    align-items: center;
    gap: 12px;
    font-weight: 500;
    transition: opacity 250ms cubic-bezier(0.22, 1, 0.36, 1);
  }

  .status > span {
    min-width: 0;
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .status > progress {
    width: 140px;
    flex-shrink: 0;
  }

  [data-swap="revealed"] .swap {
    animation: appear 500ms cubic-bezier(0.22, 1, 0.36, 1) 150ms both;
  }

  @keyframes appear {
    from {
      opacity: 0;
    }
  }

  [data-swap="revealed"] .status,
  [data-swap="sizing"] .swap {
    opacity: 0;
  }

  @media (max-width: 480px) {
    .status > progress {
      width: 72px;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .status {
      transition: none;
    }
  }
</style>
