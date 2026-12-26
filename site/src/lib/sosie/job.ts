import type { Assets, PackFile } from "./assets.ts";
import { drawFirst, painter, stepped, type Painter } from "./draw.ts";
import { drive, type Clock, type Counts } from "./driver.ts";
import { loadModule, type Loaded, type Sosie, type Warning } from "./load.ts";

export type ErrorFields = {
  code: string;
  message: string;
  waitSeconds?: number | undefined;
  remaining?: number | undefined;
  reset?: number | undefined;
  sosieError: boolean;
};

export type Result = Counts & ({ done: string } | { error: ErrorFields }) & { authRejected?: true };

export type Theme = "light" | "dark";

export type View = { theme: Theme; width: number };

export type Draw = { view: View; assets: Assets; moduleMs?: number | undefined; ahead?: PackFile[] | undefined };

export type JobSource = { link: string; refresh?: true; token?: string } | { resolved: string };
export type Job = JobSource & { jobId: number; nowMs: number; partial: boolean; frozen?: boolean; draw?: Draw };

export type Warm = Pick<Draw, "assets" | "moduleMs">;

export type Decision =
  | { jobId: number; decision: "go" }
  | { jobId: number; decision: "stop"; code: "rate-limited"; remaining: number; reset: number; waitSeconds: number };

export type Ahead = { pack: PackFile; bytes: ArrayBuffer | undefined };

export type ToWorker = Job | Decision | { jobId: number; op: number; redraw: View } | { jobId: number; stopPacks: true } | ({ jobId: number } & Ahead) | { warm: Warm };

export type Progress =
  | { stage: "start" }
  | { stage: "module"; loaded: number; total: number }
  | { stage: "resolve"; fetches: number }
  | { stage: "text"; text: string; pending: PackFile[] }
  | { stage: "pack"; file: PackFile; loaded: number; total: number }
  | { stage: "render"; view: View; at: number };

export type Fallback = { text: string; file: PackFile; reason: "pack-failed" | "pack-invalid" | "pack-stopped"; code: string };

export type Image = { png: ArrayBuffer; pixels: { width: number; height: number }; view: View; warnings: Warning[]; wasmBytes: number };

export type Drawn = ({ kind: "image" } & Image) | { kind: "text"; fallback: Fallback } | { kind: "error"; error: ErrorFields };

export type FromWorker =
  | { jobId: number; budget: number }
  | { jobId: number; result: Result }
  | { jobId: number; progress: Progress }
  | { jobId: number; op: number; drawn: Drawn; at: number };

export interface Port {
  postMessage(message: FromWorker, transfer?: Transferable[]): void;
  addEventListener(type: "message", listener: (event: MessageEvent<ToWorker>) => void): void;
}

export const workerPort = (): Port => ({
  postMessage: (message, transfer = []) => self.postMessage(message, { transfer }),
  addEventListener: (type, listener) => self.addEventListener(type, listener),
});

export type Source = { glue(): Promise<Sosie>; wasm(draw: Warm | undefined): string };

export const fromBase = (base: string): Source => ({
  glue: () => import(/* @vite-ignore */ `${base}/sosie_web.js`),
  wasm: () => `${base}/sosie_web_bg.wasm`,
});

export const MODULE_MS = 60_000;

export const moduleMs = (value: unknown): number => (Number.isInteger(value) && (value as number) >= 1 && (value as number) <= 600_000 ? (value as number) : MODULE_MS);

export function fields(error: unknown, sosie: Sosie): ErrorFields {
  if (error instanceof sosie.SosieError) {
    const { code, message, waitSeconds, remaining, reset } = error;
    error.free();
    return { code, message, waitSeconds, remaining, reset, sosieError: true };
  }
  return { code: "worker-failed", message: String(error), sosieError: false };
}

export function clock(nowMs: number, frozen = false): Clock {
  const start = performance.now();
  return { now: () => nowMs, elapsed: frozen ? () => 0 : () => Math.round(performance.now() - start) };
}

const empty = { fetches: 0, answers: 0, delivered: 0, read: 0 };

type Given = { bytes: Promise<ArrayBuffer | undefined>; settle(bytes: ArrayBuffer | undefined): void };

type Drawing = { jobId: number; painter: Painter; resolved: Uint8Array; stop: AbortController; phase: { value: "packs" | "rendering" | "image" | "ended" }; ahead: Map<PackFile, Given> };

function given(): Given {
  let settle!: Given["settle"];
  const bytes = new Promise<ArrayBuffer | undefined>((resolve) => (settle = resolve));
  return { bytes, settle };
}

const aborted = (signal: AbortSignal) => new Promise<never>((_, reject) => signal.addEventListener("abort", () => reject(signal.reason), { once: true }));

