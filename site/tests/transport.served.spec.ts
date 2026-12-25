import type { Page } from "@playwright/test";
import type { ServerResponse } from "node:http";
import type { Need } from "../src/lib/sosie/driver.ts";
import { EXPOSE, expect, sequence, test } from "./mock.ts";
import type { Direct, Feed, Ran, Run } from "./replay/worker.ts";
import { siteHeaders } from "./headers.ts";
import { trace } from "./traces.ts";

const NOW = 1_800_000_000_000;
const SECOND = NOW / 1000;
const MiB = 1 << 20;
const API = "https://api.github.com";
const AVATARS = "https://avatars.githubusercontent.com";

async function open(page: Page, origin = ""): Promise<void> {
  await page.goto(`${origin}/replay-test/`);
  expect(await page.evaluate(() => window.sosie.ready)).toMatchObject({ ready: true });
}

const run = (page: Page, message: Run) => page.evaluate((message) => window.sosie.run(message), message);
const ran = async (page: Page, message: Run) => (await run(page, message)) as Ran;
const calls = (page: Page, count: number) => ran(page, { kind: "calls", count, nowMs: NOW });
const stub = (page: Page, needs: Need[]) => ran(page, { kind: "stub", needs });
const code = (r: Ran) => ("error" in r.result ? r.result.error.code : "done");


test.describe("worker scripts", () => {
  test("both worker scripts carry the production CSP", async ({ page, mock }) => {
    const scripts = ["/replay-test/link-worker.js", "/replay-test/test-worker.js"];
    const responses = scripts.map((path) => page.waitForResponse((r) => new URL(r.url()).pathname === path));
    await open(page);
    await page.evaluate(() => window.sosie.link("https://github.com/o/r/issues/1", 0, true));
    for (const response of await Promise.all(responses)) {
      expect((await response.allHeaders())["content-security-policy"]).toBe(siteHeaders()["content-security-policy"]);
    }
    expect(mock.mismatches).toHaveLength(1);
  });
});

test.describe("classification", () => {
  test.beforeEach(async ({ page }) => open(page));

  const answer = (status: number, body: string, rate: { remaining?: string; reset?: string; retry?: string } = {}): Feed => ({
    status,
    body,
    rateRemaining: rate.remaining ?? null,
    rateReset: rate.reset ?? null,
    retryAfter: rate.retry ?? null,
  });
  const PRIMARY = '{"message":"API rate limit exceeded for 203.0.113.7."}';
  const SECONDARY = '{"message":"You have exceeded a secondary rate limit. Please wait a few minutes before you try again."}';
  const fields = (waitSeconds?: number, remaining?: number) => ({
    waitSeconds,
    remaining,
    reset: waitSeconds === undefined ? undefined : SECOND + waitSeconds,
  });
  const CASES: Array<[string, Feed, string, ReturnType<typeof fields>]> = [
    ["403 with no calls left and a reset 120 s ahead", answer(403, PRIMARY, { remaining: "0", reset: String(SECOND + 120) }), "rate-limited", fields(120, 0)],
    ["403 with no calls left and an unreadable reset", answer(403, PRIMARY, { remaining: "0", reset: "soon" }), "rate-limited", fields(3600, 0)],
    ["429 with Retry-After 30", answer(429, "{}", { retry: "30" }), "rate-limited-secondary", fields(30)],
    ["403 with Retry-After 30 and no calls left", answer(403, PRIMARY, { remaining: "0", retry: "30" }), "rate-limited-secondary", fields(30)],
    ["403 with a secondary limit message", answer(403, SECONDARY), "rate-limited-secondary", fields(60)],
    ["429 with no headers", answer(429, "{}"), "rate-limited-secondary", fields(60)],
    ["429 with 5 calls left", answer(429, "{}", { remaining: "5" }), "rate-limited-secondary", fields(60)],
    ["429 with an empty body", answer(429, ""), "rate-limited-secondary", fields(60)],
    ["403 for a permission", answer(403, '{"message":"Resource not accessible by integration"}'), "forbidden", fields()],
    ["404", answer(404, '{"message":"Not Found"}'), "not-found-or-private", fields()],
  ];
  for (const [name, feed, want, numbers] of CASES) {
    test(`${name} throws a SosieError ${want}`, async ({ page }) => {
      const out = (await run(page, { kind: "direct", link: "https://github.com/o/r/issues/1", nowMs: NOW, feed: [feed] })) as Direct;
      expect(out.instance).toBe(true);
      expect(out.steps).toBe(2);
      const { code, waitSeconds, remaining, reset } = out.error!;
      expect({ code, waitSeconds, remaining, reset }).toEqual({ code: want, ...numbers });
    });
  }

  test("a link outside the grammar throws a SosieError url-unsupported", async ({ page }) => {
    const out = (await run(page, { kind: "direct", link: "https://example.com/a/b", nowMs: NOW, feed: [] })) as Direct;
    expect(out.instance).toBe(true);
    const { code, waitSeconds, remaining, reset } = out.error!;
    expect({ code, waitSeconds, remaining, reset }).toEqual({ code: "url-unsupported", waitSeconds: undefined, remaining: undefined, reset: undefined });
  });

  test("a transport failure throws a SosieError with its code", async ({ page }) => {
    const out = (await run(page, { kind: "direct", link: "https://github.com/o/r/issues/1", nowMs: NOW, feed: [{ code: "fetch-timeout", message: "slow" }] })) as Direct;
    expect(out.instance).toBe(true);
    expect(out.error!.code).toBe("fetch-timeout");
  });
});

