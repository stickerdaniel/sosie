import { drive, type Clock, type Counts } from "./driver.ts";
import { load, type Loaded, type Sosie } from "./load.ts";

export type ErrorFields = {
  code: string;
  message: string;
  waitSeconds?: number | undefined;
  remaining?: number | undefined;
  reset?: number | undefined;
  sosieError: boolean;
};

export type Result = Counts & ({ done: string } | { error: ErrorFields });

export type Job = { jobId: number; link: string; nowMs: number; partial: boolean; frozen?: boolean };

export type Decision =
  | { jobId: number; decision: "go" }
  | { jobId: number; decision: "stop"; code: "rate-limited"; remaining: number; reset: number; waitSeconds: number };

export type FromWorker = { jobId: number; budget: number } | { jobId: number; result: Result };

export interface Port {
  postMessage(message: FromWorker): void;
  addEventListener(type: "message", listener: (event: MessageEvent) => void): void;
}

export function fields(error: unknown, sosie: Sosie): ErrorFields {
  if (error instanceof sosie.SosieError) {
    const { code, message, waitSeconds, remaining, reset } = error;
    return { code, message, waitSeconds, remaining, reset, sosieError: true };
  }
  return { code: "worker-failed", message: String(error), sosieError: false };
}

export function clock(nowMs: number, frozen = false): Clock {
  const start = performance.now();
  return { now: () => nowMs, elapsed: frozen ? () => 0 : () => Math.round(performance.now() - start) };
}

const empty = { fetches: 0, answers: 0, delivered: 0, read: 0 };

export function serve(port: Port, base: string): void {
  let loaded: Promise<Loaded> | undefined;
  const decisions = new Map<number, (decision: Decision) => void>();

  async function run({ jobId, link, nowMs, partial, frozen }: Job): Promise<Result> {
    let sosie: Sosie;
    try {
      ({ sosie } = await (loaded ??= load(base)));
    } catch (error) {
      return { ...empty, error: { code: "module-failed", message: String(error), sosieError: false } };
    }
    try {
      const time = clock(nowMs, frozen);
      const resolve = sosie.Resolve.link(link, nowMs);
      if (partial) {
        const decision = await new Promise<Decision>((settle) => {
          decisions.set(jobId, settle);
          port.postMessage({ jobId, budget: resolve.budget ?? 0 });
        });
        if (decision.decision === "stop") throw sosie.SosieError.rateLimited(decision.remaining, decision.reset, decision.waitSeconds);
      }
      const outcome = await drive(resolve, time);
      if ("done" in outcome) return outcome;
      const { error, ...counts } = outcome;
      return { ...counts, error: fields(error, sosie) };
    } catch (error) {
      return { ...empty, error: fields(error, sosie) };
    }
  }

  port.addEventListener("message", ({ data }: MessageEvent<Job | Decision>) => {
    if ("decision" in data) {
      decisions.get(data.jobId)?.(data);
      decisions.delete(data.jobId);
      return;
    }
    void run(data).then((result) => port.postMessage({ jobId: data.jobId, result }));
  });
}
