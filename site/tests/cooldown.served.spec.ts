import type { Page } from "@playwright/test";
import { FIRST_MESSAGE_MS, type Submitted } from "../src/lib/sosie/cooldown.ts";
import type { Decision, Job } from "../src/lib/sosie/job.ts";
import { expect, sequence, test, type Exchange, type Handler, type Mock } from "./mock.ts";
import { trace, type Trace } from "./traces.ts";

const T0 = 1_800_000_000_000;
const S0 = T0 / 1000;

test.describe.configure({ timeout: 6 * FIRST_MESSAGE_MS });

const linkOf = (t: Trace) => ("link" in t.input ? t.input.link : "");
const DESCRIPTION = trace("description");
const COMMENT = trace("issue-comment");
const REVIEW_COMMENT = trace("review-comment-cap");
const REVIEW = trace("review-mixed");
const REMAINING_3 = trace("review-comment-remaining-3");
const REMAINING_2 = trace("review-remaining-2");

test.beforeEach(async ({ page }) => {
  await page.goto("/replay-test/");
  expect(await page.evaluate(() => window.sosie.ready)).toMatchObject({ ready: true });
  await at(page, T0);
});

const at = (page: Page, now: number) => page.evaluate((now) => (window.sosie.harness.now = now), now);
const start = (page: Page, t: Trace) => page.evaluate((link) => window.sosie.harness.start(link), linkOf(t));
const result = (page: Page, index: number) => page.evaluate((index) => window.sosie.harness.result(index), index);
const submit = async (page: Page, t: Trace) => result(page, await start(page, t));
const spawned = (page: Page) => page.evaluate(() => window.sosie.harness.spawned);
const state = (page: Page) => page.evaluate(() => window.sosie.harness.state());
const hold = (page: Page, on: boolean) => page.evaluate((on) => (window.sosie.harness.holding = on), on);
const held = (page: Page) => page.evaluate(() => window.sosie.harness.held.length);
const heard = (page: Page, count: number) => expect.poll(() => held(page), { timeout: FIRST_MESSAGE_MS }).toBe(count);
const release = (page: Page) => page.evaluate(() => window.sosie.harness.release());
const posted = (page: Page) => page.evaluate(() => window.sosie.harness.posted);

function error(r: Submitted) {
  if (!("error" in r)) throw new Error(`expected an error, got ${JSON.stringify(r)}`);
  const { code, waitSeconds, remaining, reset, sosieError } = r.error;
  return { code, waitSeconds, remaining, reset, sosieError, fetches: r.fetches };
}

const timeless = (json: string) => ({ ...JSON.parse(json), now: undefined });

function done(r: Submitted, t: Trace): void {
  expect("done" in r ? timeless(r.done) : r).toEqual(timeless(t.expected));
}

function answering(...traces: Trace[]): Handler {
  return sequence(traces.flatMap((t) => t.exchanges));
}

function limited(t: Trace, status: number, headers: Record<string, string>, body: string): Exchange {
  return { ...t.exchanges[0]!, status, headers, body: { text: body } };
}

async function limitBy(page: Page, mock: Mock, t: Trace): Promise<void> {
  mock.handle(answering(t));
  const r = await submit(page, t);
  expect(error(r)).toMatchObject({ code: "rate-limited", remaining: t === REMAINING_3 ? 3 : 2, reset: S0 + 3600 });
  expect(await state(page)).toEqual({ kind: "partial", remaining: t === REMAINING_3 ? 3 : 2, reset: S0 + 3600 });
}

const decisions = (list: Array<Job | Decision>) => list.filter((m): m is Decision => "decision" in m);

test("a full block refuses every link until reset, also after the worker is gone", async ({ page, mock }) => {
  mock.handle(sequence([limited(DESCRIPTION, 403, { "X-RateLimit-Remaining": "0", "X-RateLimit-Reset": String(S0 + 120) }, '{"message":"API rate limit exceeded"}')]));
  expect(error(await submit(page, DESCRIPTION))).toMatchObject({ code: "rate-limited", waitSeconds: 120, remaining: 0, reset: S0 + 120 });
  await page.evaluate(() => window.sosie.harness.jobs.cancel());
  const workers = await spawned(page);

  await at(page, T0 + 119_000);
  expect(error(await submit(page, DESCRIPTION))).toEqual({ code: "rate-limited", waitSeconds: 1, remaining: 0, reset: S0 + 120, sosieError: false, fetches: 0 });
  expect(await spawned(page)).toBe(workers);
  expect(mock.requests).toHaveLength(1);

  await at(page, T0 + 120_000);
  mock.handle(answering(DESCRIPTION));
  done(await submit(page, DESCRIPTION), DESCRIPTION);
  expect(await spawned(page)).toBe(workers + 1);
  expect(mock.requests).toHaveLength(2);
});

