import type { Page } from "@playwright/test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import type { PackFile } from "../src/lib/sosie/assets.ts";
import { ASSETS } from "../src/lib/sosie/assets.gen.ts";
import { fallbackCopy } from "../src/lib/demo/on/copy.ts";
import type { Progress, View } from "../src/lib/sosie/job.ts";
import type { Setup, Summary } from "./demo/page.ts";
import { expect, HELD, sequence, test, type Exchange, type Mock } from "./mock.ts";
import { busiestLeaf, mainThreadMs } from "./processes.ts";
import { trace, TRACES, type Trace } from "./traces.ts";

const LOCK: Record<string, string> = JSON.parse(readFileSync(join(TRACES, "renders.lock.json"), "utf8"));
const EMOJI_TEXT = readFileSync(join(TRACES, "issue-comment-emoji.text.txt"), "utf8");
const EMOJI_BYTES = JSON.parse(readFileSync("../assets/fonts.lock.json", "utf8")).fonts.find((f: { file: string }) => f.file === "NotoColorEmoji.ttf").bytes as number;
const EMOJI: PackFile = "NotoColorEmoji.ttf";
const THAI_LAO: { resolved: unknown; width: number; packs: PackFile[]; png: Record<View["theme"], string> } = JSON.parse(readFileSync("../crates/sosie-web/tests/thai-lao.json", "utf8"));
const LIGHT: View = { theme: "light", width: 390 };
const T0 = 1_800_000_000_000;
const S0 = T0 / 1000;
const GITHUB = new Set(["https://api.github.com", "https://avatars.githubusercontent.com"]);

const linkOf = (t: Trace) => ("link" in t.input ? t.input.link : "");
const rowOf = (name: string) => {
  const [, trace, width, theme] = name.match(/^(.+)-(\d+)-(light|dark)\.png$/)!;
  return { name, trace: trace!, view: { theme: theme as View["theme"], width: Number(width) } };
};
const ROWS = Object.keys(LOCK).map(rowOf);
const lockOf = (t: Trace, view: View) => LOCK[`${t.name}-${view.width}-${view.theme}.png`];

const requested: string[] = [];
const authorized: string[] = [];

test.beforeEach(async ({ page }) => {
  requested.length = 0;
  authorized.length = 0;
  page.context().on("request", (request) => {
    requested.push(request.url());
    if ("authorization" in request.headers()) authorized.push(request.url());
  });
});

test.afterEach(async ({ mock }) => {
  const origins = new Set([...requested].map((url) => new URL(url).origin));
  const foreign = [...origins].filter((origin) => !GITHUB.has(origin) && !/^http:\/\/127\.0\.0\.1:\d+$/.test(origin) && origin !== "null");
  expect(foreign, "requests to hosts outside the two GitHub hosts and the test origins").toEqual([]);
  expect(requested.filter((url) => url.startsWith("http") && new URL(url).pathname.startsWith("/auth/")), "sign-in requests").toEqual([]);
  expect(mock.demoHits.filter((path) => path.startsWith("/auth/")), "sign-in requests at the demo server").toEqual([]);
  expect(mock.requests.filter((r) => "authorization" in r.headers).map((r) => r.url), "GitHub requests with Authorization").toEqual([]);
  expect(authorized, "browser requests with Authorization").toEqual([]);
});

async function open(page: Page, setup: Setup, origin = ""): Promise<void> {
  await page.goto(`${origin}/demo-test/`);
  await page.waitForFunction(() => "demoTest" in window);
  await page.evaluate((setup) => window.demoTest.open(setup), setup);
}

const start = (page: Page, link: string, view: View = LIGHT) => page.evaluate(([link, view]) => window.demoTest.start(link, view), [link, view] as const);
const redraw = (page: Page, view: View) => page.evaluate((view) => window.demoTest.redraw(view), view);
const result = (page: Page, index: number): Promise<Summary> => page.evaluate((index) => window.demoTest.result(index), index);
const progress = (page: Page, index: number): Promise<Progress[]> => page.evaluate((index) => window.demoTest.progress(index), index);
const spawned = (page: Page) => page.evaluate(() => window.demoTest.spawned());
const at = (page: Page, now: number) => page.evaluate((now) => window.demoTest.at(now), now);
const submit = async (page: Page, t: Trace, view: View = LIGHT) => result(page, await start(page, linkOf(t), view));

