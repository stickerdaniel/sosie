import type { BrowserContext, Page } from "@playwright/test";
import type { Held, HoldMode } from "./proxy.ts";
import type { Servers } from "./servers.ts";
import { REFRESH_LIFE } from "./stub.ts";
import { apply, expect, fingerprint, type Observation, observe, pkce, prefixes, same, test } from "./fixtures.ts";

type Subject = "logout" | "rotation" | "exchange";
type End = "close" | "pagehide" | "deadline";
type Route = "/auth/logout" | "/auth/session" | "/auth/exchange";
type Ran = { kind: string; value?: { kind: string; status?: number; why?: string } };
type G1 = {
  identity: string;
  shows: boolean[];
  run(route: Route, body: Record<string, unknown>): Promise<Ran>;
  writeOut(): void;
  writeTry(attempt: string): void;
  read(): { marker?: string };
  successor(exchange: { code: string; verifier: string; attempt: string } | undefined): Promise<{ kind: string; value?: { logout: { status?: number }; exchange?: { status?: number } } }>;
};

const SUBJECTS: readonly Subject[] = ["logout", "rotation", "exchange"];
const ENDS: readonly End[] = ["close", "pagehide", "deadline"];
const RUNS = Number(process.env.G1_RUNS ?? 50);
const ROUTE: Record<Subject, Route> = { logout: "/auth/logout", rotation: "/auth/session", exchange: "/auth/exchange" };
const HEADERS: Record<Subject, number> = { logout: 4, rotation: 2, exchange: 2 };
const SHORT = { expires_in: 120, refresh_token_expires_in: REFRESH_LIFE - 60 * 86_400 };
const NO_BFCACHE: Record<string, string> = {
  chromium: "Playwright disables it for the embedder (BackForwardCacheDisabledForDelegate)",
  firefox: "pageshow.persisted stays false under Playwright",
  webkit: "pageshow.persisted stays false under Playwright",
};

declare const g1: G1;

const report = (label: string, observation: Observation) => `${label}: ${JSON.stringify(fingerprint(observation))}`;

async function opened(context: BrowserContext, clock = false): Promise<Page> {
  const page = await context.newPage();
  if (clock) await page.clock.install();
  await page.goto("/auth-test/");
  await page.waitForSelector("body[data-ready]", { state: "attached" });
  return page;
}

async function signIn(page: Page, auth: Servers, issue?: typeof SHORT): Promise<string> {
  const { verifier, attempt } = pkce();
  const code = auth.stub.mint(verifier);
  if (issue) auth.stub.issues.push(issue);
  await page.evaluate((value) => g1.writeTry(value), attempt);
  await auth.budget();
  const ran = await page.evaluate((body) => g1.run("/auth/exchange", body), { code, verifier, attempt });
  expect(ran.value?.status, "the setup sign-in commits").toBe(200);
  return attempt;
}

async function written(page: Page, attempt: string, out = false): Promise<void> {
  await expect.poll(async () => {
    const seen = await observe(page.context());
    return seen.sosie_try?.value === attempt && (!out || seen.sosie_out !== undefined);
  }, { message: "the jar shows the page's own cookie writes" }).toBe(true);
}

async function prepare(subject: Subject, page: Page, auth: Servers): Promise<Record<string, unknown>> {
  const signedIn = (await observe(page.context())).sosie_signed_in !== undefined;
  if (subject === "logout") {
    if (!signedIn) await signIn(page, auth);
    const attempt = pkce().attempt;
    await page.evaluate((value) => g1.writeTry(value), attempt);
    await page.evaluate(() => g1.writeOut());
    await written(page, attempt, true);
    return {};
  }
  if (subject === "rotation") {
    if (!signedIn) await signIn(page, auth, SHORT);
    await auth.budget();
    return {};
  }
  const { verifier, attempt } = pkce();
  const code = auth.stub.mint(verifier);
  await page.evaluate((value) => g1.writeTry(value), attempt);
  await written(page, attempt);
  await auth.budget();
  return { code, verifier, attempt };
}

async function end(mode: End, page: Page, running: Promise<Ran | undefined>): Promise<void> {
  if (mode === "close") await page.close();
  else if (mode === "pagehide") await page.goto("about:blank");
  else {
    await page.clock.runFor(30_001);
    expect((await running)?.value, "the page aborts at its own deadline and releases the lock").toMatchObject({ kind: "none", why: "deadline" });
  }
}