test.describe("redirect guard", () => {
  const redirect = (location: string) => (_request: unknown, response: ServerResponse) => response.writeHead(302, { ...EXPOSE, location }).end();

  for (const host of [API, AVATARS]) {
    test(`a redirect from ${host} to an off-list host is blocked by the worker CSP`, async ({ page, mock }) => {
      await open(page);
      mock.handle((request, response) => redirect(`${mock.listener}/hit`)(request, response));
      const r = await stub(page, [{ method: "GET", url: `${host}/redirect`, accept: "*/*" }]);
      expect(r.fails.map((f) => f.code)).toEqual(["fetch-failed"]);
      expect(r.result.fetches).toBe(1);
      expect(r.result.answers).toBe(0);
      expect(mock.listenerHits).toEqual([]);
    });
  }

  test("under a CSP that allows the listener, the same redirect reaches it once and the driver refuses the answer", async ({ page, mock }) => {
    await open(page, mock.control);
    mock.handle((request, response) => redirect(`${mock.listener}/hit`)(request, response));
    const r = await stub(page, [{ method: "GET", url: `${API}/redirect`, accept: "*/*" }]);
    expect(mock.listenerHits).toEqual(["GET /hit"]);
    expect(r.fails.map((f) => f.code)).toEqual(["fetch-refused"]);
    expect(r.result.answers).toBe(0);
  });

  test("a redirect from the API host to the avatar host is followed", async ({ page, mock }) => {
    await open(page);
    mock.handle((request, response) => {
      if (request.url.startsWith(API)) redirect(`${AVATARS}/u/1?v=4`)(request, response);
      else response.writeHead(200, EXPOSE).end("avatar");
    });
    const r = await stub(page, [{ method: "GET", url: `${API}/redirect`, accept: "*/*" }]);
    expect(r.fails).toEqual([]);
    expect(r.result.answers).toBe(1);
    expect(mock.requests.map((q) => q.url)).toEqual([`${API}/redirect`, `${AVATARS}/u/1?v=4`]);
  });

  test("a redirect to another port of the API host is blocked before the proxy", async ({ page, mock }) => {
    await open(page);
    mock.handle((request, response) => redirect("https://api.github.com:8443/")(request, response));
    const r = await stub(page, [{ method: "GET", url: `${API}/redirect`, accept: "*/*" }]);
    expect(r.fails.map((f) => f.code)).toEqual(["fetch-failed"]);
    expect(mock.refused).toEqual([]);
  });

  for (const need of [
    { method: "GET", url: "https://example.org/", accept: "*/*" },
    { method: "POST", url: `${API}/repos`, accept: "application/vnd.github+json", body: "{}" },
  ]) {
    test(`the driver refuses ${need.method} ${need.url} before sending it`, async ({ page, mock }) => {
      await open(page);
      const r = await stub(page, [need]);
      expect(r.fails.map((f) => f.code)).toEqual(["fetch-refused"]);
      expect(r.result.fetches).toBe(0);
      expect(mock.requests).toEqual([]);
    });
  }
});