test("a secondary limit blocks every link for its wait", async ({ page, mock }) => {
  mock.handle(sequence([limited(DESCRIPTION, 429, { "Retry-After": "30" }, "{}")]));
  expect(error(await submit(page, DESCRIPTION))).toMatchObject({ code: "rate-limited-secondary", waitSeconds: 30, reset: S0 + 30 });
  const workers = await spawned(page);
  await at(page, T0 + 29_000);
  expect(error(await submit(page, DESCRIPTION))).toMatchObject({ code: "rate-limited-secondary", waitSeconds: 1, fetches: 0 });
  expect(await spawned(page)).toBe(workers);
  await at(page, T0 + 30_000);
  mock.handle(answering(DESCRIPTION));
  done(await submit(page, DESCRIPTION), DESCRIPTION);
});

for (const [name, t] of [
  ["a description", DESCRIPTION],
  ["an issue comment", COMMENT],
] as const) {
  test(`with 3 calls left, ${name} runs`, async ({ page, mock }) => {
    await limitBy(page, mock, REMAINING_3);
    mock.handle(answering(t));
    done(await submit(page, t), t);
  });
}

for (const [name, t] of [
  ["a review comment", REVIEW_COMMENT],
  ["a whole review", REVIEW],
] as const) {
  test(`with 3 calls left, ${name} is refused in the worker before its first request`, async ({ page, mock }) => {
    await limitBy(page, mock, REMAINING_3);
    const before = mock.requests.length;
    expect(error(await submit(page, t))).toEqual({ code: "rate-limited", waitSeconds: 3600, remaining: 3, reset: S0 + 3600, sosieError: true, fetches: 0 });
    expect(mock.requests).toHaveLength(before);
  });
}

test("with 2 calls left, a description runs", async ({ page, mock }) => {
  await limitBy(page, mock, REMAINING_2);
  mock.handle(answering(DESCRIPTION));
  done(await submit(page, DESCRIPTION), DESCRIPTION);
});

test("with 2 calls left, an issue comment is refused before its first request", async ({ page, mock }) => {
  await limitBy(page, mock, REMAINING_2);
  const before = mock.requests.length;
  expect(error(await submit(page, COMMENT))).toMatchObject({ code: "rate-limited", remaining: 2, sosieError: true, fetches: 0 });
  expect(mock.requests).toHaveLength(before);
});

test("an admitted link reserves its whole budget for the links after it", async ({ page, mock }) => {
  await limitBy(page, mock, REMAINING_3);
  mock.handle(answering(DESCRIPTION));
  done(await submit(page, DESCRIPTION), DESCRIPTION);
  expect(await state(page)).toEqual({ kind: "partial", remaining: 1, reset: S0 + 3600 });
  const before = mock.requests.length;
  for (const t of [DESCRIPTION, COMMENT]) {
    expect(error(await submit(page, t))).toMatchObject({ code: "rate-limited", remaining: 1, fetches: 0 });
  }
  expect(mock.requests).toHaveLength(before);
});

test("a reservation survives the termination of its worker", async ({ page, mock }) => {
  await limitBy(page, mock, REMAINING_3);
  mock.handle(() => {});
  await start(page, DESCRIPTION);
  await expect.poll(() => mock.requests.length, { timeout: FIRST_MESSAGE_MS }).toBe(2);
  expect(error(await submit(page, COMMENT))).toMatchObject({ code: "rate-limited", remaining: 1, fetches: 0 });
  expect(mock.requests).toHaveLength(2);
});

test("a held budget message from a replaced job is dropped without a debit or a reply", async ({ page, mock }) => {
  await limitBy(page, mock, REMAINING_2);
  const before = mock.requests.length;
  await hold(page, true);
  const a = await start(page, DESCRIPTION);
  await heard(page, 1);
  const b = await start(page, REVIEW);
  await heard(page, 2);
  await hold(page, false);
  await release(page);
  expect(await result(page, a)).toEqual({ cancelled: true });
  expect(error(await result(page, b))).toMatchObject({ code: "rate-limited", remaining: 2, fetches: 0 });
  const sent = await posted(page);
  const jobB = sent.filter((m): m is Job => "link" in m).at(-1)!.jobId;
  expect(decisions(sent).map((d) => [d.jobId, d.decision])).toEqual([[jobB, "stop"]]);
  expect(await state(page)).toMatchObject({ remaining: 2 });
  expect(mock.requests).toHaveLength(before);
});

test("of three rapid submits, only the last job's budget is decided", async ({ page, mock }) => {
  await limitBy(page, mock, REMAINING_3);
  const before = mock.requests.length;
  await hold(page, true);
  const jobs = [];
  for (const t of [COMMENT, COMMENT, DESCRIPTION]) {
    jobs.push(await start(page, t));
    await heard(page, jobs.length);
  }
  mock.handle(answering(DESCRIPTION));
  await hold(page, false);
  await release(page);
  done(await result(page, jobs[2]!), DESCRIPTION);
  const sent = await posted(page);
  const last = sent.filter((m): m is Job => "link" in m).at(-1)!.jobId;
  expect(decisions(sent).map((d) => [d.jobId, d.decision])).toEqual([[last, "go"]]);
  expect(await state(page)).toMatchObject({ remaining: 1 });
  expect(mock.requests).toHaveLength(before + 1);
});