async function successor(context: BrowserContext, auth: Servers, subject: Subject): Promise<{ page: Page; observation: Observation }> {
  const page = await opened(context);
  const exchange =
    subject === "exchange"
      ? undefined
      : (() => {
          const { verifier, attempt } = pkce();
          if (subject === "rotation") auth.stub.issues.push(SHORT);
          return { code: auth.stub.mint(verifier), verifier, attempt };
        })();
  if (exchange) await auth.budget();
  const ran = await page.evaluate((body) => g1.successor(body), exchange);
  expect(ran.kind, "the successor takes the lock").toBe("ran");
  expect(ran.value?.logout.status).toBe(200);
  if (exchange) expect(ran.value?.exchange?.status, "the successor commits B").toBe(200);
  const observation = await observe(context);
  if (exchange) {
    expect(observation.sosie_signed_in?.value).toBe(exchange.attempt);
    expect(observation["__Secure-sosie_session"]).toBeDefined();
    expect(observation.sosie_out).toBeUndefined();
  } else expect(observation, "B signs the browser out").toEqual({});
  return { page, observation };
}

async function settledOn(context: BrowserContext, expected: Observation, label: string): Promise<void> {
  const now = await observe(context);
  expect(same(now, expected), `${report(label, now)} / ${report("expected", expected)}`).toBe(true);
}

async function terminal(held: Held): Promise<void> {
  const ended = await Promise.race([held.terminal, new Promise<"open">((resolve) => setTimeout(() => resolve("open"), 15_000))]);
  expect(ended, "the old answer reached a terminal state (inconclusive otherwise)").not.toBe("open");
}

async function begin(subject: Subject, context: BrowserContext, auth: Servers, mode: HoldMode, clock: boolean, first = 0) {
  const page = await opened(context, clock);
  const body = await prepare(subject, page, auth);
  const old = await observe(context);
  const held = auth.proxy.hold(ROUTE[subject], mode, { first });
  const running = page.evaluate(({ route, payload }) => g1.run(route, payload), { route: ROUTE[subject], payload: body }).catch(() => undefined);
  const answer = await held.reached;
  expect(answer.status, "the worker answered the held request").toBe(200);
  expect(answer.setCookies, "the proxy keeps every Set-Cookie field separate").toHaveLength(HEADERS[subject]);
  const complete = apply(old, answer.setCookies, answer.at);
  return { page, old, held, running, answer, complete, steps: prefixes(old, answer.setCookies, answer.at) };
}

function allowed(run: { old: Observation; steps: Observation[] }, seen: Observation, subject: Subject, label: string): void {
  const candidates = [run.old, ...run.steps];
  expect(candidates.some((candidate) => same(seen, candidate)), `${label}: ${report("seen", seen)} is old, a prefix or complete; ${candidates.map((candidate, index) => report(`candidate ${index}`, candidate)).join("; ")}`).toBe(true);
  if (subject === "logout" && seen.sosie_out === undefined) expect(seen["__Secure-sosie_session"], `${label}: no prefix removes the tombstone while the session stays`).toBeUndefined();
}

async function stale(context: BrowserContext, held: Held, next: { page: Page; observation: Observation }, label: string): Promise<void> {
  held.release();
  await terminal(held);
  await settledOn(context, next.observation, `${label} after the old answer ended`);
  await next.page.waitForTimeout(2_000);
  await settledOn(context, next.observation, `${label} 2 s later`);
  await next.page.reload();
  await settledOn(context, next.observation, `${label} after a reload`);
}