test.describe("caps and deadlines", () => {
  test.beforeEach(async ({ page }) => open(page));

  test("a Content-Length above the answer cap ends the link before the body", async ({ page, mock }) => {
    mock.handle((_request, response) => {
      response.writeHead(200, { ...EXPOSE, "content-length": String(17 * MiB) });
      response.write("x");
    });
    const r = await calls(page, 1);
    expect(code(r)).toBe("response-too-large");
    expect(r.result.read).toBe(0);
    expect(r.result.delivered).toBe(0);
  });

  test("a streamed answer one byte past the answer cap closes the open connection with nothing delivered", async ({ page, mock }) => {
    let closed = false;
    mock.handle((_request, response) => {
      response.on("close", () => (closed = true));
      response.writeHead(200, EXPOSE);
      response.write(Buffer.alloc(16 * MiB + 1, 0x20));
    });
    const r = await calls(page, 1);
    expect(code(r)).toBe("response-too-large");
    expect(r.result.read).toBe(16 * MiB + 1);
    expect(r.result.delivered).toBe(0);
    await expect.poll(() => closed).toBe(true);
  });

  test("a hanging answer ends with fetch-timeout after 10 s", async ({ page, mock }) => {
    test.setTimeout(60_000);
    mock.handle(() => {});
    const r = await calls(page, 1);
    expect(code(r)).toBe("fetch-timeout");
    expect(r.ms).toBeGreaterThanOrEqual(9_000);
    expect(r.ms).toBeLessThanOrEqual(11_000);
  });

  test("four answers of 9 s each end with fetch-timeout at the 30 s link deadline", async ({ page, mock }) => {
    test.setTimeout(90_000);
    mock.handle((_request, response) => setTimeout(() => response.writeHead(200, EXPOSE).end("{}"), 9_000));
    const r = await calls(page, 4);
    expect(code(r)).toBe("fetch-timeout");
    expect([r.result.fetches, r.result.answers]).toEqual([4, 3]);
    expect(r.ms).toBeGreaterThanOrEqual(29_000);
    expect(r.ms).toBeLessThanOrEqual(31_000);
  });

  test("the 31st request of a link ends it with budget-exceeded", async ({ page, mock }) => {
    mock.handle((_request, response) => response.writeHead(200, EXPOSE).end("{}"));
    const r = await calls(page, 31);
    expect(code(r)).toBe("budget-exceeded");
    expect([r.result.fetches, r.result.answers]).toEqual([30, 30]);
  });

  test("an answer that passes the 32 MiB link total ends the link with budget-exceeded", async ({ page, mock }) => {
    const t = trace("calls-30");
    const last = t.exchanges.at(-1)!;
    const exchanges = [...t.exchanges.slice(0, -1), { ...last, body: { filler: 1_118_481 + 3 } }];
    mock.handle(sequence(exchanges, { chunked: true }));
    const r = await calls(page, 30);
    expect(code(r)).toBe("budget-exceeded");
    expect([r.result.fetches, r.result.answers, r.result.delivered]).toEqual([30, 29, 29 * 1_118_481]);
  });

  test("a cancel during a fetch closes the connection, and five rapid submits leave one result", async ({ page, mock }) => {
    const t = trace("description");
    const link = "link" in t.input ? t.input.link : "";
    mock.handle(() => {});
    await page.evaluate((now) => (window.sosie.harness.now = now), t.now);
    await page.evaluate((link) => window.sosie.harness.start(link), link);
    await expect.poll(() => mock.requests.length).toBe(1);
    await page.evaluate(() => window.sosie.harness.jobs.cancel());
    await expect.poll(() => mock.closed).toEqual([t.exchanges[0]!.url]);
    expect(await page.evaluate(() => window.sosie.harness.result(0))).toEqual({ cancelled: true });

    const want = t.exchanges[0]!;
    mock.handle((request, response, mismatch) => {
      if (request.url !== want.url) return mismatch(request.url);
      response.writeHead(want.status, EXPOSE).end(want.body && "text" in want.body ? want.body.text : "");
    });
    const results = await page.evaluate(async (link) => {
      const h = window.sosie.harness;
      const started = [1, 2, 3, 4, 5].map(() => h.start(link));
      return Promise.all(started.map((i) => h.result(i)));
    }, link);
    expect(results.slice(0, 4)).toEqual([{ cancelled: true }, { cancelled: true }, { cancelled: true }, { cancelled: true }]);
    expect(results[4]).toHaveProperty("done", t.expected);
  });
});
