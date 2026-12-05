import type { APIRequestContext, BrowserContext, BrowserType, LaunchOptions, Page } from "@playwright/test";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { ERROR_COPY } from "../src/lib/demo/on/copy.ts";
import { ASSETS } from "../src/lib/sosie/assets.gen.ts";
import { expect, sequence, stream, test as mocked, type Mock } from "./mock.ts";
import { variant } from "../plugins/demo.ts";
import { RECORD, RECORDED, type Record as PaceRecord, type Wire } from "./pace.ts";
import { trace, TRACES, type Trace } from "./traces.ts";

const test = mocked.extend<{ browserType: BrowserType }>({ browserType: async ({ playwright, browserName }, use) => use(playwright[browserName]) });

const RUNS = 5;
const COLD_MS = 5_000;
const WARM_MS = 2_000;
const RECOVERY_MS = 30_000;
const MiB = 1 << 20;
const LOCK: Record<string, string> = JSON.parse(readFileSync(join(TRACES, "renders.lock.json"), "utf8"));
const COMMENT = trace("issue-comment");

type Pace = { mbps: number; rtt: number };
type Sample = { label: string; gated: number | null; complete: boolean; missing: string[]; enterAfterLoad: number | null; spans: number[]; wire: Wire; memory?: number };
type Results = { project: string; record: unknown; samples: Sample[]; gates: Record<string, { median: number | null; complete: number; limit?: number }> };

declare global {
  interface Window {
    spans: { render: Map<string, number>; spans: number[] };
  }
}

const median = (values: number[]) => (values.length ? values.toSorted((a, b) => a - b)[values.length >> 1]! : null);
const linkOf = (t: Trace) => ("link" in t.input ? t.input.link : "");
const lockRow = (t: Trace, width: number) => LOCK[`${t.name}-${width}-light.png`];
type Preview = Extract<PaceRecord, { mode: "preview" }>;

function verified(): Preview {
  if (!existsSync(RECORD)) throw new Error(`${RECORD} is missing; run bun tests/bench/record.ts --run <ci.yml run id> <preview origin> first`);
  const record: PaceRecord = JSON.parse(readFileSync(RECORD, "utf8"));
  if (record.mode !== "preview") throw new Error(`${RECORD} is a ${record.mode} record, and the device gates need a preview record`);
  const sha = /^[0-9a-f]{40}$/;
  if (!Number.isInteger(record.run) || !/^sha256:[0-9a-f]{64}$/.test(record.digest) || !sha.test(record.head) || !sha.test(record.merge)) throw new Error(`${RECORD} lacks the run, digest, head or merge`);
  for (const url of [ASSETS.wasm.url, ASSETS.worker]) {
    const served = record.files[url];
    if (!served || !existsSync(join(RECORDED, served.body))) throw new Error(`${RECORD} has no recorded payload for ${url}`);
  }
  const on = variant(process.cwd(), "on").dir;
  if (!record.roots?.includes(on)) throw new Error(`${RECORD} did not check the on root ${on} against the artifact`);
  return record;
}

let record: Preview;
test.beforeAll(() => {
  record = verified();
});

const recordedBytes = (url: string) => readFileSync(join(RECORDED, record.files[url]!.body)).length;

const results = (): Results => {
  const file = join(RECORDED, `device-${test.info().project.name}.json`);
  return existsSync(file) ? JSON.parse(readFileSync(file, "utf8")) : { project: test.info().project.name, record, samples: [], gates: {} };
};
const save = (data: Results) => {
  mkdirSync(RECORDED, { recursive: true });
  writeFileSync(join(RECORDED, `device-${test.info().project.name}.json`), `${JSON.stringify(data, null, 2)}\n`);
};

async function fresh(browserType: BrowserType, mock: Mock, throttle: boolean): Promise<{ context: BrowserContext; page: Page }> {
  const { browserName: _browser, defaultBrowserType: _default, launchOptions, ...use } = test.info().project.use as Record<string, unknown>;
  const profiles = test.info().outputPath("profiles");
  mkdirSync(profiles, { recursive: true });
  const context = await browserType.launchPersistentContext(mkdtempSync(join(profiles, "p-")), { ...use, ...(launchOptions as LaunchOptions | undefined), proxy: { server: mock.proxy, bypass: "127.0.0.1" } });
  const page = context.pages()[0] ?? (await context.newPage());
  if (throttle) await (await context.newCDPSession(page)).send("Emulation.setCPUThrottlingRate", { rate: 4 });
  await page.addInitScript(() => {
    const spans = { render: new Map<string, number>(), spans: [] as number[] };
    window.spans = spans;
    const Original = window.Worker;
    let workers = 0;
    window.Worker = class extends Original {
      constructor(...args: ConstructorParameters<typeof Worker>) {
        super(...args);
        const id = workers++;
        this.addEventListener("message", ({ data }: MessageEvent) => {
          if (data?.progress?.stage === "render") spans.render.set(`${id}:${data.jobId}`, data.progress.at);
          if (data?.drawn && data.op === 0 && spans.render.has(`${id}:${data.jobId}`)) spans.spans.push(data.at - spans.render.get(`${id}:${data.jobId}`)!);
        });
      }
    };
  });
  return { context, page };
}