function sent(mock: Mock): Array<Pick<Exchange, "method" | "url" | "accept" | "requestBody">> {
  return mock.requests.map((r) => ({ method: r.method as Exchange["method"], url: r.url, accept: r.headers.accept ?? "", requestBody: r.method === "POST" ? r.body : null }));
}

const recorded = (t: Trace) => t.exchanges.map(({ method, url, accept, requestBody }) => ({ method, url, accept, requestBody }));

function image(summary: Summary, t: Trace, view: View): void {
  expect(summary.kind, JSON.stringify(summary.error ?? summary.fallback ?? {})).toBe("image");
  expect(summary.sha256).toBe(lockOf(t, view));
  expect(summary.decoded).toEqual(summary.pixels);
  expect(summary.view).toEqual(view);
}

const stages = (list: Progress[]) => list.map((p) => p.stage).filter((stage, i, all) => stage !== all[i - 1]);

const errorOf = (summary: Summary) => {
  expect(summary.kind).toBe("error");
  const { code, waitSeconds, remaining, reset } = summary.error!;
  return JSON.parse(JSON.stringify({ code, waitSeconds, remaining, reset }));
};

test.describe("images", () => {
  for (const row of ROWS) {
    test(`${row.name} renders the lock's PNG from the recorded requests`, async ({ page, mock }) => {
      test.setTimeout(60_000);
      const t = trace(row.trace);
      await open(page, { now: t.now, frozen: true });
      mock.handle(sequence(t.exchanges));
      const shown = await submit(page, t, row.view);
      expect(mock.mismatches).toEqual([]);
      image(shown, t, row.view);
      expect(shown.resolved).toBe(t.expected);
      expect(shown.fetches).toBe(t.exchanges.length);
      expect(sent(mock)).toEqual(recorded(t));
    });
  }

  test("the emoji comment reports every stage, loads the emoji pack once and renders its lock row", async ({ page, mock, browserName }) => {
    test.setTimeout(60_000);
    const t = trace("issue-comment-emoji");
    await open(page, { now: t.now, frozen: true });
    mock.handle(sequence(t.exchanges));
    const index = await start(page, linkOf(t));
    const shown = await result(page, index);
    image(shown, t, LIGHT);
    const seen = await progress(page, index);
    expect(stages(seen)).toEqual(["start", "module", "resolve", "text", "pack", "render"]);
    expect(seen.filter((p) => p.stage === "resolve").map((p) => p.stage === "resolve" && p.fetches)).toEqual(t.exchanges.map((_, i) => i + 1));
    expect(seen.find((p) => p.stage === "text")).toEqual({ stage: "text", text: EMOJI_TEXT, pending: [EMOJI] });
    const packs = seen.flatMap((p) => (p.stage === "pack" ? [p] : []));
    expect(packs.every((p, i) => p.file === EMOJI && p.total === EMOJI_BYTES && (i === 0 || p.loaded > packs[i - 1]!.loaded))).toBe(true);
    expect(packs.at(-1)!.loaded).toBe(EMOJI_BYTES);
    expect(seen.at(-1)).toEqual({ stage: "render", view: LIGHT, at: expect.any(Number) });
    test.info().annotations.push({ type: "wasmBytes", description: `${browserName}: ${shown.wasmBytes}` });
    expect(shown.wasmBytes).toBeGreaterThan(0);
  });

  test("Thai and Lao text loads both word lists and fonts and draws the native binary's lines", async ({ page }) => {
    test.setTimeout(60_000);
    await open(page, { now: T0, frozen: true });
    const resolved = JSON.stringify(THAI_LAO.resolved);
    for (const theme of ["light", "dark"] as const) {
      const drawn = await page.evaluate(([resolved, view]) => window.demoTest.seams.drawResolved(resolved, view), [resolved, { theme, width: THAI_LAO.width }] as const);
      expect(drawn).toEqual({ kind: "image", sha256: THAI_LAO.png[theme], fetched: THAI_LAO.packs.map((file) => ASSETS.packs[file].url) });
    }
  });

  test("a Thai word list that fails to load shows the text with a word list notice", async ({ page }) => {
    await open(page, { now: T0, frozen: true });
    const resolved = JSON.stringify(THAI_LAO.resolved);
    const drawn = await page.evaluate(([resolved, view]) => window.demoTest.seams.drawResolved(resolved, view, "thaidict.dict"), [resolved, { theme: "light", width: THAI_LAO.width }] as const);
    expect(drawn.fetched).toEqual([ASSETS.packs["thaidict.dict"].url]);
    expect(fallbackCopy(drawn.fallback!)).toBe("The word list for these characters could not be loaded, so the comment shows as text.");
  });

  test("the real clock reports the network time of the link in resolve.ms", async ({ page, mock }) => {
    const t = trace("issue-comment");
    await open(page, { now: t.now, frozen: false });
    const strict = sequence(t.exchanges);
    mock.handle((request, response, mismatch) => setTimeout(() => strict(request, response, mismatch), 50));
    const shown = await submit(page, t);
    expect(shown.kind).toBe("image");
    const ms: number = JSON.parse(shown.resolved!).resolve.ms;
    test.info().annotations.push({ type: "resolve.ms", description: `${ms} ms for ${t.exchanges.length} calls` });
    expect(ms).toBeGreaterThanOrEqual(150);
  });

  for (const name of ["review-6151527002", "issue-comment-emoji"]) {
    test(`the main thread works for 50 ms or less from the render start of ${name} to its image`, async ({ browser, browserServer, mock }) => {
      test.skip(process.platform !== "linux", "only Linux lists the CPU time of each thread under /proc");
      test.setTimeout(90_000);
      const t = trace(name);
      const visit = async () => {
        const page = await browser.newPage();
        await open(page, { now: t.now, frozen: true, holds: "render" });
        const busy = await busiestLeaf(browserServer.process().pid!, async () => {
          await page.evaluate(() => {
            let sum = 1;
            for (let step = 0; step < 100_000_000; step += 1) sum = (Math.imul(sum, 48_271) + step) | 0;
            return sum;
          });
        });
        expect(busy.ms, "CPU time of the main thread for 100 million steps in the page").toBeGreaterThan(30);

        mock.handle(sequence(t.exchanges));
        await page.evaluate(() => window.demoTest.hold(true));
        const index = await start(page, linkOf(t));
        await expect.poll(() => page.evaluate(() => window.demoTest.held()), { timeout: 30_000 }).toBeGreaterThan(0);
        const before = mainThreadMs(busy.pid);
        const kind = await page.evaluate((index) => {
          window.demoTest.hold(false);
          window.demoTest.release();
          return window.demoTest.kind(index);
        }, index);
        const worked = mainThreadMs(busy.pid) - before;
        await page.close();
        expect(kind).toBe("image");
        expect(worked).toBeGreaterThan(0);
        return worked;
      };
      const visits = [await visit(), await visit(), await visit()];
      test.info().annotations.push({ type: "main thread", description: visits.map((ms) => `${ms.toFixed(1)} ms`).join(", ") });
      expect(Math.min(...visits), "CPU time of the main thread in the visit with the least load beside it").toBeLessThanOrEqual(50);
    });
  }
});

