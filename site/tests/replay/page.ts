import { Jobs, record, type Block, type JobWorker, type RateError, type Submitted } from "../../src/lib/sosie/cooldown.ts";
import type { Decision, FromWorker, Job, Result, ToWorker } from "../../src/lib/sosie/job.ts";
import type { Direct, Ran, Run, Spun } from "./worker.ts";

const LINK_WORKER = "/replay-test/link-worker.js";
const TEST_WORKER = "/replay-test/test-worker.js";

class Held implements JobWorker {
  private readonly worker = new Worker(LINK_WORKER, { type: "module" });
  private readonly listeners: Array<(event: MessageEvent<FromWorker>) => void> = [];

  constructor(private readonly harness: Harness) {
    this.worker.addEventListener("message", (event: MessageEvent<FromWorker>) => {
      if (this.harness.holding) this.harness.held.push(() => this.deliver(event));
      else this.deliver(event);
    });
  }

  private deliver(event: MessageEvent<FromWorker>): void {
    for (const listener of this.listeners) listener(event);
  }

  postMessage(message: ToWorker): void {
    if (!("redraw" in message) && !("stopPacks" in message) && !("pack" in message) && !("warm" in message)) this.harness.posted.push(message);
    this.worker.postMessage(message);
  }

  addEventListener(type: "message", listener: (event: MessageEvent<FromWorker>) => void): void;
  addEventListener(type: "error" | "messageerror", listener: (event: Event) => void): void;
  addEventListener(type: "message" | "error" | "messageerror", listener: (event: MessageEvent<FromWorker>) => void): void {
    if (type === "message") this.listeners.push(listener);
    else this.worker.addEventListener(type, listener as (event: Event) => void);
  }

  terminate(): void {
    this.worker.terminate();
  }
}

class Harness {
  now = 0;
  spawned = 0;
  holding = false;
  held: Array<() => void> = [];
  posted: Array<Job | Decision> = [];
  submitted: Array<Promise<Submitted>> = [];
  readonly jobs = new Jobs(
    () => {
      this.spawned += 1;
      return new Held(this);
    },
    { now: () => this.now },
  );

  start(link: string): number {
    this.submitted.push(this.jobs.submit(link, true));
    return this.submitted.length - 1;
  }

  result(index: number): Promise<Submitted> {
    return this.submitted[index]!;
  }

  release(): void {
    const held = this.held;
    this.held = [];
    for (const deliver of held) deliver();
  }

  record(error: RateError): void {
    this.jobs.state = record(this.jobs.state, error);
  }

  state(): Block | undefined {
    return this.jobs.state;
  }
}

const tester = new Worker(TEST_WORKER, { type: "module" });
const pending = new Map<number, (reply: Ran | Direct | Spun) => void>();
let next = 0;
const ready = new Promise<{ ready: boolean; bytes?: number; error?: string }>((resolve) => {
  tester.addEventListener("message", ({ data }) => {
    if ("ready" in data) resolve(data);
    else pending.get(data.id)?.(data);
  });
});

function run(message: Run): Promise<Ran | Direct | Spun> {
  const id = next++;
  return new Promise((resolve) => {
    pending.set(id, resolve);
    tester.postMessage({ ...message, id });
  });
}

function link(url: string, nowMs: number, frozen: boolean): Promise<Result> {
  const worker = new Worker(LINK_WORKER, { type: "module" });
  return new Promise((resolve) => {
    worker.addEventListener("message", ({ data }: MessageEvent<FromWorker>) => {
      if ("result" in data) {
        resolve(data.result);
        worker.terminate();
      }
    });
    worker.postMessage({ jobId: 1, link: url, nowMs, partial: false, frozen } satisfies Job);
  });
}

const sosie = { ready, run, link, harness: new Harness() };

declare global {
  interface Window {
    sosie: typeof sosie;
  }
}

window.sosie = sosie;
