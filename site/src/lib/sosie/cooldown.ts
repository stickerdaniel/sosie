import type { Decision, ErrorFields, FromWorker, Job, Result } from "./job.ts";

export type Block =
  | { kind: "full"; code: "rate-limited" | "rate-limited-secondary"; reset: number }
  | { kind: "partial"; remaining: number; reset: number };

export type RateError = Pick<ErrorFields, "code" | "remaining" | "reset">;

export type Clock = { now(): number };

export function record(state: Block | undefined, error: RateError): Block | undefined {
  const { code, remaining, reset } = error;
  if (reset === undefined) return state;
  if (code === "rate-limited-secondary") return { kind: "full", code, reset };
  if (code !== "rate-limited") return state;
  return remaining ? { kind: "partial", remaining, reset } : { kind: "full", code, reset };
}

export function active(state: Block | undefined, nowMs: number): Block | undefined {
  return state && nowMs < state.reset * 1000 ? state : undefined;
}

export function admits(state: Block | undefined, budget: number, nowMs: number): boolean {
  const block = active(state, nowMs);
  if (!block) return true;
  return block.kind === "partial" && budget <= block.remaining;
}

export function reserve(state: Block | undefined, budget: number): Block | undefined {
  return state?.kind === "partial" ? { ...state, remaining: state.remaining - budget } : state;
}

export function waitSeconds(block: Block, nowMs: number): number {
  return Math.max(0, block.reset - Math.floor(nowMs / 1000));
}

export interface JobWorker {
  postMessage(message: Job | Decision): void;
  addEventListener(type: "message", listener: (event: MessageEvent<FromWorker>) => void): void;
  terminate(): void;
}

export type Submitted = Result | { cancelled: true };

type Live = { jobId: number; worker: JobWorker; settle: (result: Submitted) => void; done: boolean };

const none = { fetches: 0, answers: 0, delivered: 0, read: 0 };

export class Jobs {
  state: Block | undefined;
  private current: Live | undefined;
  private next = 1;

  constructor(
    private readonly spawn: () => JobWorker,
    private readonly clock: Clock = { now: () => Date.now() },
  ) {}

  submit(link: string, frozen = false): Promise<Submitted> {
    this.cancel();
    const nowMs = this.clock.now();
    const block = active(this.state, nowMs);
    if (block?.kind === "full") {
      const remaining = block.code === "rate-limited" ? 0 : undefined;
      const error = { code: block.code, message: `${block.code}: retry in ${waitSeconds(block, nowMs)} s`, waitSeconds: waitSeconds(block, nowMs), remaining, reset: block.reset, sosieError: false };
      return Promise.resolve({ ...none, error });
    }
    const jobId = this.next++;
    const worker = this.spawn();
    return new Promise((settle) => {
      const live: Live = { jobId, worker, settle, done: false };
      this.current = live;
      worker.addEventListener("message", ({ data }) => this.receive(live, worker, data));
      worker.postMessage({ jobId, link, nowMs, partial: block?.kind === "partial", frozen });
    });
  }

  cancel(): void {
    const live = this.current;
    if (!live) return;
    this.current = undefined;
    live.worker.terminate();
    if (!live.done) live.settle({ cancelled: true });
  }

  private receive(live: Live, worker: JobWorker, data: FromWorker): void {
    if (live !== this.current || live.done || data.jobId !== live.jobId || worker !== live.worker) return;
    if ("budget" in data) {
      this.decide(live, data.budget);
      return;
    }
    live.done = true;
    if ("error" in data.result) this.state = record(this.state, data.result.error);
    live.settle(data.result);
  }

  private decide({ jobId, worker }: Live, budget: number): void {
    const nowMs = this.clock.now();
    if (admits(this.state, budget, nowMs)) {
      this.state = reserve(active(this.state, nowMs), budget);
      worker.postMessage({ jobId, decision: "go" });
      return;
    }
    const block = active(this.state, nowMs)!;
    const remaining = block.kind === "partial" ? block.remaining : 0;
    worker.postMessage({ jobId, decision: "stop", code: "rate-limited", remaining, reset: block.reset, waitSeconds: waitSeconds(block, nowMs) });
  }
}