test.describe("redraw", () => {
  test("Wide also loads the face for the punctuation next to the Narrow picture", async ({ page }) => {
    await open(page, { now: T0, frozen: true });
    const resolved = JSON.stringify({
      kind: "markdown",
      body: { origin: "markdown-endpoint", html: '<p><picture><img src="a.png" width="1600" style="aspect-ratio: 1 / 18" alt="हिंदी"></picture>।</p>' },
      media: { "a.png": { state: "loaded", bytes: readFileSync("../assets/chromium/broken-image.png").toString("base64") } },
    });
    const drawn = await page.evaluate((input) => window.demoTest.seams.drawResolved(input, { theme: "dark", width: 1011 }), resolved);
    expect(drawn.kind).toBe("image");
    expect(drawn.fetched).toEqual([ASSETS.packs["NotoSansBengali-Regular.ttf"].url, ASSETS.packs["NotoSansDevanagari-Regular.ttf"].url]);
  });

  test("a redraw renders the kept JSON again without a GitHub, module or pack request", async ({ page, mock }) => {
    const t = trace("issue-comment");
    await open(page, { now: t.now, frozen: true });
    mock.handle(sequence(t.exchanges));
    image(await submit(page, t), t, LIGHT);
    const demo = () => requested.filter((url) => new URL(url).pathname.startsWith("/demo/"));
    await expect.poll(demo, "the worker, the module and both italic fonts").toHaveLength(4);
    const before = mock.requests.length;
    const wide: View = { theme: "dark", width: 1011 };
    image(await result(page, await redraw(page, wide)), t, wide);
    expect(mock.requests).toHaveLength(before);
    expect(demo()).toHaveLength(4);
  });

  test("of two redraws sent together, the first settles superseded and the second shows its view", async ({ page, mock }) => {
    const t = trace("issue-comment");
    await open(page, { now: t.now, frozen: true });
    mock.handle(sequence(t.exchanges));
    image(await submit(page, t), t, LIGHT);
    const dark: View = { theme: "dark", width: 390 };
    const [first, second] = await page.evaluate(
      ([a, b]) => [window.demoTest.redraw(a), window.demoTest.redraw(b)],
      [{ theme: "light", width: 1011 }, dark] as const,
    );
    expect((await result(page, first!)).kind).toBe("superseded");
    image(await result(page, second!), t, dark);
  });
});

