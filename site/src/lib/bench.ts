export const BENCH_KEY = "sosie-bench";
export const BENCH_MIN = 240;
const STEP = 16;

export type BenchEdge = "top" | "bottom";
export type BenchResize = { edge: BenchEdge; frame: () => HTMLElement | undefined };

const TAP_MS = 400;
const CHANGED = "sosie-bench";

const benchMax = () => Math.max(BENCH_MIN, Math.floor(document.documentElement.clientHeight * 0.9));
const clamp = (height: number) => Math.round(Math.min(benchMax(), Math.max(BENCH_MIN, height)));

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
    const height = () => frame()?.getBoundingClientRect().height ?? 0;
    const describe = () => {
      node.setAttribute("aria-valuemin", String(BENCH_MIN));
      node.setAttribute("aria-valuemax", String(benchMax()));
      node.setAttribute("aria-valuenow", String(Math.round(height())));
    };
    const changed = () => dispatchEvent(new Event(CHANGED));
    const set = (next: number) => {
      const before = height();
      const value = clamp(next);
      apply(value);
      if (edge === "top") scrollBy(0, height() - before);
      changed();
      return value;
    };
    const reset = () => {
      apply(undefined);
      store(undefined);
      changed();
    };

    let drag: { y: number; height: number; id: number; moved: boolean } | undefined;
    let lastTap = 0;
    const down = (event: PointerEvent) => {
      if (event.button !== 0) return;
      event.preventDefault();
      node.setPointerCapture(event.pointerId);
      drag = { y: event.clientY, height: height(), id: event.pointerId, moved: false };
    };
    const move = (event: PointerEvent) => {
      if (drag?.id !== event.pointerId || event.clientY === drag.y) return;
      drag.moved = true;
      set(drag.height + sign * (event.clientY - drag.y));
    };
    const up = (event: PointerEvent) => {
      if (drag?.id !== event.pointerId) return;
      const { moved } = drag;
      drag = undefined;
      if (moved) {
        lastTap = 0;
        store(clamp(height()));
        return;
      }
      if (event.type !== "pointerup") return;
      if (event.timeStamp - lastTap < TAP_MS) {
        lastTap = 0;
        reset();
      } else lastTap = event.timeStamp;
    };
    const key = (event: KeyboardEvent) => {
      if (event.key === "Enter") {
        event.preventDefault();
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
    addEventListener(CHANGED, describe);
    addEventListener("resize", describe);
    return () => {
      node.removeEventListener("pointerdown", down);
      node.removeEventListener("pointermove", move);
      node.removeEventListener("pointerup", up);
      node.removeEventListener("pointercancel", up);
      node.removeEventListener("keydown", key);
      removeEventListener(CHANGED, describe);
      removeEventListener("resize", describe);
    };
  };
}
