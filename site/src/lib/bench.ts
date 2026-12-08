export const BENCH_KEY = "sosie-bench";
export const BENCH_MIN = 240;
const STEP = 16;

export type BenchEdge = "top" | "bottom";
export type BenchResize = { edge: BenchEdge; frame: () => HTMLElement | undefined };

const benchMax = () => Math.max(BENCH_MIN, Math.round(innerHeight * 0.9));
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
    const set = (next: number) => {
      const before = height();
      const value = clamp(next);
      apply(value);
      if (edge === "top") scrollBy(0, height() - before);
      describe();
      return value;
    };

    let start: { y: number; height: number; id: number } | undefined;
    const down = (event: PointerEvent) => {
      if (event.button !== 0) return;
      event.preventDefault();
      node.setPointerCapture(event.pointerId);
      start = { y: event.clientY, height: height(), id: event.pointerId };
    };
    const move = (event: PointerEvent) => {
      if (start?.id !== event.pointerId) return;
      set(start.height + sign * (event.clientY - start.y));
    };
    const up = (event: PointerEvent) => {
      if (start?.id !== event.pointerId) return;
      start = undefined;
      store(clamp(height()));
    };
    const key = (event: KeyboardEvent) => {
      const delta = { ArrowDown: STEP, ArrowUp: -STEP }[event.key];
      if (delta === undefined) return;
      event.preventDefault();
      store(set(height() + sign * delta * (event.shiftKey ? 4 : 1)));
    };
    const reset = () => {
      apply(undefined);
      store(undefined);
      describe();
    };

    node.tabIndex = 0;
    describe();
    node.addEventListener("pointerdown", down);
    node.addEventListener("pointermove", move);
    node.addEventListener("pointerup", up);
    node.addEventListener("pointercancel", up);
    node.addEventListener("keydown", key);
    node.addEventListener("dblclick", reset);
    return () => {
      node.removeEventListener("pointerdown", down);
      node.removeEventListener("pointermove", move);
      node.removeEventListener("pointerup", up);
      node.removeEventListener("pointercancel", up);
      node.removeEventListener("keydown", key);
      node.removeEventListener("dblclick", reset);
    };
  };
}