test.describe("pack faults", () => {
  const t = trace("issue-comment-emoji");
  const CASES: Array<[string, `/demo/${string}`, string, string]> = [
    ["a 404", "/demo/faults/missing.ttf", "pack-failed", "pack-http-404"],
    ["one flipped byte at the same length", "/demo/faults/flipped.ttf", "pack-invalid", "pack-mismatch"],
    ["64 bytes too many", "/demo/faults/long.ttf", "pack-invalid", "pack-mismatch"],
    ["the first half of the file", "/demo/faults/short.ttf", "pack-invalid", "pack-mismatch"],
    ["the Arabic font at the emoji URL", "/demo/faults/wrong.ttf", "pack-invalid", "pack-mismatch"],
  ];
  for (const [name, url, reason, code] of CASES) {
    test(`${name} ends with the text and ${code}`, async ({ page, mock }) => {
      await open(page, { now: t.now, frozen: true, packs: { [EMOJI]: url } });
      mock.handle(sequence(t.exchanges));
      const shown = await submit(page, t);
      expect(shown).toMatchObject({ kind: "text", fallback: { text: EMOJI_TEXT, file: EMOJI, reason, code } });
      expect(shown.sha256).toBeUndefined();
      expect(sent(mock)).toEqual(recorded(t));
    });
  }

  test("a stop during the digest ends with pack-stopped and registers nothing", async ({ page }) => {
    await open(page, {});
    const outcome = await page.evaluate(() => window.demoTest.seams.stopDuringDigest());
    expect(outcome).toEqual({ outcome: { ok: false, file: EMOJI, reason: "pack-stopped", code: "pack-stopped" }, registered: 0 });
  });

  test("a stop during the digest of the first draw renders nothing and returns the text once", async ({ page }) => {
    await open(page, {});
    const { drawn, renders, registered } = await page.evaluate(() => window.demoTest.seams.stopDuringDigestDrawn());
    expect(drawn).toEqual({ kind: "text", fallback: { text: "plain text", file: EMOJI, reason: "pack-stopped", code: "pack-stopped" } });
    expect({ renders, registered }).toEqual({ renders: 0, registered: 0 });
  });

  test("a stop between two packs starts no second fetch", async ({ page }) => {
    await open(page, {});
    const { outcome, fetched } = await page.evaluate(() => window.demoTest.seams.stopBetweenPacks());
    expect(outcome).toEqual({ ok: false, file: "NotoSansHebrew-Regular.ttf", reason: "pack-stopped", code: "pack-stopped" });
    expect(fetched.map((url) => url.split("/").at(-1)!.split(".")[0])).toEqual(["NotoSansArabic-Regular"]);
  });
});