test.describe("gate G1: an answer's cookies apply while its page holds the lock, or not at all", () => {
  for (const subject of SUBJECTS) {
    test(`positive control: a released ${subject} answer changes the jar exactly`, async ({ context, auth }) => {
      const run = await begin(subject, context, auth, "before", false);
      await settledOn(context, run.old, "before release");
      run.held.release();
      expect((await run.running)?.value?.status).toBe(200);
      await settledOn(context, run.complete, "after release");
      if (subject === "rotation") {
        const now = await observe(context);
        expect(Math.abs(now["__Secure-sosie_session"]!.expires - now.sosie_signed_in!.expires), "a complete rotation shows equal expiries").toBeLessThan(2);
        expect(Math.abs(now.sosie_signed_in!.expires - run.old.sosie_signed_in!.expires), "the rotation changed the lifetime").toBeGreaterThan(86_400);
      }
    });

    for (const mode of ENDS) {
      test(`(a) ${subject} held before headers, then ${mode}: nothing applies, also after a successor`, async ({ context, auth }) => {
        const run = await begin(subject, context, auth, "before", mode === "deadline");
        await end(mode, run.page, run.running);
        await settledOn(context, run.old, `after ${mode}`);
        await stale(context, run.held, await successor(context, auth, subject), "(a)");
      });

      test(`(a) ${subject} with headers sent and no body byte, then ${mode}: old or complete, never later`, async ({ context, auth }) => {
        const run = await begin(subject, context, auth, "body", mode === "deadline");
        await run.page.waitForTimeout(500);
        await end(mode, run.page, run.running);
        allowed(run, await observe(context), subject, `after ${mode}`);
        await stale(context, run.held, await successor(context, auth, subject), "(a) headers only");
      });

      test(`(b) ${subject} with headers and the first body byte passed, rest held, then ${mode}: the mutation stays`, async ({ context, auth }) => {
        const run = await begin(subject, context, auth, "body", mode === "deadline", 1);
        await expect.poll(async () => same(await observe(context), run.complete), { timeout: 10_000 }).toBe(true);
        await end(mode, run.page, run.running);
        await settledOn(context, run.complete, `after ${mode}`);
        run.held.release();
        const next = await opened(context);
        await next.reload();
        await settledOn(context, run.complete, "after the next load");
      });
    }
  }

  test("(d) a dropped answer applies nothing although the worker and GitHub acted", async ({ context, auth }) => {
    for (const subject of SUBJECTS) {
      const run = await begin(subject, context, auth, "drop", false);
      expect((await run.running)?.value).toMatchObject({ kind: "none", why: "network" });
      await settledOn(context, run.old, `${subject} dropped`);
      if (subject === "rotation") expect(auth.stub.pairs.length, "GitHub rotated the pair").toBeGreaterThanOrEqual(2);
      if (subject === "exchange") expect([...auth.stub.grants.values()].some((grant) => grant.used)).toBe(true);
      auth.proxy.reset();
      await run.page.evaluate(() => g1.successor(undefined));
      await run.page.close();
    }
  });

  test("(d) a queued lock request cancelled by pagehide sends nothing", async ({ context, auth }) => {
    const holder = await opened(context);
    await prepare("logout", holder, auth);
    const held = auth.proxy.hold("/auth/logout", "before");
    const holding = holder.evaluate(() => g1.run("/auth/logout", {}));
    await held.reached;
    const waiter = await opened(context);
    const queued = waiter.evaluate(() => g1.run("/auth/session", {})).catch(() => undefined);
    await waiter.waitForTimeout(200);
    await waiter.goto("about:blank");
    await queued;
    held.release();
    expect((await holding).value?.status).toBe(200);
    await holder.waitForTimeout(300);
    expect(auth.proxy.count("/auth/session"), "the cancelled waiter sent nothing").toBe(0);
  });

  test("(e) back/forward cache: the same document returns with its held request ended", async ({ context, auth, browserName }) => {
    const page = await opened(context);
    await signIn(page, auth);
    const identity = await page.evaluate(() => g1.identity);
    const before = await observe(context);
    const held = auth.proxy.hold("/auth/session", "before");
    void page.evaluate(() => g1.run("/auth/session", {})).catch(() => undefined);
    await held.reached;
    await page.goto("/auth-test/?away");
    await page.goBack();
    await page.waitForSelector("body[data-ready]", { state: "attached" });
    const shows = await page.evaluate(() => g1.shows);
    if (browserName in NO_BFCACHE) {
      expect(shows, `${browserName}: ${NO_BFCACHE[browserName]}; fresh navigation instead`).toEqual([false]);
      expect(await page.evaluate(() => g1.identity)).not.toBe(identity);
    } else {
      expect(shows.at(-1), "pageshow persisted").toBe(true);
      expect(await page.evaluate(() => g1.identity), "the same document returned").toBe(identity);
    }
    held.release();
    await terminal(held);
    await settledOn(context, before, "after the return");
  });

  for (const subject of SUBJECTS) {
    for (const mode of ENDS) {
      test(`(c) boundary stress, ${subject} released in the same turn as ${mode}, ${RUNS} runs`, async ({ context, auth }) => {
        test.setTimeout(120_000 + RUNS * 12_000);
        for (let index = 0; index < RUNS; index += 1) {
          const run = await begin(subject, context, auth, "before", mode === "deadline");
          const ending = mode === "deadline" ? run.page.clock.runFor(30_001) : mode === "close" ? run.page.close() : run.page.goto("about:blank");
          await Promise.all([ending, Promise.resolve().then(() => run.held.release())]);
          await run.running;
          allowed(run, await observe(context), subject, `run ${index}`);
          const next = await successor(context, auth, subject);
          await terminal(run.held);
          await settledOn(context, next.observation, `run ${index} after the old answer ended`);
          await next.page.waitForTimeout(2_000);
          await settledOn(context, next.observation, `run ${index} 2 s later`);
          await next.page.reload();
          await settledOn(context, next.observation, `run ${index} after a reload`);
          for (const page of context.pages()) await page.close();
        }
      });
    }
  }
});
