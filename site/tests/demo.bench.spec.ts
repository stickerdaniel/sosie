import type { APIRequestContext, Browser } from "@playwright/test";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { ASSETS } from "../src/lib/sosie/assets.gen.ts";
import type { Summary } from "./demo/page.ts";
import { expect, sequence, test, type Mock } from "./mock.ts";
import { brotli, RECORD, RECORDED, type Wire } from "./pace.ts";
import { trace, type Trace } from "./traces.ts";

const RUNS = 5;
const ACCEPT_MS = 3_500;
const STOP_MS = 4_500;
const PROGRESS_MS = 100;

type Run = { enterToProgress: number; enterToImage: number; outcome: Summary["kind"]; wasmBytes: number | undefined; wire: Wire };

const median = (values: number[]) => values.toSorted((a, b) => a - b)[values.length >> 1]!;
const linkOf = (t: Trace) => ("link" in t.input ? t.input.link : "");

async function once(browser: Browser, request: APIRequestContext, mock: Mock, t: Trace, pace: { mbps: number; rtt: number }): Promise<Run> {
  await request.get(`/__pace?mbps=${pace.mbps}&rtt=${pace.rtt}`);
  const context = await browser.newContext({ ignoreHTTPSErrors: true, baseURL: test.info().project.use.baseURL! });
  try {
    const page = await context.newPage();
    await page.goto("/demo-test/");
    await page.waitForFunction(() => "demoTest" in window);
    await request.get("/__pace/wire");
    const strict = sequence(t.exchanges);
    mock.handle((seen, response, mismatch) => setTimeout(() => strict(seen, response, mismatch), pace.rtt));
    await page.fill("#link", linkOf(t));
    await page.press("#link", "Enter");
    await page.waitForFunction(() => window.demoTest.bench.outcome !== undefined, undefined, { timeout: 120_000 });
    const bench = await page.evaluate(() => ({ ...window.demoTest.bench }));
    const wire: Wire = await (await request.get("/__pace/wire")).json();
    expect(bench.firstProgress, "a first progress timestamp").toBeGreaterThan(0);
    expect(bench.image, `an image, got ${JSON.stringify(bench.outcome)}`).toBeGreaterThan(0);
    return {
      enterToProgress: bench.firstProgress - bench.entered,
      enterToImage: bench.image - bench.entered,
      outcome: bench.outcome!.kind,
      wasmBytes: bench.outcome!.wasmBytes,
      wire: Object.fromEntries(Object.entries(wire).filter(([path]) => path.startsWith("/demo/"))),
    };
  } finally {
    await context.close();
  }
}

test("Enter to image for a comment without packs stays within the budget", async ({ browser, request, mock, browserName }) => {
  test.setTimeout(600_000);
  const record = JSON.parse(readFileSync(RECORD, "utf8"));
  const comment = trace("issue-comment");
  const runs: Run[] = [];
  for (let i = 0; i < RUNS; i += 1) runs.push(await once(browser, request, mock, comment, { mbps: 10, rtt: 40 }));
  const slow = await once(browser, request, mock, comment, { mbps: 1.6, rtt: 150 });
  const emoji = await once(browser, request, mock, trace("issue-comment-emoji"), { mbps: 10, rtt: 40 });
  const module = readFileSync(join(".pages", ASSETS.wasm.url));
  const summary = {
    engine: browserName,
    record,
    runs,
    median: { enterToImage: median(runs.map((r) => r.enterToImage)), enterToProgress: median(runs.map((r) => r.enterToProgress)) },
    slow,
    emoji,
    module: { raw: module.length, brotli11: brotli(module, 11).length, brotli2: brotli(module, 2).length },
  };
  mkdirSync(RECORDED, { recursive: true });
  writeFileSync(join(RECORDED, `results-${browserName}.json`), `${JSON.stringify(summary, null, 2)}\n`);
  console.log(JSON.stringify(summary));
  test.info().annotations.push({ type: "bench", description: JSON.stringify(summary.median) });
  expect(runs).toHaveLength(RUNS);
  expect(summary.median.enterToImage, `stop above ${STOP_MS} ms`).toBeLessThanOrEqual(STOP_MS);
  expect(summary.median.enterToImage).toBeLessThanOrEqual(ACCEPT_MS);
  expect(summary.median.enterToProgress).toBeLessThanOrEqual(PROGRESS_MS);
});