test.describe("held pack", () => {
  const t = trace("issue-comment-emoji");

  async function held(page: Page, mock: Mock): Promise<number> {
    await open(page, { now: t.now, frozen: true, packs: { [EMOJI]: HELD.pack } }, mock.demo);
    const index = await start(page, linkOf(t));
    await expect.poll(async () => (await progress(page, index)).some((p) => p.stage === "pack"), { timeout: 30_000 }).toBe(true);
    return index;
  }

  test.beforeEach(({ mock }) => mock.handle(sequence(t.exchanges)));

  test("stopPacks ends the draw with pack-stopped and closes the held connection", async ({ page, mock }) => {
    const index = await held(page, mock);
    await page.evaluate(() => window.demoTest.stopPacks());
    expect(await result(page, index)).toMatchObject({ kind: "text", fallback: { text: EMOJI_TEXT, file: EMOJI, reason: "pack-stopped", code: "pack-stopped" } });
    await expect.poll(() => mock.heldClosed).toEqual([HELD.pack]);
  });

  test("a new submit cancels the held draw, and the second job's listener sees only its own messages", async ({ page, mock }) => {
    const comment = trace("issue-comment");
    mock.handle(sequence([...t.exchanges, ...comment.exchanges]));
    const first = await held(page, mock);
    const second = await start(page, linkOf(comment));
    expect((await result(page, first)).kind).toBe("cancelled");
    image(await result(page, second), comment, LIGHT);
    await expect.poll(() => mock.heldClosed).toEqual([HELD.pack]);
    const seen = await progress(page, second);
    expect(stages(seen)).toEqual(["start", "module", "resolve", "render"]);
    expect(seen.filter((p) => p.stage === "resolve")).toHaveLength(comment.exchanges.length);
  });

  test("64 bytes past the pack size on a held stream end with pack-mismatch and close the connection", async ({ page, mock }) => {
    await open(page, { now: t.now, frozen: true, packs: { [EMOJI]: HELD.long } }, mock.demo);
    const index = await start(page, linkOf(t));
    expect(await result(page, index)).toMatchObject({ kind: "text", fallback: { text: EMOJI_TEXT, file: EMOJI, reason: "pack-invalid", code: "pack-mismatch" } });
    await expect.poll(() => mock.heldClosed).toEqual([HELD.long]);
  });

  test("a redraw during the held pack returns not-ready and leaves the draw running", async ({ page, mock }) => {
    const index = await held(page, mock);
    expect((await result(page, await redraw(page, LIGHT))).kind).toBe("not-ready");
    expect(mock.heldClosed).toEqual([]);
    await page.evaluate(() => window.demoTest.stopPacks());
    expect((await result(page, index)).kind).toBe("text");
  });

  test("a cancel after the result and before the draw settles cancelled once, and a later redraw is not-ready", async ({ page, mock }) => {
    const index = await held(page, mock);
    await page.evaluate(() => window.demoTest.cancel());
    expect((await result(page, index)).kind).toBe("cancelled");
    expect((await result(page, await redraw(page, LIGHT))).kind).toBe("not-ready");
    await expect.poll(() => mock.heldClosed).toEqual([HELD.pack]);
  });
});