const fixNow = (page: Page, now: number) =>
  page.addInitScript((now) => {
    Date.now = () => now;
  }, now);

function armed(mock: Mock, t: Trace, pace: Pace) {
  const strict = sequence(t.exchanges);
  mock.mismatches.length = 0;
  mock.handle((request, response, mismatch) => setTimeout(() => strict(request, response, mismatch), pace.rtt));
  return strict;
}

const submit = (page: Page, link: string) =>
  page.evaluate(async (link) => {
    if (document.readyState !== "complete") await new Promise((resolve) => addEventListener("load", resolve, { once: true }));
    while (!document.querySelector("[data-demo-ready]")) await new Promise((resolve) => requestAnimationFrame(resolve));
    const input = document.querySelector<HTMLInputElement>("#demo-url")!;
    input.value = link;
    input.dispatchEvent(new Event("input", { bubbles: true }));
    input.form!.requestSubmit();
    const navigation = performance.getEntriesByType("navigation")[0] as PerformanceNavigationTiming;
    return performance.getEntriesByName("sosie-enter").at(-1)!.startTime - navigation.loadEventEnd;
  }, link);

const LOAD_TO_ENTER_MS = 1_000;

async function settled(page: Page): Promise<void> {
  await page.waitForFunction(() => performance.getEntriesByName("sosie-image").length > 0 || document.querySelector('[role="alert"]'), undefined, { timeout: 120_000 });
}

async function judge(page: Page, request: APIRequestContext, mock: Mock, strict: ReturnType<typeof sequence>, t: Trace, width: number, label: string, wire: Wire): Promise<Sample> {
  const missing: string[] = [];
  const marks = await page.evaluate(() => ({ enter: performance.getEntriesByName("sosie-enter").at(-1)?.startTime, image: performance.getEntriesByName("sosie-image").at(-1)?.startTime }));
  if (marks.enter === undefined || marks.image === undefined) missing.push("marks");
  if (strict.next() !== t.exchanges.length || mock.mismatches.length) missing.push(`sequence ${strict.next()}/${t.exchanges.length}, ${mock.mismatches.join("; ")}`);
  const view = await page.evaluate(() => {
    const img = document.querySelector<HTMLImageElement>("[data-demo-image]");
    return { natural: img ? [img.naturalWidth, img.naturalHeight] : null, overflow: document.documentElement.scrollWidth > innerWidth };
  });
  if (view.overflow) missing.push("overflow");
  const bytes = view.natural
    ? await Promise.all([page.waitForEvent("download", { timeout: 60_000 }), page.getByRole("link", { name: "Download PNG" }).click({ timeout: 60_000 })])
        .then(async ([download]) => readFileSync(await download.path()))
        .catch((error: Error) => void missing.push(`download: ${error.message.split("\n")[0]}`))
    : undefined;
  if (view.natural && bytes) {
    const pixels = [bytes.readUInt32BE(16), bytes.readUInt32BE(20)];
    if (pixels.join("x") !== view.natural.join("x")) missing.push(`natural ${view.natural.join("x")} != pixels ${pixels.join("x")}`);
    if (createHash("sha256").update(bytes).digest("hex") !== lockRow(t, width)) missing.push("png differs from the lock");
  } else if (!view.natural) missing.push("no image");
  void request;
  const spans = await page.evaluate(() => window.spans.spans);
  const gated = marks.enter !== undefined && marks.image !== undefined ? marks.image - marks.enter : null;
  return { label, gated, complete: missing.length === 0, missing, enterAfterLoad: null, spans, wire };
}

async function profile(page: Page): Promise<void> {
  const use = test.info().project.use;
  const seen = await page.evaluate(() => ({ width: innerWidth, dpr: devicePixelRatio, touch: "ontouchstart" in window }));
  expect(seen.width).toBe(use.viewport!.width);
  expect(seen.dpr).toBe(use.deviceScaleFactor ?? 1);
  expect(seen.touch).toBe(Boolean(use.hasTouch));
}

