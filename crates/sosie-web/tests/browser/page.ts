import type { Job, Outcome, Reply, Request } from "./protocol.ts";

const worker = new Worker("/worker.js", { type: "module" });
const pending = new Map<number, (outcome: Outcome) => void>();
let next = 0;

worker.addEventListener("message", (event: MessageEvent<Reply>) => {
  pending.get(event.data.id)?.(event.data.outcome);
  pending.delete(event.data.id);
});

worker.addEventListener("error", (event: ErrorEvent) => {
  for (const settle of pending.values()) settle({ ok: false, code: "worker-error", message: event.message, trapped: false });
  pending.clear();
});

window.harness = {
  run(job: Job): Promise<Outcome> {
    return new Promise((settle) => {
      const request: Request = { id: next++, job };
      pending.set(request.id, settle);
      worker.postMessage(request);
    });
  },
};
