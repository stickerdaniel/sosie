import type { Assets, PackFile } from "./assets.ts";
import { ASSETS } from "./assets.gen.ts";
import { FIRST_MESSAGE_MS, Jobs, type Bearer, type Clock, type Ended, type JobWorker } from "./cooldown.ts";
import type { Counts } from "./driver.ts";
import type { Drawn, ErrorFields, Fallback, Image, JobSource, Progress, View } from "./job.ts";
import type { Warning } from "./load.ts";

export type Shown =
  | { kind: "image"; resolved: string; counts: Counts; image: { png: Blob; pixels: Image["pixels"]; view: View; warnings: Warning[]; wasmBytes: number } }
  | { kind: "text"; resolved: string; counts: Counts; fallback: Fallback }
  | { kind: "error"; counts: Counts; error: ErrorFields; authRejected?: true }
  | { kind: "cancelled" };

export type Redrawn = Shown | { kind: "not-ready" } | { kind: "superseded" };

export interface Demo {
  submit(input: string | JobSource, view: View, onProgress: (progress: Progress) => void, bearer?: Bearer): Promise<Shown>;
  redraw(view: View): Promise<Redrawn>;
  stopPacks(): void;
  cancel(): void;
  warm(): void;
}

export type DemoOptions = {
  assets?: Assets;
  spawn?: () => JobWorker;
  clock?: Clock;
  frozen?: boolean;
  firstMessageMs?: number;
  moduleMs?: number;
};

type Phase = "resolving" | "drawing" | "ready" | "text" | "ended";

type Run = {
  phase: Phase;
  resolved: string;
  counts: Counts;
  packPending: boolean;
  submit: ((shown: Shown) => void) | undefined;
  op: number;
  redraw: ((shown: Redrawn) => void) | undefined;
};

const AHEAD: readonly PackFile[] = ["NotoSans-Italic.ttf", "NotoSans-BoldItalic.ttf"];

const savesData = () => (navigator as Navigator & { connection?: { saveData?: boolean } }).connection?.saveData === true;

const zero: Counts = { fetches: 0, answers: 0, delivered: 0, read: 0 };

export function demo(options: DemoOptions = {}): Demo {
  const assets = options.assets ?? ASSETS;
  const spawn = options.spawn ?? (() => new Worker(assets.worker, { type: "module" }));
  const jobs = new Jobs(spawn, options.clock, options.firstMessageMs ?? FIRST_MESSAGE_MS);
  let run: Run | undefined;
  let ahead: Map<PackFile, Promise<ArrayBuffer | undefined>> | undefined;

  function loadAhead(): void {
    if (ahead || savesData()) return;
    const load = async (file: PackFile) => {
      const response = await fetch(assets.packs[file].url, { credentials: "omit", priority: "low" });
      return response.ok ? response.arrayBuffer() : undefined;
    };
    ahead = new Map(AHEAD.map((file) => [file, load(file).catch(() => undefined)]));
  }

  function shown(state: Run, drawn: Drawn): Shown {
    if (drawn.kind === "error") return { kind: "error", counts: state.counts, error: drawn.error };
    if (drawn.kind === "text") return { kind: "text", resolved: state.resolved, counts: state.counts, fallback: drawn.fallback };
    const { png, pixels, view, warnings, wasmBytes } = drawn;
    return { kind: "image", resolved: state.resolved, counts: state.counts, image: { png: new Blob([png], { type: "image/png" }), pixels, view, warnings, wasmBytes } };
  }

  function finish(state: Run, phase: Phase, submit: Shown, redraw: Redrawn = submit): void {
    state.phase = phase;
    const settleSubmit = state.submit;
    const settleRedraw = state.redraw;
    state.submit = undefined;
    state.redraw = undefined;
    settleSubmit?.(submit);
    settleRedraw?.(redraw);
  }

  function ended(state: Run, end: Ended): void {
    const outcome: Shown = end.kind === "cancelled" ? { kind: "cancelled" } : { kind: "error", counts: state.counts, error: { code: "worker-failed", message: end.message, sosieError: false } };
    finish(state, "ended", outcome);
  }

  return {
    submit(input, view, onProgress, bearer) {
      return new Promise<Shown>((settle) => {
        const state: Run = { phase: "resolving", resolved: "", counts: zero, packPending: false, submit: settle, op: 0, redraw: undefined };
        run = state;
        const draw = { view, assets, ahead: ahead && [...ahead.keys()], ...(options.moduleMs === undefined ? {} : { moduleMs: options.moduleMs }) };
        const listener = {
          progress(progress: Progress) {
            if (progress.stage === "text") {
              state.packPending = true;
              for (const pack of progress.pending) {
                void ahead?.get(pack)?.then((bytes) => {
                  if (run === state) jobs.send({ pack, bytes });
                });
              }
            }
            if (progress.stage === "render") state.packPending = false;
            onProgress(progress);
          },
          drawn(op: number, drawn: Drawn) {
            if (op === 0) {
              if (state.phase !== "drawing") return;
              state.packPending = false;
              const result = shown(state, drawn);
              state.phase = drawn.kind === "image" ? "ready" : drawn.kind === "text" ? "text" : "ended";
              const settleSubmit = state.submit;
              state.submit = undefined;
              settleSubmit?.(result);
              if (drawn.kind === "image") loadAhead();
              return;
            }
            if (op !== state.op || state.phase !== "ready") return;
            const settleRedraw = state.redraw;
            state.redraw = undefined;
            settleRedraw?.(shown(state, drawn));
          },
          ended: (end: Ended) => ended(state, end),
        };
        void jobs.submit(input, options.frozen ?? false, draw, listener, bearer).then((result) => {
          if ("cancelled" in result || run !== state || state.phase !== "resolving") return;
          const { fetches, answers, delivered, read } = result;
          state.counts = { fetches, answers, delivered, read };
          if ("error" in result) {
            finish(state, "ended", { kind: "error", counts: state.counts, error: result.error, ...(result.authRejected ? { authRejected: true as const } : {}) });
            return;
          }
          state.resolved = result.done;
          state.phase = "drawing";
        });
      });
    },
    redraw(view) {
      const state = run;
      if (!state || state.phase !== "ready") return Promise.resolve({ kind: "not-ready" });
      state.redraw?.({ kind: "superseded" });
      state.op += 1;
      const op = state.op;
      return new Promise<Redrawn>((settle) => {
        state.redraw = settle;
        jobs.send({ op, redraw: view });
      });
    },
    stopPacks() {
      if (run?.phase === "drawing" && run.packPending) jobs.send({ stopPacks: true });
    },
    cancel() {
      jobs.cancel();
    },
    warm() {
      jobs.warm({ assets, ...(options.moduleMs === undefined ? {} : { moduleMs: options.moduleMs }) });
    },
  };
}