test("a job cancelled while it waits for its decision leaves the reservation unchanged", async ({ page, mock }) => {
  await limitBy(page, mock, REMAINING_3);
  await hold(page, true);
  const a = await start(page, DESCRIPTION);
  await heard(page, 1);
  await page.evaluate(() => window.sosie.harness.jobs.cancel());
  await hold(page, false);
  await release(page);
  expect(await result(page, a)).toEqual({ cancelled: true });
  expect(decisions(await posted(page))).toEqual([]);
  expect(await state(page)).toMatchObject({ remaining: 3 });
});

test("a decision uses the state at decision time", async ({ page, mock }) => {
  await limitBy(page, mock, REMAINING_3);
  const before = mock.requests.length;
  await hold(page, true);
  const a = await start(page, DESCRIPTION);
  await heard(page, 1);
  await page.evaluate((reset) => window.sosie.harness.record({ code: "rate-limited", remaining: 1, reset }), S0 + 600);
  await hold(page, false);
  await release(page);
  const stop = decisions(await posted(page));
  expect(stop).toEqual([{ jobId: stop[0]!.jobId, decision: "stop", code: "rate-limited", remaining: 1, reset: S0 + 600, waitSeconds: 600 }]);
  expect(error(await result(page, a))).toEqual({ code: "rate-limited", waitSeconds: 600, remaining: 1, reset: S0 + 600, sosieError: true, fetches: 0 });
  expect(mock.requests).toHaveLength(before);
});

test("at reset, a whole review runs", async ({ page, mock }) => {
  await limitBy(page, mock, REMAINING_2);
  await at(page, (S0 + 3600) * 1000);
  mock.handle(answering(REVIEW));
  const r = await submit(page, REVIEW);
  expect("done" in r).toBe(true);
  expect(mock.mismatches).toEqual([]);
});

test("a full block after a partial one blocks every link", async ({ page, mock }) => {
  await limitBy(page, mock, REMAINING_3);
  mock.handle(sequence([limited(DESCRIPTION, 403, { "X-RateLimit-Remaining": "0", "X-RateLimit-Reset": String(S0 + 900) }, '{"message":"API rate limit exceeded"}')]));
  expect(error(await submit(page, DESCRIPTION))).toMatchObject({ code: "rate-limited", remaining: 0, reset: S0 + 900 });
  expect(await state(page)).toEqual({ kind: "full", code: "rate-limited", reset: S0 + 900 });
  const workers = await spawned(page);
  for (const t of [DESCRIPTION, COMMENT, REVIEW_COMMENT, REVIEW]) {
    expect(error(await submit(page, t))).toMatchObject({ code: "rate-limited", remaining: 0, fetches: 0 });
  }
  expect(await spawned(page)).toBe(workers);
});

const warm = (page: Page) =>
  page.evaluate(() =>
    window.sosie.harness.jobs.warm({
      assets: { worker: "/demo/none.js", wasm: { url: "/demo/unused.wasm", bytes: 1, sha256: "" }, packs: {} as never },
    }),
  );

test("a warm worker serves the next submit, and only that one", async ({ page, mock }) => {
  const workers = await spawned(page);
  await warm(page);
  expect(await spawned(page)).toBe(workers + 1);
  await warm(page);
  expect(await spawned(page)).toBe(workers + 1);
  expect(mock.requests).toEqual([]);

  mock.handle(answering(DESCRIPTION, DESCRIPTION));
  done(await submit(page, DESCRIPTION), DESCRIPTION);
  expect(await spawned(page)).toBe(workers + 1);
  done(await submit(page, DESCRIPTION), DESCRIPTION);
  expect(await spawned(page)).toBe(workers + 2);
});

test("warming while a job runs spawns no worker", async ({ page, mock }) => {
  await hold(page, true);
  mock.handle(answering(DESCRIPTION));
  const a = await start(page, DESCRIPTION);
  const workers = await spawned(page);
  await warm(page);
  expect(await spawned(page)).toBe(workers);
  await hold(page, false);
  await release(page);
  done(await result(page, a), DESCRIPTION);
});

test("a full block leaves the warm worker for the submit after the reset", async ({ page, mock }) => {
  mock.handle(sequence([limited(DESCRIPTION, 403, { "X-RateLimit-Remaining": "0", "X-RateLimit-Reset": String(S0 + 60) }, '{"message":"API rate limit exceeded"}')]));
  expect(error(await submit(page, DESCRIPTION))).toMatchObject({ code: "rate-limited" });
  await page.evaluate(() => window.sosie.harness.jobs.cancel());
  await warm(page);
  const workers = await spawned(page);
  expect(error(await submit(page, DESCRIPTION))).toMatchObject({ code: "rate-limited", fetches: 0 });
  await at(page, T0 + 60_000);
  mock.handle(answering(DESCRIPTION));
  done(await submit(page, DESCRIPTION), DESCRIPTION);
  expect(await spawned(page)).toBe(workers);
});
