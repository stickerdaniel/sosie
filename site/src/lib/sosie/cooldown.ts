import type { Ahead, Draw, Drawn, ErrorFields, FromWorker, JobSource, Progress, Result, ToWorker, View, Warm } from "./job.ts";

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
  postMessage(message: ToWorker): void;
  addEventListener(type: "message", listener: (event: MessageEvent<FromWorker>) => void): void;
  addEventListener(type: "error" | "messageerror", listener: (event: Event) => void): void;
  terminate(): void;
}

export type Submitted = Result | { cancelled: true };

export type Ended = { kind: "cancelled" } | { kind: "worker-failed"; message: string };

export type Listener = {
  progress(progress: Progress): void;
  drawn(op: number, drawn: Drawn): void;
  ended(ended: Ended): void;
};

export type Bearer = { token: string; identity: string; admit(): boolean };

export const AUTH_CHANGED = "auth-changed";

type Live = {
  jobId: number;
  identity: string;
  admit: (() => boolean) | undefined;
  worker: JobWorker;
  settle: ((result: Submitted) => void) | undefined;
  done: boolean;
  listener: Listener | undefined;
  timer: ReturnType<typeof setTimeout> | undefined;
};

export const FIRST_MESSAGE_MS = 15_000;

const none = { fetches: 0, answers: 0, delivered: 0, read: 0 };

export class Jobs {
  private readonly states = new Map<string, Block>();
  private identity = "anon";
  private current: Live | undefined;
  private spare: JobWorker | undefined;
  private next = 1;

  constructor(
    private readonly spawn: () => JobWorker,
    private readonly clock: Clock = { now: () => Date.now() },
    private readonly firstMessageMs = FIRST_MESSAGE_MS,
  ) {}

  get state(): Block | undefined {
    return this.states.get(this.identity);
  }

  set state(block: Block | undefined) {
    this.keep(this.identity, block);
  }

  private keep(identity: string, block: Block | undefined): void {
    if (block) this.states.set(identity, block);
    else this.states.delete(identity);
  }

  submit(input: string | JobSource, frozen = false, draw?: Draw, listener?: Listener, bearer?: Bearer): Promise<Submitted> {
    this.cancel();
    this.identity = bearer?.identity ?? "anon";
    const nowMs = this.clock.now();
    const plain = typeof input === "string" ? { link: input } : input;
    const source = bearer && "link" in plain ? { ...plain, token: bearer.token } : plain;
    const block = "link" in source ? active(this.state, nowMs) : undefined;
    if (block?.kind === "full") {
      const remaining = block.code === "rate-limited" ? 0 : undefined;
      const error = { code: block.code, message: `${block.code}: retry in ${waitSeconds(block, nowMs)} s`, waitSeconds: waitSeconds(block, nowMs), remaining, reset: block.reset, sosieError: false };
      return Promise.resolve({ ...none, error });
    }
    const jobId = this.next++;
    let worker: JobWorker;
    try {
      worker = this.spare ?? this.spawn();
      this.spare = undefined;
    } catch (error) {
      const message = `the worker could not start: ${String(error)}`;
      listener?.ended({ kind: "worker-failed", message });
      return Promise.resolve({ ...none, error: { code: "worker-failed", message, sosieError: false } });
    }
    return new Promise((settle) => {
      const live: Live = { jobId, identity: this.identity, admit: bearer?.admit, worker, settle, done: false, listener, timer: undefined };
      this.current = live;
      worker.addEventListener("message", ({ data }) => this.receive(live, worker, data));
      worker.addEventListener("error", () => this.failed(live, "the worker failed to load or threw"));
      worker.addEventListener("messageerror", () => this.failed(live, "a worker message could not be read"));
      if (draw) live.timer = setTimeout(() => this.failed(live, `the worker sent no message within ${this.firstMessageMs} ms`), this.firstMessageMs);
      const partial = block?.kind === "partial";
      const job = { ...source, jobId, nowMs, partial, frozen };
      this.post(live, draw ? { ...job, draw } : job);
    });
  }

  warm(warm: Warm): void {
    if (this.spare || this.current) return;
    let worker: JobWorker;
    try {
      worker = this.spawn();
    } catch {
      return;
    }
    this.spare = worker;
    const drop = () => {
      if (this.spare !== worker) return;
      this.spare = undefined;
      worker.terminate();
    };
    worker.addEventListener("error", drop);
    worker.addEventListener("messageerror", drop);
    try {
      worker.postMessage({ warm });
    } catch {
      drop();
    }
  }

  private post(live: Live, message: ToWorker): void {
    try {
      live.worker.postMessage(message);
    } catch (error) {
      this.failed(live, `a message could not reach the worker: ${String(error)}`);
    }
  }

  send(message: { op: number; redraw: View } | { stopPacks: true } | Ahead): void {
    const live = this.current;
    if (live) this.post(live, { jobId: live.jobId, ...message });
  }

  cancel(): void {
    const live = this.end();
    if (!live) return;
    live.settle?.({ cancelled: true });
    live.listener?.ended({ kind: "cancelled" });
  }

  private end(): Live | undefined {
    const live = this.current;
    if (!live) return undefined;
    this.current = undefined;
    clearTimeout(live.timer);
    live.worker.terminate();
    return live;
  }

  private failed(live: Live, message: string): void {
    if (live !== this.current) return;
    this.end();
    live.settle?.({ ...none, error: { code: "worker-failed", message, sosieError: false } });
    live.settle = undefined;
    live.listener?.ended({ kind: "worker-failed", message });
  }

  private receive(live: Live, worker: JobWorker, data: FromWorker): void {
    if (live !== this.current || data.jobId !== live.jobId || worker !== live.worker) return;
    clearTimeout(live.timer);
    if ("progress" in data) {
      live.listener?.progress(data.progress);
      return;
    }
    if ("drawn" in data) {
      live.listener?.drawn(data.op, data.drawn);
      return;
    }
    if (live.done) return;
    if ("budget" in data) {
      this.decide(live, data.budget);
      return;
    }
    live.done = true;
    if ("error" in data.result) this.keep(live.identity, record(this.states.get(live.identity), data.result.error));
    const settle = live.settle;
    live.settle = undefined;
    settle?.(data.result);
  }

  private decide(live: Live, budget: number): void {
    const { jobId } = live;
    if (live.admit && !live.admit()) {
      this.end();
      live.settle?.({ ...none, error: { code: AUTH_CHANGED, message: "the sign-in changed before the job started", sosieError: false } });
      live.settle = undefined;
      return;
    }
    const nowMs = this.clock.now();
    const state = this.states.get(live.identity);
    if (admits(state, budget, nowMs)) {
      this.keep(live.identity, reserve(active(state, nowMs), budget));
      this.post(live, { jobId, decision: "go" });
      return;
    }
    const block = active(state, nowMs)!;
    const remaining = block.kind === "partial" ? block.remaining : 0;
    this.post(live, { jobId, decision: "stop", code: "rate-limited", remaining, reset: block.reset, waitSeconds: waitSeconds(block, nowMs) });
  }
}
