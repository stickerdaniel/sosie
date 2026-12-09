<script lang="ts" module>
  export type Phase = "loading" | "sizing" | "revealed" | "done";
  export type Shown = { url: string; width: number; height: number; alt: string };
</script>

<script lang="ts">
  import { untrack } from "svelte";
  import { MediaQuery } from "svelte/reactivity";
  import { paint, type Painter } from "./dots.ts";

  let { slot, image, tone, phase = $bindable() }: { slot: { width: number; height: number }; image?: Shown; tone?: string; phase?: Phase } = $props();

  const SIZE_MS = 250;
  const REVEAL_MS = 650;
  const CARD_RADIUS = 6;
  const reduced = new MediaQuery("prefers-reduced-motion: reduce");

  let current = $state<Phase>(untrack(() => image) ? "done" : "loading");
  let painter = $state.raw<Painter>();
  let field = $state.raw<HTMLDivElement>();
  let seen = $state(true);
  let hidden = $state(false);
  let sheet = $state(0);
  let flat = false;
  let arrived: string | undefined;
  let laid = "";
  let measured = 0;
  const timers: ReturnType<typeof setTimeout>[] = [];
  const origin = performance.now();

  $effect.pre(() => {
    phase = current;
  });

  function room(node: HTMLElement) {
    const region = node.parentElement!;
    const style = getComputedStyle(region);
    return {
      width: region.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight),
      height: region.clientHeight - parseFloat(style.paddingTop) - parseFloat(style.paddingBottom),
    };
  }

  function fit(node: HTMLElement) {
    const space = room(node);
    const width = Math.floor(Math.min(slot.width, space.width));
    const height = Math.floor(Math.min(slot.height, space.height));
    const depth = Math.max(height, Math.floor(space.height));
    return { width, height, depth, key: `${width} ${height} ${depth}` };
  }

  function dots(placeholder: HTMLDivElement) {
    const node = placeholder.parentElement!;
    const { width, height, depth, key } = untrack(() => fit(node));
    laid = key;
    node.style.setProperty("--slot-w", `${width}px`);
    node.style.setProperty("--slot-h", `${height}px`);
    node.style.setProperty("--radius", `${(CARD_RADIUS * width) / slot.width}px`);
    let alive = true;
    let made: Painter | undefined;
    const canvas = placeholder.querySelector("canvas")!;
    void paint(canvas, width, depth, devicePixelRatio, !flat).then((ready) => {
      if (alive) painter = made = ready;
      else ready.dispose?.();
    });
    const lost = () => {
      if (current === "loading") {
        flat = true;
        sheet += 1;
      } else finish();
    };
    canvas.addEventListener("webglcontextlost", lost);
    const watcher = new IntersectionObserver(([entry]) => (seen = entry?.isIntersecting ?? true));
    watcher.observe(node);
    const follow = () => (hidden = document.hidden);
    document.addEventListener("visibilitychange", follow);
    return () => {
      alive = false;
      canvas.removeEventListener("webglcontextlost", lost);
      watcher.disconnect();
      document.removeEventListener("visibilitychange", follow);
      for (const timer of timers) clearTimeout(timer);
      made?.dispose?.();
      painter = undefined;
    };
  }

  function resize() {
    if (!field || current === "done") return;
    if (current === "loading") {
      if (fit(field).key !== laid) sheet += 1;
      return;
    }
    const space = room(field).width;
    if (Math.min(image?.width ?? space, space) !== measured) finish();
  }

  function finish() {
    for (const timer of timers) clearTimeout(timer);
    current = "done";
  }

  function arrive(shown: Shown) {
    arrived = shown.url;
    if (reduced.current || !field) {
      current = "done";
      return;
    }
    const width = Math.min(shown.width, room(field).width);
    measured = width;
    field.style.setProperty("--w", `${width}px`);
    field.style.setProperty("--h", `${(shown.height * width) / shown.width}px`);
    field.style.setProperty("--radius", `${(CARD_RADIUS * width) / shown.width}px`);
    current = "sizing";
    timers.push(setTimeout(() => (current = "revealed"), SIZE_MS));
    timers.push(setTimeout(() => (current = "done"), SIZE_MS + REVEAL_MS));
  }

  $effect(() => {
    if (!image) return;
    const shown = image;
    untrack(() => {
      if (current === "loading") arrive(shown);
      else if (shown.url !== arrived) finish();
    });
  });

  $effect(() => {
    if (!painter || !field) return;
    void tone;
    painter.tint(getComputedStyle(field).color);
  });

  $effect(() => {
    const made = painter;
    if (!made?.draw || current !== "loading" || reduced.current || !seen || hidden) return;
    let frame = requestAnimationFrame(function tick(now) {
      made.draw?.(now - origin);
      frame = requestAnimationFrame(tick);
    });
    return () => cancelAnimationFrame(frame);
  });
</script>

<svelte:window onresize={resize} />

<div class="field" data-reveal={current} bind:this={field}>
  {#if current !== "done"}
    {#key sheet}
      <div class="placeholder" {@attach dots}><canvas aria-hidden="true"></canvas></div>
    {/key}
  {/if}
  {#if image}
    <img src={image.url} width={image.width} height={image.height} alt={image.alt} data-demo-image class="render mx-auto" />
  {/if}
</div>

<style>
  .field {
    --ease: cubic-bezier(0.22, 1, 0.36, 1);
    position: relative;
    margin-inline: auto;
    max-width: 100%;
    color: var(--fgColor-default);
    transition: height 500ms cubic-bezier(0.65, 0, 0.35, 1);
  }

  .field[data-reveal="loading"] {
    width: var(--slot-w);
    height: var(--slot-h);
  }

  .field[data-reveal="sizing"],
  .field[data-reveal="revealed"] {
    width: var(--w);
    height: var(--h);
  }

  .field[data-reveal="done"] {
    width: fit-content;
  }

  .placeholder {
    position: absolute;
    inset: 0;
    overflow: hidden;
    border-radius: var(--radius);
    background: color-mix(in srgb, currentColor 4%, transparent);
    transition: background-color 650ms var(--ease);
  }

  canvas {
    position: absolute;
    top: 0;
    left: 0;
    pointer-events: none;
    transition:
      opacity 650ms var(--ease),
      filter 650ms var(--ease);
  }

  .field:not([data-reveal="done"]) > img {
    position: absolute;
    top: 0;
    left: 0;
    width: var(--w);
    height: var(--h);
    max-width: none;
    pointer-events: none;
    opacity: 0;
    filter: blur(3px);
    transition:
      opacity 650ms var(--ease),
      filter 650ms var(--ease);
  }

  .field[data-reveal="revealed"] .placeholder {
    background-color: transparent;
  }

  .field[data-reveal="revealed"] canvas {
    opacity: 0;
    filter: blur(3px);
  }

  .field[data-reveal="revealed"] > img {
    opacity: 1;
    filter: blur(0);
  }

  @media (prefers-reduced-motion: reduce) {
    .field,
    .placeholder,
    canvas,
    .field:not([data-reveal="done"]) > img {
      transition: none;
      filter: none;
    }
  }
</style>
