export const BENCH_KEY = "sosie-bench";
export const BENCH_MIN = 240;
const STEP = 16;
const TAP_MS = 400;
const SLOP = 4;
const CHANGED = "sosie-bench";

export type BenchEdge = "top" | "bottom";
export type BenchResize = { edge: BenchEdge; frame: () => HTMLElement | undefined };

function apply(height: number | undefined) {
  const root = document.documentElement.style;
  if (height === undefined) root.removeProperty("--bench-h");
  else root.setProperty("--bench-h", `${height}px`);
}

function store(height: number | undefined) {
  try {
    if (height === undefined) localStorage.removeItem(BENCH_KEY);
    else localStorage.setItem(BENCH_KEY, String(height));
  } catch {
    return;
  }
}

export function benchHandle({ edge, frame }: BenchResize) {
  return (node: HTMLElement) => {
    const sign = edge === "bottom" ? 1 : -1;
    const height = () => Math.round(frame()?.getBoundingClientRect().height ?? 0);
    const max = () => {
      const element = frame();
      const cap = element ? parseFloat(getComputedStyle(element).maxHeight) : NaN;
      return Math.max(BENCH_MIN, Math.round(Number.isFinite(cap) ? cap : document.documentElement.clientHeight * 0.9));
    };
    const clamp = (next: number) => Math.round(Math.min(max(), Math.max(BENCH_MIN, next)));
    const describe = () => {
      node.setAttribute("aria-valuemin", String(BENCH_MIN));
      node.setAttribute("aria-valuemax", String(max()));
      node.setAttribute("aria-valuenow", String(height()));
    };
    const changed = () => dispatchEvent(new Event(CHANGED));
    const set = (next: number) => {
      const before = frame()?.getBoundingClientRect().height ?? 0;
      const value = clamp(next);
      apply(value);
      if (edge === "top") scrollBy(0, (frame()?.getBoundingClientRect().height ?? 0) - before);
      changed();
      return value;
    };
    const reset = () => {
      apply(undefined);
      store(undefined);
      changed();
    };

    let drag: { y: number; height: number; id: number; moved: boolean } | undefined;
    let lastTap: number | undefined;
    let clicks = 0;
    const down = (event: PointerEvent) => {
      if (event.button !== 0) return;
      event.preventDefault();
      node.dataset.pointer = "";
      node.focus({ preventScroll: true });
      node.setPointerCapture(event.pointerId);
      drag = { y: event.clientY, height: height(), id: event.pointerId, moved: false };
    };
    const elsewhere = (event: PointerEvent) => {
      if (!node.contains(event.target as Node)) lastTap = undefined;
    };
    const move = (event: PointerEvent) => {
      if (drag?.id !== event.pointerId) return;
      if (!drag.moved && Math.abs(event.clientY - drag.y) < SLOP) return;
      drag.moved = true;
      set(drag.height + sign * (event.clientY - drag.y));
    };
    const up = (event: PointerEvent) => {
      if (drag?.id !== event.pointerId) return;
      const { moved } = drag;
      drag = undefined;
      clicks = moved || event.type !== "pointerup" ? 0 : clicks + 1;
      if (moved) {
        lastTap = undefined;
        store(clamp(height()));
        return;
      }
      if (event.type !== "pointerup" || event.pointerType === "mouse") return;
      if (lastTap !== undefined && event.timeStamp - lastTap < TAP_MS) {
        lastTap = undefined;
        reset();
      } else lastTap = event.timeStamp;
    };
    const blur = () => delete node.dataset.pointer;
    const doubleClick = () => {
      if (clicks >= 2) reset();
    };
    const key = (event: KeyboardEvent) => {
      delete node.dataset.pointer;
      if (event.key === "Enter") {
        event.preventDefault();
        drag = undefined;
        reset();
        return;
      }
      const delta = { ArrowDown: STEP, ArrowUp: -STEP }[event.key];
      if (delta === undefined) return;
      event.preventDefault();
      store(set(height() + sign * delta * (event.shiftKey ? 4 : 1)));
    };

    node.tabIndex = 0;
    describe();
    node.addEventListener("pointerdown", down);
    node.addEventListener("pointermove", move);
    node.addEventListener("pointerup", up);
    node.addEventListener("pointercancel", up);
    node.addEventListener("keydown", key);
    node.addEventListener("dblclick", doubleClick);
    node.addEventListener("blur", blur);
    addEventListener("pointerdown", elsewhere, true);
    addEventListener(CHANGED, describe);
    addEventListener("resize", describe);
    return () => {
      node.removeEventListener("pointerdown", down);
      node.removeEventListener("pointermove", move);
      node.removeEventListener("pointerup", up);
      node.removeEventListener("pointercancel", up);
      node.removeEventListener("keydown", key);
      node.removeEventListener("dblclick", doubleClick);
      node.removeEventListener("blur", blur);
      removeEventListener("pointerdown", elsewhere, true);
      removeEventListener(CHANGED, describe);
      removeEventListener("resize", describe);
    };
  };
}