export function serve(port: Port, source: Source): void {
  let loaded: Promise<Loaded> | undefined;
  let drawing: Drawing | undefined;
  let waiting: number | undefined;
  let bytes: { loaded: number; total: number } | undefined;
  const decisions = new Map<number, (decision: Decision) => void>();

  const moduleProgress = (jobId: number, { loaded, total }: { loaded: number; total: number }) => port.postMessage({ jobId, progress: { stage: "module", loaded, total } });

  function module(draw: Warm | undefined): Promise<Loaded> {
    if (loaded) return loaded;
    const total = draw?.assets.wasm.bytes ?? 0;
    const attempt = draw
      ? loadModule(source.glue, source.wasm(draw), {
          onBytes: stepped(total, (count) => {
            bytes = { loaded: count, total };
            if (waiting !== undefined) moduleProgress(waiting, bytes);
          }),
          deadlineMs: moduleMs(draw.moduleMs),
        })
      : loadModule(source.glue, source.wasm(draw));
    loaded = attempt;
    attempt.then(
      () => (bytes = undefined),
      () => {
        bytes = undefined;
        if (draw && loaded === attempt) loaded = undefined;
      },
    );
    return attempt;
  }

  async function run(job: Job): Promise<{ result: Result; loaded?: Loaded }> {
    const { jobId, nowMs, partial, frozen, draw } = job;
    let ready: Loaded;
    try {
      if (draw) {
        waiting = jobId;
        if (bytes) moduleProgress(jobId, bytes);
      }
      ready = await module(draw);
    } catch (error) {
      return { result: { ...empty, error: { code: "module-failed", message: String(error), sosieError: false } } };
    }
    if ("resolved" in job) return { result: { ...empty, done: job.resolved }, loaded: ready };
    const { sosie } = ready;
    try {
      const time = clock(nowMs, frozen);
      const resolve = sosie.Resolve.link(job.link, nowMs);
      if (partial) {
        const decision = await new Promise<Decision>((settle) => {
          decisions.set(jobId, settle);
          port.postMessage({ jobId, budget: resolve.budget ?? 0 });
        });
        if (decision.decision === "stop") throw sosie.SosieError.rateLimited(decision.remaining, decision.reset, decision.waitSeconds);
      }
      const onAnswer = draw ? ({ fetches }: Counts) => port.postMessage({ jobId, progress: { stage: "resolve", fetches } }) : undefined;
      const outcome = await drive(resolve, time, onAnswer, job.refresh, job.token);
      if ("done" in outcome) return { result: outcome, loaded: ready };
      const { error, ...counts } = outcome;
      return { result: { ...counts, error: fields(error, sosie) } };
    } catch (error) {
      return { result: { ...empty, error: fields(error, sosie) } };
    }
  }

  async function first(jobId: number, draw: Draw, done: string, ready: Loaded): Promise<void> {
    const state: Drawing = {
      jobId,
      painter: painter(ready.sosie, ready.memory, (error) => fields(error, ready.sosie)),
      resolved: new TextEncoder().encode(done),
      stop: new AbortController(),
      phase: { value: "packs" },
      ahead: new Map(draw.ahead?.map((file) => [file, given()])),
    };
    drawing = state;
    const drawn = await drawFirst(state.painter, state.resolved, draw, {
      fetch: async (url, init) => {
        const file = draw.ahead?.find((file) => draw.assets.packs[file].url === url);
        const bytes = file && (await Promise.race([state.ahead.get(file)!.bytes, aborted(state.stop.signal)]));
        return bytes ? new Response(bytes) : fetch(url, init);
      },
      digest: (bytes) => crypto.subtle.digest("SHA-256", bytes),
      signal: state.stop.signal,
      phase: state.phase,
      progress: (progress) => port.postMessage({ jobId, progress }),
    });
    state.phase.value = drawn.kind === "image" ? "image" : "ended";
    post(jobId, 0, drawn);
  }

  function post(jobId: number, op: number, drawn: Drawn): void {
    port.postMessage({ jobId, op, drawn, at: performance.timeOrigin + performance.now() }, drawn.kind === "image" ? [drawn.png] : []);
  }

  port.addEventListener("message", ({ data }) => {
    if ("warm" in data) {
      module(data.warm).catch(() => undefined);
      return;
    }
    if ("decision" in data) {
      decisions.get(data.jobId)?.(data);
      decisions.delete(data.jobId);
      return;
    }
    if ("redraw" in data) {
      if (drawing?.jobId === data.jobId && drawing.phase.value === "image") post(data.jobId, data.op, drawing.painter.render(drawing.resolved, data.redraw));
      return;
    }
    if ("stopPacks" in data) {
      if (drawing?.jobId === data.jobId && drawing.phase.value === "packs") drawing.stop.abort();
      return;
    }
    if ("pack" in data) {
      if (drawing?.jobId === data.jobId) drawing.ahead.get(data.pack)?.settle(data.bytes);
      return;
    }
    const job = data;
    if (job.draw) port.postMessage({ jobId: job.jobId, progress: { stage: "start" } });
    void run(job).then(async ({ result, loaded: ready }) => {
      port.postMessage({ jobId: job.jobId, result });
      if (job.draw && ready && "done" in result) await first(job.jobId, job.draw, result.done, ready);
    });
  });
}
