import { drive, type Failed, type Need, type Received, type Stepper } from "../../src/lib/sosie/driver.ts";
import { clock, fields, type ErrorFields, type Result } from "../../src/lib/sosie/job.ts";
import { load, type Resolve } from "../../src/lib/sosie/load.ts";

export type Feed = (Omit<Received, "body"> & { body: string }) | Failed;

export type Run =
  | { kind: "link"; link: string; nowMs: number; frozen: boolean }
  | { kind: "spec"; bytes: Uint8Array; nowMs: number }
  | { kind: "calls"; count: number; nowMs: number }
  | { kind: "stub"; needs: Need[]; token?: string }
  | { kind: "direct"; link: string; nowMs: number; feed: Feed[] };

export type Ran = { result: Result; steps: number[]; memory: number; ms: number; fails: Failed[] };

export type Direct = { error: ErrorFields | undefined; instance: boolean; steps: number };

const loaded = load("/replay-test/wasm");

function timed(resolve: Resolve, steps: number[]): Stepper {
  return {
    step: () => {
      const start = performance.now();
      try {
        return resolve.step();
      } finally {
        steps.push(performance.now() - start);
      }
    },
    answer: (init) => resolve.answer(init),
    fail: (init) => resolve.fail(init),
  };
}

function stub(needs: Need[], fails: Failed[]): Stepper {
  let next = 0;
  return {
    step: () => (next < needs.length ? { need: needs[next] } : { done: "{}" }),
    answer: () => {
      next += 1;
    },
    fail: (init) => {
      fails.push({ code: init.code, message: init.message });
      next = needs.length;
    },
  };
}

async function run(message: Run): Promise<Ran | Direct> {
  const { sosie, memory } = await loaded;
  const steps: number[] = [];
  const fails: Failed[] = [];
  const start = performance.now();
  let stepper: Stepper;
  try {
    switch (message.kind) {
      case "link":
        stepper = timed(sosie.Resolve.link(message.link, message.nowMs), steps);
        break;
      case "spec":
        stepper = timed(sosie.Resolve.spec!(message.bytes, message.nowMs), steps);
        break;
      case "calls":
        stepper = timed(sosie.Resolve.calls!(message.count, message.nowMs), steps);
        break;
      case "stub":
        stepper = stub(message.needs, fails);
        break;
      case "direct": {
        let count = 0;
        try {
          const resolve = sosie.Resolve.link(message.link, message.nowMs);
          for (const item of message.feed) {
            count += 1;
            resolve.step();
            if ("code" in item) resolve.fail({ ...item, ms: 0 });
            else resolve.answer({ ...item, body: new TextEncoder().encode(item.body), ms: 0 });
          }
          count += 1;
          resolve.step();
          return { error: undefined, instance: false, steps: count };
        } catch (error) {
          return { error: fields(error, sosie), instance: error instanceof sosie.SosieError, steps: count };
        }
      }
    }
  } catch (error) {
    return { result: { fetches: 0, answers: 0, delivered: 0, read: 0, error: fields(error, sosie) }, steps, memory: memory.buffer.byteLength, ms: 0, fails };
  }
  const frozen = message.kind !== "link" || message.frozen;
  const outcome = await drive(stepper, clock("nowMs" in message ? message.nowMs : 0, frozen), undefined, false, message.kind === "stub" ? message.token : undefined);
  const ms = performance.now() - start;
  const result: Result = "done" in outcome ? outcome : { ...outcome, error: fields(outcome.error, sosie) };
  return { result, steps, memory: memory.buffer.byteLength, ms, fails };
}

self.addEventListener("message", ({ data }: MessageEvent<Run & { id: number }>) => {
  void run(data).then((reply) => self.postMessage({ id: data.id, ...reply }));
});

void loaded.then(
  ({ bytes }) => self.postMessage({ ready: true, bytes }),
  (error: unknown) => self.postMessage({ ready: false, error: String(error) }),
);
