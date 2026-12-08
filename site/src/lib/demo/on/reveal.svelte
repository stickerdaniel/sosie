<script lang="ts" module>
  export type Phase = "loading" | "sizing" | "revealed" | "done";
  export type Shown = { url: string; width: number; height: number; alt: string };
</script>

<script lang="ts">
  import { untrack } from "svelte";
  import { paint, type Painter } from "./dots.ts";

  let { slot, image, tone, phase = $bindable() }: { slot: { width: number; height: number }; image?: Shown; tone?: string; phase?: Phase } = $props();

  const SIZE_MS = 250;
  const REVEAL_MS = 650;

  let current = $state<Phase>(untrack(() => image) ? "done" : "loading");
  let painter = $state.raw<Painter>();
  let field = $state.raw<HTMLDivElement>();
  let seen = $state(true);
  let hidden = $state(false);
  let room = { width: 0, height: 0 };
  const timers: ReturnType<typeof setTimeout>[] = [];
  const origin = performance.now();
  const reduced = () => matchMedia("(prefers-reduced-motion: reduce)").matches;

  $effect.pre(() => {
    phase = current;
  });

  function measure(node: HTMLDivElement) {
    const region = node.parentElement!;
    const style = getComputedStyle(region);
    room = {
      width: region.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight),
      height: region.clientHeight - parseFloat(style.paddingTop) - parseFloat(style.paddingBottom),
    };
  }

  function mount(node: HTMLDivElement) {
    field = node;
    if (untrack(() => current) === "done") return;
    measure(node);
    const target = untrack(() => slot);
    const width = Math.floor(Math.min(target.width, room.width));
    const height = Math.floor(Math.min(target.height, room.height));
    node.style.setProperty("--slot-w", `${width}px`);
    node.style.setProperty("--slot-h", `${height}px`);
    let alive = true;
    const canvas = node.querySelector("canvas");
    if (canvas) void paint(canvas, width, Math.max(height, Math.floor(room.height)), devicePixelRatio).then((made) => alive && (painter = made));
    const watcher = new IntersectionObserver(([entry]) => (seen = entry?.isIntersecting ?? true));
    watcher.observe(node);
    const follow = () => (hidden = document.hidden);
    document.addEventListener("visibilitychange", follow);
    return () => {
      alive = false;
      watcher.disconnect();
      document.removeEventListener("visibilitychange", follow);
      for (const timer of timers) clearTimeout(timer);
    };
  }

  function arrive(shown: Shown) {
    if (reduced()) {
      current = "done";
      return;
    }
    const width = Math.min(shown.width, room.width);
    field?.style.setProperty("--w", `${width}px`);
    field?.style.setProperty("--h", `${(shown.height * width) / shown.width}px`);
    current = "sizing";
    timers.push(setTimeout(() => (current = "revealed"), SIZE_MS));
    timers.push(setTimeout(() => (current = "done"), SIZE_MS + REVEAL_MS));
  }

  $effect(() => {
    if (image && untrack(() => current) === "loading") untrack(() => arrive(image));
  });

  $effect(() => {
    if (!painter || !field) return;
    void tone;
    painter.tint(getComputedStyle(field).color);
  });

  $effect(() => {
    if (!painter || current === "done") return;
    if (reduced() || !seen || hidden || (current !== "loading" && current !== "sizing")) {
      painter.draw();
      return;
    }
    let frame = requestAnimationFrame(function tick(now) {
      painter?.draw(now - origin);
      frame = requestAnimationFrame(tick);
    });
    return () => cancelAnimationFrame(frame);
  });
</script>

<div class="field" data-reveal={current} {@attach mount}>
  {#if current !== "done"}
    <div class="placeholder"><canvas aria-hidden="true"></canvas></div>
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

  .placeholder {
    position: absolute;
    inset: 0;
    overflow: hidden;
    border-radius: 12px;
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