async function cold(browserType: BrowserType, request: APIRequestContext, mock: Mock, t: Trace, { throttle = false, pace = { mbps: 10, rtt: 40 }, warmUp = false, label = "cold" } = {}): Promise<Sample> {
  await request.get(`/__pace?mbps=${pace.mbps}&rtt=${pace.rtt}`);
  const { context, page } = await fresh(browserType, mock, throttle);
  try {
    await fixNow(page, t.now);
    await request.get("/__pace/reset");
    const strict = armed(mock, t, pace);
    await page.goto("/", { waitUntil: "commit" });
    await profile(page);
    if (warmUp) {
      await expect.poll(async () => ((await (await request.get("/__pace/wire?peek=1")).json()) as Wire)[ASSETS.wasm.url]?.done, { timeout: 120_000 }).toBe(true);
      await page.waitForTimeout(500);
    }
    const enterAfterLoad = await submit(page, linkOf(t));
    const atEnter: Wire = await (await request.get("/__pace/wire?peek=1")).json();
    await settled(page);
    const wire: Wire = await (await request.get("/__pace/wire")).json();
    const width = test.info().project.use.viewport!.width < 900 ? 390 : 1011;
    const sample = await judge(page, request, mock, strict, t, width, label, wire);
    const module = wire[ASSETS.wasm.url];
    if (!module?.done || module.bytes !== recordedBytes(ASSETS.wasm.url)) sample.missing.push(`module transfer ${JSON.stringify(module)}`);
    if (!warmUp && atEnter[ASSETS.wasm.url]?.done) sample.missing.push("the module transfer ended before Enter");
    if (!warmUp && enterAfterLoad > LOAD_TO_ENTER_MS) sample.missing.push(`Enter ${enterAfterLoad.toFixed(0)} ms after load`);
    sample.complete = sample.missing.length === 0;
    return { ...sample, enterAfterLoad };
  } finally {
    await context.close();
  }
}

function gate(data: Results, name: string, samples: Sample[], limit?: number): void {
  data.samples.push(...samples);
  data.gates[name] = { median: median(samples.map((s) => s.gated ?? Number.POSITIVE_INFINITY)), complete: samples.filter((s) => s.complete).length, ...(limit ? { limit } : {}) };
  save(data);
  console.log(name, JSON.stringify(data.gates[name]), samples.map((s) => `${s.gated?.toFixed(0)}${s.complete ? "" : ` incomplete: ${s.missing.join(", ")}`}`).join(" | "));
}

