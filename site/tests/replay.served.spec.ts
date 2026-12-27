import type { Page } from "@playwright/test";
import type { Result } from "../src/lib/sosie/job.ts";
import { expect, sequence, test, type Exchange, type Handler, type Mock } from "./mock.ts";
import { busiestThread, cpuMs } from "./processes.ts";
import type { Ran } from "./replay/worker.ts";
import { specBytes, trace, traces, type Trace } from "./traces.ts";

const FORBIDDEN_HEADERS = ["x-github-api-version", "authorization", "cookie"];

test.beforeEach(async ({ page }) => {
  await page.goto("/replay-test/");
  expect(await page.evaluate(() => window.sosie.ready)).toMatchObject({ ready: true });
});

async function replay(page: Page, t: Trace, frozen = true): Promise<Ran> {
  const input = t.input;
  if ("link" in input) {
    const result = await page.evaluate(([link, now, frozen]) => window.sosie.link(link, now, frozen), [input.link, t.now, frozen] as const);
    return { result, memory: 0, ms: 0, fails: [] };
  }
  if ("spec" in input) {
    return (await page.evaluate(([bytes, now]) => window.sosie.run({ kind: "spec", bytes: new Uint8Array(bytes), nowMs: now }), [specBytes(t), t.now] as const)) as Ran;
  }
  return (await page.evaluate(([count, now]) => window.sosie.run({ kind: "calls", count, nowMs: now }), [input.calls, t.now] as const)) as Ran;
}

function output(result: Result): string {
  if ("done" in result) return result.done;
  const { code, waitSeconds, remaining, reset } = result.error;
  return JSON.stringify({ code, waitSeconds, remaining, reset });
}

function sent(mock: Mock): Array<Pick<Exchange, "method" | "url" | "accept" | "requestBody">> {
  return mock.requests.map((r) => ({ method: r.method as Exchange["method"], url: r.url, accept: r.headers.accept ?? "", requestBody: r.method === "POST" ? r.body : null }));
}

for (const t of traces()) {
  test(`${t.name} sends its recorded requests in order and yields its native output byte for byte`, async ({ page, mock }) => {
    test.setTimeout(60_000);
    mock.handle(sequence(t.exchanges));
    const { result } = await replay(page, t);
    expect(mock.mismatches).toEqual([]);
    expect(sent(mock)).toEqual(t.exchanges.map(({ method, url, accept, requestBody }) => ({ method, url, accept, requestBody })));
    expect(result.fetches).toBe(t.exchanges.length);
    expect(output(result)).toBe(t.expected);
    for (const request of mock.requests) for (const name of FORBIDDEN_HEADERS) expect(request.headers[name], `${request.url} ${name}`).toBeUndefined();
    const posts = t.exchanges.filter((e) => e.method === "POST");
    for (const post of mock.requests.filter((r) => r.method === "POST")) expect(post.headers["content-type"]).toBe("application/json");
    if (posts.length) {
      expect(mock.preflights.length).toBeGreaterThanOrEqual(1);
      expect(new Set(mock.preflights)).toEqual(new Set(["https://api.github.com/markdown"]));
    } else {
      expect(mock.preflights).toEqual([]);
    }
    if ("done" in result && !("calls" in t.input)) expect(JSON.parse(result.done).resolve.calls).toBe(t.exchanges.length);
  });
}

for (const at of [0, 2]) {
  test(`a request whose Accept differs from the trace at exchange ${at + 1} gets HTTP 598 and fails the link`, async ({ page, mock }) => {
    const t = trace("issue-comment");
    const exchanges = t.exchanges.map((e, i) => (i === at ? { ...e, accept: "application/vnd.github+json" } : e));
    mock.handle(sequence(exchanges));
    const { result } = await replay(page, { ...t, exchanges });
    expect(mock.mismatches).toHaveLength(1);
    expect(mock.mismatches[0]).toContain(`exchange ${at + 1}`);
    expect(result.fetches).toBe(at + 1);
    expect("error" in result && result.error.code).toBe("github-status");
  });
}

test("the production clock reports the network time of the link in resolve.ms", async ({ page, mock }) => {
  const t = trace("issue-comment");
  const strict = sequence(t.exchanges);
  const delayed: Handler = (request, response, mismatch) => setTimeout(() => strict(request, response, mismatch), 50);
  mock.handle(delayed);
  const { result } = await replay(page, t, false);
  expect(mock.mismatches).toEqual([]);
  const ms: number = JSON.parse("done" in result ? result.done : "{}").resolve.ms;
  test.info().annotations.push({ type: "resolve.ms", description: `${ms} ms for ${t.exchanges.length} calls` });
  expect(ms).toBeGreaterThanOrEqual(50 * t.exchanges.length);
});

const COST = { sum: 2_000, step: 250, memory: 256 * 1024 * 1024 };

test("replaying 30 calls of 32 MiB stays inside the replay cost gate", async ({ page, mock, browserName, browserServer }) => {
  test.skip(process.platform !== "linux", "only Linux lists the CPU time of each thread under /proc");
  test.setTimeout(120_000);
  const worker = await busiestThread(browserServer.process().pid!, () => page.evaluate(() => window.sosie.run({ kind: "spin" })));
  expect(worker.ms, "CPU time of the worker for 100 million steps").toBeGreaterThan(30);
  const lines: string[] = [];
  for (const name of ["calls-30", "review-spec", "review-25"]) {
    const t = trace(name);
    const answer = sequence(t.exchanges);
    const marks = [cpuMs(worker.thread)];
    mock.handle((...exchange) => {
      marks.push(cpuMs(worker.thread));
      answer(...exchange);
    });
    const ran = "link" in t.input
      ? ((await page.evaluate(([link, now]) => window.sosie.run({ kind: "link", link, nowMs: now, frozen: true }), [t.input.link, t.now] as const)) as Ran)
      : await replay(page, t);
    expect(output(ran.result)).toBe(t.expected);
    marks.push(cpuMs(worker.thread));
    const steps = marks.slice(1).map((mark, i) => mark - marks[i]!);
    const sum = steps.reduce((a, b) => a + b, 0);
    const largest = Math.max(...steps);
    const line = `${browserName} ${name}: ${steps.length} steps, ${sum.toFixed(1)} ms of CPU time summed, ${largest.toFixed(1)} ms largest, ${ran.memory} bytes of WebAssembly memory`;
    lines.push(line);
    test.info().annotations.push({ type: "replay cost", description: line });
    if (name === "calls-30") {
      expect(steps).toHaveLength(t.exchanges.length + 1);
      expect(sum, "CPU time of the worker for the whole replay").toBeLessThan(COST.sum);
      expect(largest, "CPU time of the worker between two requests").toBeLessThan(COST.step);
      expect(ran.memory).toBeLessThan(COST.memory);
    }
  }
  console.log(lines.join("\n"));
});