test.describe("italic fonts ahead", () => {
  const t = trace("issue-comment");
  const [ITALIC, BOLD_ITALIC] = ["NotoSans-Italic.ttf", "NotoSans-BoldItalic.ttf"] as const satisfies PackFile[];
  const urlOf = (file: PackFile) => ASSETS.packs[file].url;
  const emphasised = t.exchanges.map((e, i) => (i === 0 ? { ...e, body: { text: JSON.stringify({ ...JSON.parse((e.body as { text: string }).text), body_html: "<p>an <em>italic</em> word</p>" }) } } : e));
  const hits = (mock: Mock) => mock.demoHits.filter((path) => path === urlOf(ITALIC) || path === urlOf(BOLD_ITALIC)).toSorted();

  async function drawnFirst(page: Page, mock: Mock): Promise<void> {
    await open(page, { now: t.now, frozen: true }, mock.demo);
    const recorded = sequence([...t.exchanges, ...emphasised]);
    mock.handle((request, response, mismatch) => {
      if (recorded.next() < t.exchanges.length) expect(hits(mock), "italic fonts requested before the first picture").toEqual([]);
      recorded(request, response, mismatch);
    });
    image(await submit(page, t), t, LIGHT);
  }

  async function drawsItalic(page: Page, index: number): Promise<void> {
    const shown = await result(page, index);
    expect(shown.kind, JSON.stringify(shown)).toBe("image");
    const alone = await page.evaluate(([resolved, view]) => window.demoTest.seams.drawResolved(resolved, view), [shown.resolved!, LIGHT] as const);
    expect(alone).toMatchObject({ sha256: shown.sha256, fetched: [urlOf(ITALIC)] });
  }

  test("both load after the first picture, and an italic comment waits for that download", async ({ page, mock }) => {
    const italic = mock.hold(urlOf(ITALIC), { firstBytes: 4096 });
    await drawnFirst(page, mock);
    await italic.reached;
    const index = await start(page, linkOf(t));
    await expect.poll(async () => (await progress(page, index)).at(-1)).toMatchObject({ stage: "text", pending: [ITALIC] });
    italic.release();
    await result(page, index);
    await expect.poll(() => hits(mock)).toEqual([urlOf(ITALIC), urlOf(BOLD_ITALIC)].toSorted());
    await drawsItalic(page, index);
  });

  test("a stop ends the wait for a held download with the text", async ({ page, mock }) => {
    const italic = mock.hold(urlOf(ITALIC), { firstBytes: 4096 });
    await drawnFirst(page, mock);
    await italic.reached;
    const index = await start(page, linkOf(t));
    await expect.poll(async () => (await progress(page, index)).at(-1)?.stage).toBe("text");
    await page.evaluate(() => window.demoTest.stopPacks());
    expect(await result(page, index)).toMatchObject({ kind: "text", fallback: { file: ITALIC, reason: "pack-stopped" } });
  });

  test("an italic comment loads its font itself after the early download failed", async ({ page, mock }) => {
    mock.fail(urlOf(ITALIC));
    await drawnFirst(page, mock);
    await expect.poll(() => hits(mock)).toHaveLength(2);
    await drawsItalic(page, await start(page, linkOf(t)));
  });

  test("a browser that saves data loads only the font an italic comment needs", async ({ page, mock }) => {
    await page.addInitScript(() => Object.defineProperty(navigator, "connection", { value: { saveData: true } }));
    await drawnFirst(page, mock);
    const index = await start(page, linkOf(t));
    await result(page, index);
    expect(hits(mock)).toEqual([urlOf(ITALIC)]);
    await drawsItalic(page, index);
  });
});

test.describe("worker failures", () => {
  const t = trace("issue-comment");

  test("a missing worker script settles worker-failed through the error event, before the first-message bound", async ({ page, mock }) => {
    await open(page, { now: t.now, frozen: true, worker: "/demo/worker.missing.js", firstMessageMs: 30_000 });
    const began = Date.now();
    const shown = await submit(page, t);
    expect(shown.error?.code).toBe("worker-failed");
    expect(shown.error?.message).not.toContain("sent no message");
    expect(Date.now() - began).toBeLessThan(10_000);
    expect(mock.requests).toEqual([]);
  });

  for (const breaks of ["spawn", "post"] as const) {
    test(`a ${breaks === "spawn" ? "Worker constructor" : "postMessage"} that throws settles worker-failed, and a later redraw is not-ready`, async ({ page, mock }) => {
      await open(page, { now: t.now, frozen: true, breaks, firstMessageMs: 60_000 });
      const began = Date.now();
      const shown = await submit(page, t);
      expect(shown.kind).toBe("error");
      expect(shown.error?.code).toBe("worker-failed");
      expect(shown.error?.message).not.toContain("sent no message");
      expect(Date.now() - began).toBeLessThan(10_000);
      expect((await result(page, await redraw(page, LIGHT))).kind).toBe("not-ready");
      expect(mock.requests).toEqual([]);
    });
  }

  test("a worker that never posts settles worker-failed after the first-message bound", async ({ page, mock }) => {
    await open(page, { now: t.now, frozen: true, worker: "/demo/faults/silent.js", firstMessageMs: 1_000 });
    const began = Date.now();
    const shown = await submit(page, t);
    expect(shown.error?.code).toBe("worker-failed");
    expect(Date.now() - began).toBeGreaterThanOrEqual(1_000);
    expect(mock.requests).toEqual([]);
  });

  test("a module held after its first chunk ends with module-failed at the module bound", async ({ page, mock }) => {
    await open(page, { now: t.now, frozen: true, wasm: HELD.module, moduleMs: 1_000 }, mock.demo);
    const index = await start(page, linkOf(t));
    const shown = await result(page, index);
    expect(shown.error?.code).toBe("module-failed");
    expect(mock.demoHits).toContain(HELD.module);
    expect((await progress(page, index))[0]).toEqual({ stage: "start" });
    expect(mock.requests).toEqual([]);
    await expect.poll(() => mock.heldClosed).toEqual([HELD.module]);
  });

  test("a compile that finishes after the module bound changes nothing", async ({ page }) => {
    await open(page, {});
    const late = await page.evaluate(() => window.demoTest.seams.lateCompile());
    expect(late).toEqual({ error: "Error: /demo-test/index.html was not ready within 500 ms", compileStarted: true, initialized: false });
  });
});

