<script lang="ts">
  import { Dialog, ToggleGroup } from "bits-ui";
  import { mode, systemPrefersMode } from "mode-watcher";
  import { onDestroy, onMount, tick, untrack } from "svelte";
  import { replaceState } from "$app/navigation";
  import { page } from "$app/state";
  import type { PackFile } from "#lib/sosie/assets.ts";
  import type { Redrawn } from "#lib/sosie/client.ts";
  import type { ErrorFields, Fallback, JobSource, Progress, Theme, View } from "#lib/sosie/job.ts";
  import { NARROW, WIDE } from "#lib/sosie/views.ts";
  import CardFrame from "#lib/card-frame.svelte";
  import GuideRule from "#lib/guide-rule.svelte";
  import GuideSides from "#lib/guide-sides.svelte";
  import Icon from "#lib/icon.svelte";
  import type { HeroProps } from "../seam.ts";
  import { cachedImage, saveImage, type CachedImage } from "./cache.ts";
  import { CHIPS } from "./chips.ts";
  import { errorCopy, fallbackCopy, LIMIT_NOTICE, resetsIn, signInNotice, warningLines } from "./copy.ts";
  import { accepted } from "./link.ts";
  import Reveal, { type Phase } from "./reveal.svelte";
  import { cancel, redraw, run, takeAddress, warm } from "./session.ts";
  import { slot } from "./slot.ts";
  import Stop from "./stop.svelte";
  import Account from "./account.svelte";
  import { type Account as Session, useAccount } from "./account.svelte.ts";
  import Notices from "./notices.svelte";
  import { onSignOut } from "./session.ts";

  let { renders, alt }: HeroProps = $props();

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
    "thaidict.dict": "the Thai word list",
    "laodict.dict": "the Lao word list",
    "khmerdict.dict": "the Khmer word list",
    "burmesedict.dict": "the Burmese word list",
    "NotoSansArmenian-Regular.ttf": "the Armenian font",
    "NotoSansBengali-Regular.ttf": "the Bengali font",
    "NotoSansDevanagari-Regular.ttf": "the Devanagari font",
    "NotoSansGeorgian-Regular.ttf": "the Georgian font",
    "NotoSansKhmer-Regular.ttf": "the Khmer font",
    "NotoSansLao-Regular.ttf": "the Lao font",
    "NotoSansTamil-Regular.ttf": "the Tamil font",
    "NotoSansThai-Regular.ttf": "the Thai font",
  };
  const RATE = new Set(["rate-limited", "rate-limited-secondary"]);
  const QUIET = new Set(["url-unsupported"]);

  type Rendered = { url: string; pixels: { width: number; height: number }; view: View; source: string; resolved: string };
  type Stage = { kind: "hero" } | { kind: "busy" } | { kind: "empty" } | { kind: "text"; text: string } | ({ kind: "image" } & Rendered);
  type Banner = { kind: "warnings"; codes: string[] } | { kind: "fallback"; fallback: Fallback };
  type Kept = { stage: Stage; field?: ReturnType<typeof slot>; banner?: Banner; link?: string };

  let input = $state("");
  let strip = $state<{ line: string; short: string; percent: number }>();
  let said = $state("");
  let banner = $state<Banner>();
  let error = $state<ErrorFields>();
  let refused = $state(0);
  let shaking = $state(false);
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
  let frame = $state<HTMLDivElement>();
  let job = $state(0);
  let field = $state<ReturnType<typeof slot>>();
  let linkField = $state<HTMLInputElement>();
  let limitBox = $state<HTMLDivElement>();
  let phase = $state<Phase>("done");
  let kept: Kept = { stage: { kind: "hero" } };
  let account = $state<Session>();

  const theme = $derived<Theme | undefined>(chosenTheme ?? (mounted ? (mode.current ?? "light") : undefined));
  const width = $derived(chosenWidth ?? auto);
  const view = (): View => ({ theme: theme ?? "light", width: width ?? NARROW });
  const shownTheme = $derived(stage.kind === "image" ? stage.view.theme : theme);
  const shownWidth = $derived(stage.kind === "image" ? stage.view.width : width);
  const limited = $derived(error?.code === "rate-limited" && !error.remaining && account?.offer(error) === true ? error : undefined);
  const invalid = $derived(limited ? undefined : error);
  const limitLeft = $derived(limited && (limited.reset !== undefined ? limited.reset - Date.now() / 1000 : limited.waitSeconds));
  const refusal = $derived(invalid && !QUIET.has(invalid.code) ? invalid : undefined);
  const offered = $derived(refusal !== undefined && account?.offer(refusal) === true);
  const settled = $derived(stage.kind === "image" && phase === "done");
  const controlsReady = $derived((stage.kind === "hero" || stage.kind === "image") && !limited);
  const notice = $derived(stage.kind === "image" && !limited && banner?.kind === "warnings" && account?.canSignIn === true ? signInNotice(banner.codes) : undefined);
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

  function writeAddress(next: string | undefined): void {
    const address = new URL(location.href);
    if (next) address.searchParams.set("url", next);
    else address.searchParams.delete("url");
    replaceState(address, page.state);
  }

  function signIn(text: string): void {
    const target = accepted(text);
    if (target) writeAddress(target.link);
    account?.signIn();
  }

  const running = () => stage.kind === "busy";

  function progress(update: Progress): void {
    if (update.stage === "module") {
      strip = { line: `Loading the renderer, ${mb(update.loaded)} of ${mb(update.total)} MB`, short: `${mb(update.loaded)} of ${mb(update.total)} MB`, percent: Math.round((70 * update.loaded) / update.total) };
      said = "Loading the renderer";
    } else if (update.stage === "resolve") {
      strip = { line: `Fetching from GitHub, ${requests(update.fetches)}`, short: requests(update.fetches), percent: Math.min(90, 70 + 4 * update.fetches) };
      said = "Fetching from GitHub";
    } else if (update.stage === "text") {
      strip = { line: `Loading ${PACKS[update.pending[0]!]}`, short: update.pending.every((file) => file.endsWith(".dict")) ? "Words" : "Fonts", percent: strip?.percent ?? 70 };
      said = `Loading ${PACKS[update.pending[0]!]}`;
    } else if (update.stage === "pack") {
      strip = { line: `Loading ${PACKS[update.file]}, ${mb(update.loaded)} of ${mb(update.total)} MB`, short: `${mb(update.loaded)} of ${mb(update.total)} MB`, percent: Math.max(strip?.percent ?? 0, Math.round(70 + (24 * update.loaded) / update.total)) };
      said = `Loading ${PACKS[update.file]}`;
    } else if (update.stage === "render") {
      strip = { line: "Drawing", short: "Drawing", percent: 95 };
      said = "Drawing";
    }
  }

  async function shake(): Promise<void> {
    shaking = false;
    await tick();
    requestAnimationFrame(() => (shaking = true));
  }

  function failed(next: ErrorFields): void {
    dropPending();
    pendingView = undefined;
    strip = undefined;
    said = "";
    if (running()) {
      ({ stage, field, banner, link } = kept);
      writeAddress(link);
      job += 1;
    }
    error = next;
    refused += 1;
    if (limited) shaking = false;
    else void shake();
  }

  async function show(token: number, image: CachedImage, reuse: boolean): Promise<"shown" | "stale" | "failed"> {
    dropPending();
    const url = URL.createObjectURL(image.png);
    pending = url;
    const probe = new Image();
    probe.src = url;
    try {
      await probe.decode();
    } catch {
      if (pending === url) dropPending();
      return "failed";
    }
    if (token !== current || !alive) return "failed";
    if (!reuse && link) await saveImage(link, image);
    if (token !== current || !alive) return "failed";
    if (image.view.theme !== theme) {
      if (pending === url) dropPending();
      return "stale";
    }
    if (pending === url) pending = undefined;
    revoke();
    owned = url;
    const { view, source, codes, resolved } = image;
    const pixels = { width: probe.naturalWidth, height: probe.naturalHeight };
    if (reuse) chosenWidth = view.width;
    stage = { kind: "image", url, pixels, view, source, resolved };
    banner = codes.length ? { kind: "warnings", codes } : undefined;
    performance.mark("sosie-image");
    said = "Image ready";
    return "shown";
  }

  async function showDrawn(token: number, drawn: Extract<Redrawn, { kind: "image" }>): Promise<void> {
    const { resolved, image: { png, view, warnings } } = drawn;
    const source = String((JSON.parse(resolved) as { kind?: unknown }).kind);
    const codes = [...new Set(warnings.map((warning) => warning.code))];
    const shown = await show(token, { png, view, resolved, source, codes }, false);
    if (token !== current || !alive) return;
    if (shown === "stale") await paint(token, resolved, { ...view, theme: theme ?? view.theme });
    else if (shown === "failed") failed({ code: "png-invalid", message: "", sosieError: false });
  }

  async function paint(token: number, resolved: string, target: View): Promise<void> {
    pendingView = target;
    const redrawn = await redraw(target);
    if (token !== current || !alive) return;
    const drawn = redrawn.kind === "not-ready" ? await run({ resolved }, target, () => undefined) : redrawn;
    if (token !== current || !alive) return;
    if (drawn.kind === "image") await showDrawn(token, drawn);
    else if (drawn.kind === "error") failed(drawn.error);
    if (token === current) pendingView = undefined;
  }

  async function start(text: string, reuse = false): Promise<void> {
    const target = accepted(text);
    let source: JobSource | undefined;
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
    if (!running()) kept = { stage, field, banner, link };
    error = undefined;
    job += 1;
    field = reuse ? undefined : slot(target, view().width);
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
      field = slot(target, (saved?.view ?? view()).width);
      if (saved && await show(token, saved, true) === "shown") return;
      if (token !== current || !alive) return;
      if (saved) {
        chosenWidth = saved.view.width;
        source = { resolved: saved.resolved };
      }
    }
    strip = { line: "Loading the renderer", short: "Starting", percent: 0 };
    said = "Loading the renderer";
    let first = true;
    const shown = await run(source ?? (reuse ? { link: next } : { link: next, refresh: true }), view(), (update) => {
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
    await paint(token, stage.resolved, target);
  }

  $effect(() => {
    if (mode.current) untrack(() => (chosenTheme = undefined));
  });

  $effect(() => {
    const wanted = theme;
    if (!chosenTheme && wanted && stage.kind === "image" && stage.view.theme !== wanted) untrack(() => void changeView({ theme: wanted }));
  });

  onMount(() => {
    const narrowViewport = matchMedia("(max-width: 899px)");
    const follow = () => (auto = narrowViewport.matches ? NARROW : WIDE);
    follow();
    narrowViewport.addEventListener("change", follow);
    mounted = true;
    account = useAccount();
    const queued = linkField?.form?.hasAttribute("data-queued") === true;
    linkField?.form?.removeAttribute("data-queued");
    const values = takeAddress() ? new URL(location.href).searchParams.getAll("url") : [];
    if (values.length === 1 && accepted(values[0]!)) void start(values[0]!, !account.returned);
    else if (queued) void start(input);
    else warm();
    const forget = onSignOut(() => {
      current += 1;
      dropPending();
      revoke();
      strip = undefined;
      stage = { kind: "empty" };
    });
    return () => {
      forget();
      narrowViewport.removeEventListener("change", follow);
    };
  });

  $effect(() => {
    const shown = limited;
    if (!shown || limitLeft === undefined || limitLeft <= 0) return;
    const timer = setTimeout(() => {
      if (error !== shown) return;
      const focused = limitBox?.contains(document.activeElement) === true;
      error = undefined;
      if (focused) linkField?.focus();
    }, limitLeft * 1000);
    return () => clearTimeout(timer);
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
      method="dialog"
      novalidate
      class="relative px-2 py-3 min-[900px]:px-[13px]"
      onsubmit={(event) => {
        event.preventDefault();
        void start(input);
      }}
    >
      <GuideSides />
      <div class:shake={shaking} onanimationend={() => (shaking = false)}>
        {#if refusal}
          {#key refused}
          <div
            id="demo-url-error"
            role="alert"
            class="-mb-px flex flex-wrap items-center gap-x-3 gap-y-2 rounded-t-[11px] bg-danger-muted py-[7px] pr-[7px] pl-3 text-[13px] leading-[1.4] font-medium text-fg shadow-[inset_0_0_0_1px_var(--color-danger)]"
            data-demo-error
          >
            <span class="flex min-w-0 flex-[1_1_15rem] items-start gap-2">
              <span class="mt-px text-danger"><Icon name={RATE.has(refusal.code) ? "clock" : "alert"} /></span>
              {#if RATE.has(refusal.code)}
                <Stop error={refusal} {offered} />
              {:else}
                <span class="min-w-0">{errorCopy(refusal.code)}</span>
              {/if}
            </span>
            {#if offered && account}
              <button
                type="button"
                class="inline-flex h-7 shrink-0 cursor-pointer items-center gap-1.5 rounded-md bg-fg px-2.5 text-[12.5px] leading-none font-semibold whitespace-nowrap text-canvas disabled:cursor-default disabled:opacity-60"
                data-auth="sign-in"
                disabled={account.view.busy}
                onclick={() => signIn(input)}><Icon name="github" size={14} />Sign in with GitHub</button
              >
            {/if}
          </div>
          {/key}
        {/if}
        <div
          class={[
            "relative flex h-[42px] items-center gap-2 overflow-hidden bg-inset pr-1 pl-3 text-fg-muted transition-shadow duration-150 focus-within:outline-2 focus-within:outline-offset-1 focus-within:outline-accent",
            invalid ? "shadow-[inset_0_0_0_1px_var(--color-danger)]" : "shadow-[inset_0_0_0_1px_var(--color-line-muted)]",
            refusal ? "rounded-b-[11px]" : "rounded-[11px]",
          ]}
          data-demo-field={invalid ? "error" : undefined}
        >
          <Icon name="link" />
          <label for="demo-url" class="sr-only">GitHub link</label>
          <input
            id="demo-url"
            bind:this={linkField}
            type="url"
            inputmode="url"
            name="url"
            autocomplete="off"
            spellcheck="false"
            placeholder="Paste a GitHub link"
            bind:value={input}
            oninput={() => (error = undefined)}
            aria-invalid={invalid ? "true" : undefined}
            aria-describedby={invalid ? "demo-url-error" : undefined}
            class={[
              "h-full min-w-0 flex-1 bg-transparent text-sm font-medium outline-none focus-visible:outline-none min-[900px]:text-[14.5px]",
              invalid ? "text-danger placeholder:text-danger" : "text-fg placeholder:text-fg-muted",
            ]}
          />
          {#if strip && stage.kind === "busy"}
            <span class="contents" data-demo-strip>
              <span class="shrink-0 text-[13px] font-medium whitespace-nowrap tabular-nums" aria-hidden="true">{strip.short}</span>
              <progress max="100" value={strip.percent} aria-label="Progress" aria-valuetext={strip.line} class="meter"></progress>
            </span>
          {/if}
          <button type={mounted ? "submit" : "button"} class="demo-render focus-visible:-outline-offset-4 focus-visible:outline-canvas" disabled={!mounted}>Render</button>
        </div>
      </div>
      {#if invalid && !refusal}
        {#key refused}
          <p id="demo-url-error" role="alert" class="sr-only" data-demo-error>{errorCopy(invalid.code)}</p>
        {/key}
      {/if}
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

    <div class="relative px-2 py-[7px] min-[900px]:px-[13px] min-[900px]:py-3">
      <GuideSides />
      <div
        data-render-theme={stage.kind === "image" ? stage.view.theme : theme}
        bind:this={frame}
        class="dot-grid flex h-[var(--bench-h,342px)] max-h-[max(90svh,240px)] min-h-[240px] flex-col overflow-hidden rounded-[15px] bg-canvas-muted min-[900px]:h-[var(--bench-h,472px)]"
        data-demo-frame
      >
        <Notices />
        {#if notice && account}
          <div role="status" class="demo-banner bg-accent-muted py-2 pr-2" data-demo-banner="sign-in">
            <span class="flex min-w-0 flex-1 items-start gap-2.5">
              <span class="mt-px text-accent"><Icon name="info" /></span>
              <span class="min-w-0">{notice}</span>
            </span>
            <button type="button" class="render-download h-[30px] shrink-0 cursor-pointer disabled:cursor-default disabled:opacity-60" data-auth="sign-in" disabled={account.view.busy} onclick={() => link && signIn(link)}
              ><Icon name="github" size={14} />Sign in</button
            >
          </div>
        {/if}
        {#if banner?.kind === "fallback" && !limited}
          <div class="demo-banner bg-accent-muted" data-demo-banner="fallback">
            <span class="text-accent"><Icon name="info" /></span>
            <span class="min-w-0 flex-1">{fallbackCopy(banner.fallback)}</span>
            {#if link}
              <button type="button" class="render-download h-[30px]" onclick={() => link && void start(link)}>Try again</button>
            {/if}
          </div>
        {/if}

        <div
          class="min-h-0 flex-1 overflow-y-auto overscroll-y-contain rounded-[15px] px-3 py-3.5 focus-visible:-outline-offset-2 min-[900px]:px-6 min-[900px]:py-4"
          role="region"
          aria-label="Image preview"
          {...{ tabindex: stage.kind === "busy" || stage.kind === "empty" || limited ? -1 : 0 }}
        >
          {#if limited && account}
            {#key refused}
              <div role="alert" class="grid h-full place-items-center px-3.5 text-center" data-demo-limit bind:this={limitBox}>
                <div class="flex max-w-[300px] flex-col items-center">
                  <span class="grid size-11 place-items-center rounded-full bg-accent-muted text-accent"><Icon name="clock" size={22} /></span>
                  <p class="mt-3 text-[15px] leading-[1.35] font-[650] text-fg">{LIMIT_NOTICE.title}</p>
                  <p class="mt-1.5 text-[13px] leading-[1.45] text-fg-muted">{LIMIT_NOTICE.lead}{#if resetsIn(limitLeft)}{" "}{resetsIn(limitLeft)}{/if}</p>
                  <button
                    type="button"
                    class="mt-3.5 inline-flex h-8 cursor-pointer items-center gap-1.5 rounded-md bg-fg px-3 text-[13px] leading-none font-semibold whitespace-nowrap text-canvas disabled:cursor-default disabled:opacity-60"
                    data-auth="sign-in"
                    disabled={account.view.busy}
                    onclick={() => signIn(input)}><Icon name="github" size={14} />{LIMIT_NOTICE.action}</button
                  >
                </div>
              </div>
            {/key}
          {:else if stage.kind === "hero"}
            {#if forced}
              <img src={prebuilt.webp} width={prebuilt.width} height={prebuilt.height} alt={alt[theme ?? "light"]} fetchpriority="high" data-hero class="render mx-auto" />
            {:else}
              <picture>
                <source media="(prefers-color-scheme: dark) and (max-width: 899px)" srcset={narrow.dark.webp} width={narrow.dark.width} height={narrow.dark.height} />
                <source media="(prefers-color-scheme: dark)" srcset={wide.dark.webp} width={wide.dark.width} height={wide.dark.height} />
                <source media="(max-width: 899px)" srcset={narrow.light.webp} width={narrow.light.width} height={narrow.light.height} />
                <img src={wide.light.webp} width={wide.light.width} height={wide.light.height} alt={alt[theme ?? "light"]} fetchpriority="high" data-hero class="render mx-auto" />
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

          {#if settled && !limited && banner?.kind === "warnings"}
            {@const lines = warningLines(banner.codes, { signedIn: account?.login !== undefined, noticed: notice !== undefined, narrow: shownWidth === NARROW })}
            {#if lines.length}
              <div class="mx-auto mt-3 flex w-fit max-w-full gap-2 rounded-[10px] border border-line-muted bg-canvas px-3 py-2.5 text-[13px] leading-[1.4] text-attention" data-demo-banner="warnings">
                <Icon name="alert" />
                <ul role="list" aria-label="Render warnings">
                  {#each lines as line (line)}<li>{line}</li>{/each}
                </ul>
              </div>
            {/if}
          {/if}
        </div>
      </div>
    </div>

    <GuideRule resize={{ edge: "bottom", frame: () => frame }} />
    <div class="@container relative flex flex-wrap items-center justify-between gap-2.5 px-2 py-2.5 max-[480px]:gap-1.5 min-[900px]:px-[13px]">
      <GuideSides />
      <div class="flex max-w-full flex-wrap items-center gap-2 min-[900px]:gap-3.5 @max-[416px]:gap-1.5" class:opacity-50={!controlsReady}>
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
          class="inline-flex rounded-[9px] border border-line-muted bg-inset p-[3px] @max-[416px]:p-0.5"
        >
          {#each ["dark", "light"] as const as item (item)}
            <ToggleGroup.Item value={item} class="render-toggle @max-[416px]:px-1.5">{THEMES[item]}</ToggleGroup.Item>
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
          class="inline-flex rounded-[9px] border border-line-muted bg-inset p-[3px] @max-[416px]:p-0.5"
        >
          {#each [NARROW, WIDE] as item (item)}
            <ToggleGroup.Item value={String(item)} class="render-toggle @max-[416px]:px-1.5">{WIDTHS[item]}</ToggleGroup.Item>
          {/each}
        </ToggleGroup.Root>
      </div>
      <div class="flex shrink-0 items-center gap-2 @max-[416px]:gap-1.5">
        {#if settled && stage.kind === "image" && !limited}
          <Dialog.Root>
            <Dialog.Trigger class="render-download shrink-0 @max-[576px]:px-[7px]" aria-label="Open full size" title="Open full size">
              <Icon name="expand" size={14} /><span class="hidden @min-[576px]:inline">Open full size</span>
            </Dialog.Trigger>
            <Dialog.Portal>
              <Dialog.Overlay class="fixed inset-0 z-50 bg-black/70" />
              <Dialog.Content class="fixed inset-0 z-50 m-auto h-fit max-h-[90dvh] w-fit max-w-[94vw] overflow-auto rounded-[12px] border border-line bg-canvas text-fg">
                <Dialog.Title class="sr-only">Full-size image</Dialog.Title>
                <div class="sticky top-0 left-0 flex justify-end border-b border-hairline bg-canvas-muted p-2">
                  <Dialog.Close class="render-download">Close</Dialog.Close>
                </div>
                <img src={stage.url} width={stage.pixels.width} height={stage.pixels.height} alt="{KINDS[stage.source] ?? 'Comment'} drawn by sosie in GitHub's {stage.view.theme} theme" class="h-auto max-w-full" />
              </Dialog.Content>
            </Dialog.Portal>
          </Dialog.Root>
        {/if}
        <a
          href={!controlsReady ? undefined : stage.kind === "image" ? stage.url : prebuilt.png}
          download={stage.kind === "image" ? `sosie-${stage.source}-${stage.view.theme}-${stage.view.width}.png` : `thread-${theme ?? "light"}.png`}
          class="render-download shrink-0 @max-[576px]:gap-[5px] @max-[576px]:px-[7px]"
          aria-label={controlsReady ? "Download PNG" : undefined}
          aria-disabled={controlsReady ? undefined : "true"}
          class:opacity-50={!controlsReady}
        ><Icon name="download" size={14} /><span class="@max-[334px]:hidden @min-[576px]:hidden">PNG</span><span class="hidden @min-[576px]:inline">Download PNG</span></a>
      </div>
    </div>
    <Account />
  </div>
</CardFrame>

<style>
  .shake {
    animation: shake 280ms linear;
  }

  @keyframes shake {
    0% {
      transform: translateX(0);
      animation-timing-function: cubic-bezier(0.22, 1, 0.36, 1);
    }
    28.57% {
      transform: translateX(6px);
      animation-timing-function: cubic-bezier(0.22, 1, 0.36, 1);
    }
    57.14% {
      transform: translateX(-6px);
      animation-timing-function: cubic-bezier(0.22, 1, 0.36, 1);
    }
    78.57% {
      transform: translateX(4px);
      animation-timing-function: cubic-bezier(0.22, 1, 0.36, 1);
    }
    100% {
      transform: translateX(0);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .shake {
      animation: none;
    }
  }

  .meter {
    position: absolute;
    inset: auto 0 0;
    height: 2px;
    width: 100%;
    appearance: none;
    border: 0;
    background: var(--color-hairline);
  }

  .meter::-webkit-progress-bar {
    background: var(--color-hairline);
  }

  .meter::-webkit-progress-value {
    background: var(--color-accent);
  }

  .meter::-moz-progress-bar {
    background: var(--color-accent);
  }
</style>