test.describe("mobile", () => {
  test.beforeEach(() => test.skip(!test.info().project.name.endsWith("-mobile"), "mobile profiles only"));

  test("cold: Enter right after load, issue-comment", async ({ browserType, request, mock }) => {
    const data = results();
    const samples: Sample[] = [];
    for (let i = 0; i < RUNS; i += 1) samples.push(await cold(browserType, request, mock, COMMENT, { label: "cold" }));
    gate(data, "cold", samples, COLD_MS);
    expect(samples.filter((s) => s.complete)).toHaveLength(RUNS);
    expect(data.gates.cold!.median).toBeLessThanOrEqual(COLD_MS);
  });

  test("cold with page CDP 4x: main thread 4x, worker unthrottled", async ({ browserType, request, mock }) => {
    test.skip(test.info().project.name !== "chromium-mobile", "CDP throttling exists in Chromium only");
    const data = results();
    const samples: Sample[] = [];
    for (let i = 0; i < RUNS; i += 1) samples.push(await cold(browserType, request, mock, COMMENT, { throttle: true, label: "cold-4x" }));
    gate(data, "cold-4x", samples, COLD_MS);
    expect(samples.filter((s) => s.complete)).toHaveLength(RUNS);
    expect(data.gates["cold-4x"]!.median).toBeLessThanOrEqual(COLD_MS);
  });

  test("recorded: Enter after warm-up, the slow link, the emoji and whole-review chips", async ({ browserType, request, mock }) => {
    const data = results();
    const warm: Sample[] = [];
    for (let i = 0; i < RUNS; i += 1) warm.push(await cold(browserType, request, mock, COMMENT, { warmUp: true, label: "warm-up" }));
    gate(data, "warm-up", warm);
    gate(data, "slow", [await cold(browserType, request, mock, COMMENT, { pace: { mbps: 1.6, rtt: 150 }, label: "slow" })]);
    gate(data, "emoji", [await cold(browserType, request, mock, trace("issue-comment-emoji"), { label: "emoji" })]);
    gate(data, "review", [await cold(browserType, request, mock, trace("review-6151527002"), { label: "review" })]);
  });

  test("oversized: a new submit and the driver bound both end the answer, and the next submit renders", async ({ browserType, request, mock }) => {
    const data = results();
    const samples: Sample[] = [];
    const throttles = test.info().project.name === "chromium-mobile" ? [false, true] : [false];
    for (const throttle of throttles) {
      for (const kind of ["a", "a", "a", "b", "b", "b"] as const) {
        await request.get("/__pace?mbps=10&rtt=40");
        const { context, page } = await fresh(browserType, mock, throttle);
        try {
          await fixNow(page, COMMENT.now);
          await page.goto("/", { waitUntil: "load" });
          await profile(page);
          const answer = { wrote: 0, closed: false };
          mock.handle((_request, response) => {
            response.on("close", () => (answer.closed = true));
            const write = response.write.bind(response) as (chunk: Buffer, ...rest: unknown[]) => boolean;
            response.write = ((chunk: Buffer, ...rest: unknown[]) => {
              answer.wrote += chunk.length;
              return write(chunk, ...rest);
            }) as typeof response.write;
            stream(response, 256 * MiB, 10e6);
          });
          await submit(page, linkOf(COMMENT));
          await expect.poll(() => answer.wrote, { timeout: 60_000 }).toBeGreaterThan(0);
          const evidence: string[] = [];
          if (kind === "a") {
            await page.waitForTimeout(3_000);
            if (answer.closed) evidence.push("the answer closed before the new submit");
          } else {
            const copy = await page.getByRole("alert").textContent({ timeout: 30_000 });
            if (!copy?.includes(ERROR_COPY["fetch-timeout"]!) && !copy?.includes(ERROR_COPY["response-too-large"]!)) evidence.push(`bound copy: ${copy}`);
            if (!answer.closed) evidence.push("the answer stayed open after the bound");
            if (answer.wrote > 16 * MiB + 16_384) evidence.push(`${answer.wrote} bytes written`);
          }
          await request.get("/__pace/reset");
          const strict = armed(mock, COMMENT, { mbps: 10, rtt: 40 });
          await page.evaluate(() => performance.clearMarks());
          await submit(page, linkOf(COMMENT));
          await settled(page);
          const memory = await page.evaluate(() => (performance as Performance & { memory?: { usedJSHeapSize: number } }).memory?.usedJSHeapSize);
          if (kind === "a") await expect.poll(() => answer.closed, { timeout: 10_000 }).toBe(true).catch(() => evidence.push("the superseded answer stayed open"));
          const wire: Wire = await (await request.get("/__pace/wire")).json();
          const sample = await judge(page, request, mock, strict, COMMENT, 390, `oversized-${kind}${throttle ? "-4x" : ""}`, wire);
          if (sample.gated === null || sample.gated > RECOVERY_MS) evidence.push(`recovery ${sample.gated?.toFixed(0)} ms, over ${RECOVERY_MS} ms`);
          sample.missing.push(...evidence);
          sample.complete = sample.missing.length === 0;
          samples.push({ ...sample, ...(memory ? { memory } : {}) });
        } finally {
          await context.close();
        }
      }
    }
    gate(data, "oversized", samples);
    expect(samples.filter((s) => s.complete)).toHaveLength(samples.length);
  });
});

test.describe("desktop", () => {
  test.beforeEach(() => test.skip(!test.info().project.name.endsWith("-desktop"), "desktop profiles only"));

  test("warm: the second Enter loads no module or worker", async ({ browserType, request, mock }) => {
    const data = results();
    const samples: Sample[] = [];
    for (let i = 0; i < RUNS; i += 1) {
      await request.get("/__pace?mbps=10&rtt=40");
      const { context, page } = await fresh(browserType, mock, false);
      try {
        await fixNow(page, COMMENT.now);
        await request.get("/__pace/reset");
        let strict = armed(mock, COMMENT, { mbps: 10, rtt: 40 });
        await page.goto("/", { waitUntil: "commit" });
        await profile(page);
        await submit(page, linkOf(COMMENT));
        await settled(page);
        const first = await judge(page, request, mock, strict, COMMENT, 1011, "warm-first", {});
        await page.evaluate(() => performance.clearMarks());
        strict = armed(mock, COMMENT, { mbps: 10, rtt: 40 });
        await request.get("/__pace/reset");
        await submit(page, linkOf(COMMENT));
        await settled(page);
        const wire: Wire = await (await request.get("/__pace/wire")).json();
        const second = await judge(page, request, mock, strict, COMMENT, 1011, "warm", wire);
        if (!first.complete) second.missing.push(`first Enter: ${first.missing.join(", ")}`);
        if (wire[ASSETS.wasm.url] || wire[ASSETS.worker]) second.missing.push("the second Enter requested the module or the worker");
        second.complete = second.missing.length === 0;
        samples.push(second);
      } finally {
        await context.close();
      }
    }
    gate(data, "warm", samples, WARM_MS);
    expect(samples.filter((s) => s.complete)).toHaveLength(RUNS);
    expect(data.gates.warm!.median).toBeLessThanOrEqual(WARM_MS);
  });
});