test.describe("errors", () => {
  for (const name of ["reply", "review-26", "review-outgrows", "review-page-100", "review-remaining-2", "review-comment-remaining-3", "review-comment-reservation"]) {
    test(`${name} ends with its native error`, async ({ page, mock }) => {
      test.setTimeout(60_000);
      const t = trace(name);
      await open(page, { now: t.now, frozen: true });
      mock.handle(sequence(t.exchanges));
      const shown = await submit(page, t);
      expect(mock.mismatches).toEqual([]);
      expect(errorOf(shown)).toEqual(JSON.parse(t.expected));
      expect(sent(mock)).toEqual(recorded(t));
    });
  }

  const comment = trace("issue-comment");
  const now = comment.now / 1000;
  const first = (status: number, headers: Record<string, string>, body: string): Exchange => ({ ...comment.exchanges[0]!, status, headers, body: { text: body } });
  const PRIMARY = '{"message":"API rate limit exceeded"}';
  const SECONDARY = '{"message":"You have exceeded a secondary rate limit. Please wait a few minutes before you try again."}';
  const CASES: Array<[string, Exchange, object]> = [
    ["403 with Retry-After 30", first(403, { "Retry-After": "30", "X-RateLimit-Remaining": "0" }, PRIMARY), { code: "rate-limited-secondary", waitSeconds: 30, reset: now + 30 }],
    ["403 with no calls left", first(403, { "X-RateLimit-Remaining": "0", "X-RateLimit-Reset": String(now + 120) }, PRIMARY), { code: "rate-limited", waitSeconds: 120, remaining: 0, reset: now + 120 }],
    ["403 with the secondary message", first(403, {}, SECONDARY), { code: "rate-limited-secondary", waitSeconds: 60, reset: now + 60 }],
    ["429 without headers", first(429, {}, "{}"), { code: "rate-limited-secondary", waitSeconds: 60, reset: now + 60 }],
    ["another 403", first(403, {}, '{"message":"Resource not accessible by integration"}'), { code: "forbidden" }],
    ["404", first(404, {}, '{"message":"Not Found"}'), { code: "not-found-or-private" }],
  ];
  for (const [name, exchange, want] of CASES) {
    test(`${name} ends with ${(want as { code: string }).code}`, async ({ page, mock }) => {
      await open(page, { now: comment.now, frozen: true });
      mock.handle(sequence([exchange]));
      expect(errorOf(await submit(page, comment))).toEqual(want);
    });
  }

  test("an answer that never comes ends with fetch-timeout", async ({ page, mock }) => {
    test.setTimeout(60_000);
    await open(page, { now: comment.now, frozen: true });
    mock.handle(() => {});
    expect(errorOf(await submit(page, comment))).toEqual({ code: "fetch-timeout" });
  });
});

test.describe("rate limits", () => {
  const DESCRIPTION = trace("description");
  const COMMENT = trace("issue-comment");
  const REVIEW_COMMENT = trace("review-comment-cap");
  const REVIEW = trace("review-mixed");
  const REMAINING_3 = trace("review-comment-remaining-3");
  const REMAINING_2 = trace("review-remaining-2");

  async function limitBy(page: Page, mock: Mock, t: Trace): Promise<void> {
    mock.handle(sequence(t.exchanges));
    expect(errorOf(await submit(page, t))).toMatchObject({ code: "rate-limited", remaining: t === REMAINING_3 ? 3 : 2, reset: S0 + 3600 });
  }

  const refused = (summary: Summary, remaining: number) => {
    expect(errorOf(summary)).toEqual({ code: "rate-limited", waitSeconds: 3600, remaining, reset: S0 + 3600 });
    expect(summary.fetches).toBe(0);
  };

  test.beforeEach(async ({ page }) => open(page, { now: T0, holds: "budget" }));

  test("a full block refuses every link until its reset without a worker", async ({ page, mock }) => {
    mock.handle(sequence([{ ...DESCRIPTION.exchanges[0]!, status: 429, headers: { "Retry-After": "120" }, body: { text: "{}" } }]));
    expect(errorOf(await submit(page, DESCRIPTION))).toEqual({ code: "rate-limited-secondary", waitSeconds: 120, reset: S0 + 120 });
    const workers = await spawned(page);
    await at(page, T0 + 119_000);
    const blocked = await submit(page, DESCRIPTION);
    expect(errorOf(blocked)).toMatchObject({ code: "rate-limited-secondary", waitSeconds: 1, reset: S0 + 120 });
    expect(blocked.fetches).toBe(0);
    expect(await spawned(page)).toBe(workers);
    expect(mock.requests).toHaveLength(1);
    await at(page, T0 + 120_000);
    mock.handle(sequence(DESCRIPTION.exchanges));
    expect((await submit(page, DESCRIPTION)).kind).toBe("image");
    expect(mock.requests).toHaveLength(1 + DESCRIPTION.exchanges.length);
  });

  test("with 3 calls left, a description runs and a comment after it stops with 1 left", async ({ page, mock }) => {
    await limitBy(page, mock, REMAINING_3);
    mock.handle(sequence(DESCRIPTION.exchanges));
    expect((await submit(page, DESCRIPTION)).kind).toBe("image");
    const before = mock.requests.length;
    refused(await submit(page, COMMENT), 1);
    expect(mock.requests).toHaveLength(before);
  });

  for (const [name, t] of [
    ["a review comment", REVIEW_COMMENT],
    ["a whole review", REVIEW],
  ] as const) {
    test(`with 2 calls left, ${name} stops before its first request`, async ({ page, mock }) => {
      await limitBy(page, mock, REMAINING_2);
      const before = mock.requests.length;
      refused(await submit(page, t), 2);
      expect(mock.requests).toHaveLength(before);
    });
  }

  test("a submit during a held decision replaces the worker and debits only the new job", async ({ page, mock }) => {
    await limitBy(page, mock, REMAINING_3);
    await page.evaluate(() => window.demoTest.hold(true));
    const a = await start(page, linkOf(DESCRIPTION));
    await expect.poll(() => page.evaluate(() => window.demoTest.held())).toBe(1);
    const b = await start(page, linkOf(DESCRIPTION));
    await expect.poll(() => page.evaluate(() => window.demoTest.held())).toBe(2);
    expect((await progress(page, b))[0]).toEqual({ stage: "start" });
    mock.handle(sequence(DESCRIPTION.exchanges));
    await page.evaluate(() => {
      window.demoTest.hold(false);
      window.demoTest.release();
    });
    expect((await result(page, a)).kind).toBe("cancelled");
    expect((await result(page, b)).kind).toBe("image");
    const before = mock.requests.length;
    refused(await submit(page, DESCRIPTION), 1);
    expect(mock.requests).toHaveLength(before);
  });
});

test.describe("wire format of jobs without a draw", () => {
  const t = trace("issue-comment");
  const keys = (messages: object[]) => messages.map((m) => Object.keys(m).sort().join(","));

  test("a whole job posts one result and nothing else", async ({ page, mock }) => {
    await open(page, {});
    mock.handle(sequence(t.exchanges));
    const messages = await page.evaluate(([link, now]) => window.demoTest.legacy(link, now, false), [linkOf(t), t.now] as const);
    expect(keys(messages)).toEqual(["jobId,result"]);
  });

  test("a partial job posts its budget, then one result", async ({ page, mock }) => {
    await open(page, {});
    mock.handle(sequence(t.exchanges));
    const messages = await page.evaluate(([link, now]) => window.demoTest.legacy(link, now, true), [linkOf(t), t.now] as const);
    expect(keys(messages)).toEqual(["budget,jobId", "jobId,result"]);
  });
});
