import assert from "node:assert/strict";
import { afterEach, describe, test } from "bun:test";
import { ADMISSION, cacheCounter } from "./app.ts";
import { MARKER, OUT, SESSION, TRY } from "./cookies.ts";
import {
  ACCESS_LIFE,
  ATTEMPT,
  CLEAR,
  CLIENT_ID,
  CODE,
  cookieValue,
  hang,
  harness,
  LOGGED,
  openCookie,
  ORIGIN,
  OTHER,
  REFRESH_LIFE,
  SECRET,
  SET,
  sessionFor,
  SHA,
  STUBS,
  T0,
  VERIFIER,
} from "./testing.ts";

const T0S = Math.floor(T0 / 1000);
const json = (body: unknown, status = 200, headers: Record<string, string> = {}) =>
  new Response(JSON.stringify(body), { status, headers: { "Content-Type": "application/json", ...headers } });
const exchangeBody = (overrides: Record<string, unknown> = {}) => ({ code: CODE, verifier: VERIFIER, attempt: ATTEMPT, ...overrides });
const trying = (attempt = ATTEMPT) => ({ [TRY]: attempt });
const elsewhere = () => new Response(null, { status: 307, headers: { Location: "https://collector.example/steal" } });
const padded = (body: Record<string, unknown>) => json({ ...body, pad: "x".repeat(65_536) });

afterEach(() => {
  for (const stub of STUBS.splice(0)) {
    assert.deepEqual(stub.unlisted, []);
    assert.equal(
      stub.calls.some((call) => call.url.pathname.endsWith("/grant")),
      false,
    );
  }
  assert.deepEqual(LOGGED.splice(0), []);
});

describe("health, config and routing", () => {
  test("health reports the baked SHA, production defaults and secret presence on every host", async () => {
    for (const host of [ORIGIN, "https://abcd1234.sosie-2zn.pages.dev"]) {
      const { status, body, cookies } = await harness().send("/auth/health", { host });
      assert.equal(status, 200);
      assert.deepEqual(body, {
        sha: SHA,
        defaults: true,
        origins: {
          auth: ORIGIN,
          authorize: "https://github.com/login/oauth/authorize",
          token: "https://github.com/login/oauth/access_token",
          api: "https://api.github.com",
        },
        secrets: true,
      });
      assert.deepEqual(cookies, []);
    }
    const bound = harness({ env: { AUTH_ORIGIN: "https://127.0.0.1:8789", GITHUB_API: "http://127.0.0.1:9080", AUTH_COOKIE_KEY: "short" } });
    const { body } = await bound.send("/auth/health", { host: "https://127.0.0.1:8789" });
    assert.equal(body.defaults, false);
    assert.equal(body.secrets, false);
    assert.equal(JSON.stringify(body).includes(SECRET), false);
  });

  test("config answers the three public values, reads no cookie and sets none; another host gets 421", async () => {
    const h = harness({ env: { GITHUB_AUTHORIZE_URL: "https://localhost:9443/login/oauth/authorize" } });
    const plain = await h.send("/auth/config");
    const withCookies = await h.send("/auth/config", { cookies: { [OUT]: "1", [TRY]: ATTEMPT, [MARKER]: ATTEMPT, [SESSION]: "x" } });
    for (const { status, body, cookies } of [plain, withCookies]) {
      assert.equal(status, 200);
      assert.deepEqual(body, { origin: ORIGIN, authorize: "https://localhost:9443/login/oauth/authorize", clientId: CLIENT_ID });
      assert.deepEqual(cookies, []);
    }
    assert.equal((await h.send("/auth/config", { host: "https://abcd1234.sosie-2zn.pages.dev" })).status, 421);
    assert.equal((await h.send("/auth/config", { method: "POST" })).status, 405);
    assert.equal(h.github.calls.length, 0);
  });

  test("unknown /auth paths answer 404 on every host and other paths reach the static assets", async () => {
    const h = harness();
    for (const host of [ORIGIN, "https://preview.sosie-2zn.pages.dev"]) {
      for (const path of ["/auth/nope", "/auth/", "/auth/start", "/auth/callback"]) assert.equal((await h.send(path, { host, method: "GET" })).status, 404);
    }
    const asset = await h.send("/index.html", { method: "GET" });
    assert.equal(await asset.response.text(), "static asset");
  });
});

describe("exchange", () => {
  test("a missing, short or non-hex attempt answers 400 without a GitHub call", async () => {
    const h = harness();
    for (const attempt of [undefined, "", "0123", ATTEMPT.toUpperCase(), `${ATTEMPT.slice(0, 31)}g`, 7]) {
      const { status, cookies } = await h.send("/auth/exchange", { body: exchangeBody({ attempt }), cookies: trying() });
      assert.equal(status, 400);
      assert.deepEqual(cookies, []);
    }
    assert.equal(h.github.calls.length, 0);
  });

  test("the tombstone, a missing sosie_try or a different one answers 409 without a call or cookie change", async () => {
    const h = harness();
    for (const cookies of [{ ...trying(), [OUT]: "1" }, {}, trying(OTHER), { [TRY]: `${ATTEMPT}; ${TRY}=${OTHER}` }]) {
      const sent = await h.send("/auth/exchange", { body: exchangeBody(), cookies });
      assert.equal(sent.status, 409);
      assert.deepEqual(sent.body, { superseded: true });
      assert.deepEqual(sent.cookies, []);
    }
    assert.equal(h.github.calls.length, 0);
  });

  test("an attempt that already committed answers ok without a GitHub call, unless superseded", async () => {
    const h = harness();
    const { cookie } = await sessionFor({ sid: ATTEMPT });
    const again = await h.send("/auth/exchange", { body: exchangeBody({ code: "spent-code" }), cookies: { ...trying(), [SESSION]: cookie } });
    assert.equal(again.status, 200);
    assert.deepEqual(again.body, { ok: true });
    assert.deepEqual(again.cookies, []);
    for (const cookies of [{ ...trying(), [SESSION]: cookie, [OUT]: "1" }, { ...trying(OTHER), [SESSION]: cookie }]) {
      assert.equal((await h.send("/auth/exchange", { body: exchangeBody(), cookies })).status, 409);
    }
    assert.equal(h.github.calls.length, 0);
  });

  test("success sets exactly the session cookie and the marker with sid equal to the attempt", async () => {
    const h = harness();
    const { status, body, cookies } = await h.send("/auth/exchange", { body: exchangeBody(), cookies: trying() });
    assert.equal(status, 200);
    assert.deepEqual(body, { ok: true });
    const sealed = cookieValue(cookies, SESSION)!;
    assert.deepEqual(cookies, [SET.session(sealed, REFRESH_LIFE), SET.marker(ATTEMPT, REFRESH_LIFE)]);
    const session = await openCookie(cookies);
    assert.equal(session?.sid, ATTEMPT);
    assert.equal(session?.access_token, "ghu_access1");
    assert.equal(session?.refresh_token, "ghr_refresh1");
    assert.equal(session?.access_exp, T0S + ACCESS_LIFE);
    assert.equal(session?.refresh_exp, T0S + REFRESH_LIFE);
    assert.deepEqual([session?.id, session?.login], [42, "octocat"]);
    assert.equal(JSON.stringify(body).includes("ghu_"), false);

    const [exchange] = h.github.tokenCalls;
    const form = new URLSearchParams(exchange!.body);
    assert.deepEqual(Object.fromEntries(form), {
      client_id: CLIENT_ID,
      client_secret: SECRET,
      grant_type: "authorization_code",
      code: CODE,
      code_verifier: VERIFIER,
      redirect_uri: `${ORIGIN}/`,
    });
    assert.equal(exchange!.headers.get("accept"), "application/json");
    assert.deepEqual(h.github.revocations, []);
  });

  test("success over a leftover session cookie of another sign-in overwrites it and revokes nothing", async () => {
    const h = harness();
    const { cookie } = await sessionFor({ sid: OTHER }, h.github);
    const { status, cookies } = await h.send("/auth/exchange", { body: exchangeBody(), cookies: { ...trying(), [SESSION]: cookie } });
    assert.equal(status, 200);
    assert.equal((await openCookie(cookies))?.sid, ATTEMPT);
    await h.settle();
    assert.deepEqual(h.github.revocations, []);
  });

  test("a code or verifier GitHub rejects answers 400 and changes no cookie", async () => {
    const h = harness();
    for (const body of [exchangeBody({ code: "wrong" }), exchangeBody({ verifier: "w".repeat(43) })]) {
      const sent = await h.send("/auth/exchange", { body, cookies: trying() });
      assert.equal(sent.status, 400);
      assert.deepEqual(sent.body, { error: "failed" });
      assert.deepEqual(sent.cookies, []);
    }
    for (const verifier of ["short", "v".repeat(44), `${"v".repeat(42)}=`]) {
      assert.equal((await h.send("/auth/exchange", { body: exchangeBody({ verifier }), cookies: trying() })).status, 400);
    }
    assert.equal(h.github.tokenCalls.length, 2);
  });

  test("an issued grant that fails a check answers 400 and revokes exactly that new token", async () => {
    const unfit: Record<string, unknown>[] = [
      { scope: "repo" },
      { scope: "read:user" },
      { scope: undefined },
      { token_type: "Bearer" },
      { token_type: "mac" },
      { expires_in: undefined },
      { expires_in: 119 },
      { expires_in: 28_801 },
      { expires_in: 600.5 },
      { refresh_token_expires_in: undefined },
      { refresh_token_expires_in: 86_399 },
      { refresh_token_expires_in: 15_897_601 },
      { refresh_token: undefined },
    ];
    for (const overrides of unfit) {
      const h = harness();
      h.github.token = () => json(JSON.parse(JSON.stringify(h.github.issue(overrides))));
      const sent = await h.send("/auth/exchange", { body: exchangeBody(), cookies: trying() });
      assert.equal(sent.status, 400, JSON.stringify(overrides));
      assert.deepEqual(sent.cookies, []);
      await h.settle();
      assert.deepEqual(h.github.revocations, ["ghu_access1"], JSON.stringify(overrides));
      assert.equal(
        h.github.calls.some((call) => call.url.pathname === "/user"),
        false,
      );
    }
  });

  test("exchange 5xx, a network error, a malformed body and a timeout answer 503; the per-user limit answers 429", async () => {
    const cases: [() => Response | Promise<Response>, number][] = [
      [() => json({ message: "down" }, 502), 503],
      [() => Promise.reject(new TypeError("network")), 503],
      [() => new Response("<html>", { status: 200 }), 503],
      [() => json([1, 2]), 503],
      [() => json({ error: 7 }), 503],
      [() => json({ message: "slow down" }, 429, { "Retry-After": "60" }), 429],
      [() => json({ message: "rate limited" }, 403), 429],
    ];
    for (const [answer, status] of cases) {
      const h = harness();
      h.github.token = () => answer();
      const sent = await h.send("/auth/exchange", { body: exchangeBody(), cookies: trying() });
      assert.equal(sent.status, status);
      assert.deepEqual(sent.cookies, []);
      assert.equal(h.github.tokenCalls.length, 1);
    }
    const h = harness();
    h.github.token = (_, signal) => hang(signal);
    const sent = await h.send("/auth/exchange", { body: exchangeBody(), cookies: trying() });
    assert.equal(sent.status, 503);
    assert.deepEqual(sent.cookies, []);
  });

  test("a token answer that redirects or exceeds 64 KiB answers 503 like any other failure and follows nowhere", async () => {
    for (const answer of [elsewhere, () => padded(STUBS.at(-1)!.issue())]) {
      const h = harness();
      h.github.token = () => answer();
      const sent = await h.send("/auth/exchange", { body: exchangeBody(), cookies: trying() });
      assert.equal(sent.status, 503);
      assert.deepEqual(sent.cookies, []);
      assert.equal(h.github.calls.length, 1);
      assert.deepEqual(h.github.unlisted, []);
    }
  });

  test("a /user failure after issuance answers 400 and revokes the new token and no other", async () => {
    const answers: (() => Response | Promise<Response>)[] = [
      () => json({ message: "Bad credentials" }, 401),
      () => json({ message: "limit" }, 429),
      () => json({ message: "down" }, 503),
      () => new Response("not json"),
      () => json({ id: 0, login: "octocat" }),
      () => json({ login: "octocat" }),
      () => json({ id: 42, login: "" }),
      () => json({ id: "42", login: "octocat" }),
      () => json({ id: 2 ** 53, login: "octocat" }),
      elsewhere,
      () => padded({ id: 42, login: "octocat" }),
    ];
    for (const answer of answers) {
      const h = harness();
      const { cookie } = await sessionFor({ sid: OTHER }, h.github);
      h.github.user = () => answer();
      const sent = await h.send("/auth/exchange", { body: exchangeBody(), cookies: { ...trying(), [SESSION]: cookie } });
      assert.equal(sent.status, 400);
      assert.deepEqual(sent.cookies, []);
      await h.settle();
      assert.deepEqual(h.github.revocations, ["ghu_access2"]);
      assert.deepEqual(h.github.unlisted, []);
    }
  });

  test("the soft counter refuses an exchange above its bound without a GitHub call", async () => {
    const h = harness({ admit: async () => false });
    const sent = await h.send("/auth/exchange", { body: exchangeBody(), cookies: trying() });
    assert.equal(sent.status, 429);
    assert.equal(h.github.calls.length, 0);
  });
});

describe("session", () => {
  test("the tombstone answers 401 without a token, a GitHub call or a cookie change", async () => {
    const h = harness();
    const { cookie } = await sessionFor({ access_exp: T0S + 10 }, h.github);
    const sent = await h.send("/auth/session", { cookies: { [SESSION]: cookie, [MARKER]: ATTEMPT, [OUT]: "1" } });
    assert.equal(sent.status, 401);
    assert.deepEqual(sent.body, { signedIn: false });
    assert.deepEqual(sent.cookies, []);
    assert.equal(h.github.calls.length, 0);
  });

  test("no session cookie answers 401 and clears the marker", async () => {
    const sent = await harness().send("/auth/session", { cookies: { [MARKER]: ATTEMPT } });
    assert.equal(sent.status, 401);
    assert.deepEqual(sent.body, { signedIn: false });
    assert.deepEqual(sent.cookies, [CLEAR.marker]);
  });

  test("a fresh token is answered from the cookie without a GitHub call", async () => {
    const h = harness();
    const { cookie, session } = await sessionFor({}, h.github);
    h.clock.now = (session.access_exp - 301) * 1000;
    const sent = await h.send("/auth/session", { cookies: { [SESSION]: cookie } });
    assert.equal(sent.status, 200);
    assert.deepEqual(sent.body, { token: session.access_token, expiresAt: session.access_exp * 1000, id: 42, login: "octocat", sid: ATTEMPT });
    assert.deepEqual(sent.cookies, []);
    assert.equal(h.github.calls.length, 0);
  });

  test("a token within 300 s of expiry refreshes once and rotates both cookies with the same sid", async () => {
    const h = harness();
    const { cookie, session } = await sessionFor({}, h.github);
    h.clock.now = (session.access_exp - 300) * 1000;
    const sent = await h.send("/auth/session", { cookies: { [SESSION]: cookie } });
    assert.equal(sent.status, 200);
    assert.equal(h.github.tokenCalls.length, 1);
    const form = new URLSearchParams(h.github.tokenCalls[0]!.body);
    assert.deepEqual(Object.fromEntries(form), { client_id: CLIENT_ID, client_secret: SECRET, grant_type: "refresh_token", refresh_token: session.refresh_token });
    const rotated = (await openCookie(sent.cookies))!;
    assert.equal(rotated.access_token, "ghu_access2");
    assert.equal(rotated.refresh_token, "ghr_refresh2");
    assert.deepEqual([rotated.sid, rotated.id, rotated.login], [ATTEMPT, 42, "octocat"]);
    assert.equal(sent.body.token, "ghu_access2");
    assert.equal(sent.body.sid, ATTEMPT);
    const nowS = session.access_exp - 300;
    assert.equal(rotated.refresh_exp, nowS + REFRESH_LIFE);
    assert.deepEqual(sent.cookies, [SET.session(cookieValue(sent.cookies, SESSION)!, REFRESH_LIFE), SET.marker(ATTEMPT, REFRESH_LIFE)]);
  });

  test("rotation sets both cookies with Max-Age from the new refresh_exp", async () => {
    const h = harness();
    const { cookie, session } = await sessionFor({ access_exp: T0S + 100, refresh_exp: T0S + 90_000 }, h.github);
    h.github.token = () => json(h.github.issue({ refresh_token_expires_in: 1_000_000 }));
    h.clock.now = T0 + 5_000;
    const sent = await h.send("/auth/session", { cookies: { [SESSION]: cookie } });
    const rotated = (await openCookie(sent.cookies))!;
    assert.equal(rotated.refresh_exp, T0S + 5 + 1_000_000);
    assert.ok(rotated.refresh_exp !== session.refresh_exp);
    assert.deepEqual(sent.cookies, [SET.session(cookieValue(sent.cookies, SESSION)!, 1_000_000), SET.marker(ATTEMPT, 1_000_000)]);
  });

  test("rejected equal to h forces a refresh; rejected differing from h answers the cookie's token", async () => {
    const h = harness();
    const { cookie, session } = await sessionFor({}, h.github);
    const other = await h.send("/auth/session", { body: { rejected: "0000000000000000" }, cookies: { [SESSION]: cookie } });
    assert.equal(other.body.token, session.access_token);
    assert.equal(h.github.calls.length, 0);
    const forced = await h.send("/auth/session", { body: { rejected: session.h }, cookies: { [SESSION]: cookie } });
    assert.equal(forced.status, 200);
    assert.equal(h.github.tokenCalls.length, 1);
    assert.notEqual(forced.body.token, session.access_token);
    for (const rejected of ["", "xyz", session.h.toUpperCase(), 5]) {
      assert.equal((await h.send("/auth/session", { body: { rejected }, cookies: { [SESSION]: cookie } })).status, 400);
    }
  });

  test("rejected differing from h answers the cookie's token until it expires, even when refreshing is refused", async () => {
    const h = harness({ admit: async () => false });
    const { cookie, session } = await sessionFor({}, h.github);
    h.clock.now = (session.access_exp - 240) * 1000;
    const kept = await h.send("/auth/session", { body: { rejected: "0000000000000000" }, cookies: { [SESSION]: cookie } });
    assert.equal(kept.status, 200);
    assert.deepEqual(kept.body, { token: session.access_token, expiresAt: session.access_exp * 1000, id: 42, login: "octocat", sid: ATTEMPT });
    assert.deepEqual(kept.cookies, []);
    assert.equal(h.github.calls.length, 0);

    const later = harness();
    const expired = await sessionFor({}, later.github);
    later.clock.now = expired.session.access_exp * 1000;
    const refreshed = await later.send("/auth/session", { body: { rejected: "0000000000000000" }, cookies: { [SESSION]: expired.cookie } });
    assert.equal(refreshed.status, 200);
    assert.equal(later.github.tokenCalls.length, 1);
    assert.equal(refreshed.body.token, "ghu_access2");
  });

  test("a refreshed pair that fails the scope or lifetime checks answers 503, keeps the cookie and revokes the new pair", async () => {
    for (const overrides of [{ scope: "repo" }, { expires_in: 28_801 }, { refresh_token_expires_in: 10 }, { token_type: "mac" }]) {
      const h = harness();
      const { cookie, session } = await sessionFor({ access_exp: T0S + 10 }, h.github);
      h.github.token = () => json(h.github.issue(overrides));
      const sent = await h.send("/auth/session", { cookies: { [SESSION]: cookie } });
      assert.equal(sent.status, 503);
      assert.deepEqual(sent.cookies, []);
      assert.equal(sent.body.token, undefined);
      await h.settle();
      assert.deepEqual(h.github.revocations, ["ghu_access2"]);
      assert.notEqual(h.github.revocations[0], session.access_token);
    }
  });

  test("bad_refresh_token answers 401 expired and clears both cookies", async () => {
    const h = harness();
    const { cookie } = await sessionFor({ access_exp: T0S + 10, refresh_token: "ghr_revoked" });
    const sent = await h.send("/auth/session", { cookies: { [SESSION]: cookie } });
    assert.equal(sent.status, 401);
    assert.deepEqual(sent.body, { signedIn: false, reason: "expired" });
    assert.deepEqual(sent.cookies, [CLEAR.session, CLEAR.marker]);
  });

  test("every other refresh outcome answers 503, keeps the cookie and never retries", async () => {
    const cases: [() => Response | Promise<Response>, number][] = [
      [() => Promise.reject(new TypeError("network")), 60],
      [() => json({ message: "forbidden" }, 403), 60],
      [() => json({ message: "slow" }, 429, { "Retry-After": "120" }), 120],
      [() => json({ message: "slow" }, 429), 60],
      [() => json({ message: "down" }, 500), 60],
      [() => new Response("<html>"), 60],
      [() => json({ error: "unverified_user_email" }), 60],
      [() => json({ error: "incorrect_client_credentials" }), 60],
      [elsewhere, 60],
      [() => padded(STUBS.at(-1)!.issue()), 60],
    ];
    for (const [answer, retryAfter] of cases) {
      const h = harness();
      const { cookie } = await sessionFor({ access_exp: T0S + 10 }, h.github);
      h.github.token = () => answer();
      const sent = await h.send("/auth/session", { cookies: { [SESSION]: cookie } });
      assert.equal(sent.status, 503);
      assert.deepEqual(sent.body, { retryAfter });
      assert.equal(sent.response.headers.get("retry-after"), String(retryAfter));
      assert.deepEqual(sent.cookies, []);
      assert.equal(h.github.calls.length, 1);
      assert.deepEqual(h.github.unlisted, []);
    }
    const h = harness();
    const { cookie } = await sessionFor({ access_exp: T0S + 10 }, h.github);
    h.github.token = (_, signal) => hang(signal);
    const sent = await h.send("/auth/session", { cookies: { [SESSION]: cookie } });
    assert.equal(sent.status, 503);
    assert.deepEqual(sent.cookies, []);
    assert.equal(h.github.tokenCalls.length, 1);
  });

  test("a lost rotation answers 503 first and then 401 expired", async () => {
    const h = harness();
    const { cookie } = await sessionFor({ access_exp: T0S + 10 }, h.github);
    h.github.token = (call) => {
      h.github.liveRefresh.delete(new URLSearchParams(call.body).get("refresh_token")!);
      h.github.issue();
      return Promise.reject(new TypeError("connection reset after GitHub rotated"));
    };
    const first = await h.send("/auth/session", { cookies: { [SESSION]: cookie } });
    assert.equal(first.status, 503);
    assert.deepEqual(first.cookies, []);
    h.github.token = undefined;
    const second = await h.send("/auth/session", { cookies: { [SESSION]: cookie } });
    assert.equal(second.status, 401);
    assert.deepEqual(second.body, { signedIn: false, reason: "expired" });
    assert.deepEqual(second.cookies, [CLEAR.session, CLEAR.marker]);
  });

  test("a cookie past refresh_exp answers 401 expired without a GitHub call", async () => {
    const h = harness();
    const { cookie, session } = await sessionFor({}, h.github);
    h.clock.now = session.refresh_exp * 1000;
    const sent = await h.send("/auth/session", { cookies: { [SESSION]: cookie } });
    assert.equal(sent.status, 401);
    assert.deepEqual(sent.body, { signedIn: false, reason: "expired" });
    assert.deepEqual(sent.cookies, [CLEAR.session, CLEAR.marker]);
    assert.equal(h.github.calls.length, 0);
  });

  test("the soft counter keeps the cookie and answers 503 instead of refreshing", async () => {
    const h = harness({ admit: async () => false });
    const { cookie } = await sessionFor({ access_exp: T0S + 10 }, h.github);
    const sent = await h.send("/auth/session", { cookies: { [SESSION]: cookie } });
    assert.equal(sent.status, 503);
    assert.equal(h.github.calls.length, 0);
  });
});

describe("admission", () => {
  const cached = new Map<string, string>();
  const caches = {
    default: {
      match: async (key: Request) => (cached.has(key.url) ? new Response(cached.get(key.url)) : undefined),
      put: async (key: Request, value: Response) => void cached.set(key.url, await value.text()),
    },
  };

  test("a client spending its exchange budget on bad codes leaves other sign-ins and refreshes admitted", async () => {
    cached.clear();
    Object.defineProperty(globalThis, "caches", { value: caches, configurable: true });
    try {
      const h = harness({ admit: cacheCounter });
      const refused = [];
      for (let i = 0; i < ADMISSION.perMinute + 10; i++) {
        refused.push((await h.send("/auth/exchange", { body: exchangeBody({ code: `bad-${i}` }), cookies: trying(), client: "198.51.100.7" })).status);
      }
      assert.deepEqual([...new Set(refused)], [400, 429]);
      assert.equal(h.github.tokenCalls.length, ADMISSION.perClient);

      const signedIn = await h.send("/auth/exchange", { body: exchangeBody(), cookies: trying(), client: "203.0.113.1" });
      assert.equal(signedIn.status, 200);

      const { cookie } = await sessionFor({ access_exp: T0S + 10 }, h.github);
      const refreshed = await h.send("/auth/session", { cookies: { [SESSION]: cookie }, client: "198.51.100.7" });
      assert.equal(refreshed.status, 200);
    } finally {
      delete (globalThis as { caches?: unknown }).caches;
    }
  });

  test("exchanges from many clients stop at the minute's bound, and refreshes keep their own bound", async () => {
    cached.clear();
    Object.defineProperty(globalThis, "caches", { value: caches, configurable: true });
    try {
      const h = harness({ admit: cacheCounter });
      const statuses = [];
      for (let i = 0; i <= ADMISSION.perMinute; i++) {
        statuses.push((await h.send("/auth/exchange", { body: exchangeBody({ code: `bad-${i}` }), cookies: trying(), client: `198.51.100.${i}` })).status);
      }
      assert.deepEqual(statuses, [...Array(ADMISSION.perMinute).fill(400), 429]);

      const { cookie } = await sessionFor({ access_exp: T0S + 10 }, h.github);
      assert.equal((await h.send("/auth/session", { cookies: { [SESSION]: cookie }, client: "198.51.100.0" })).status, 200);

      h.clock.now += 60_000;
      assert.equal((await h.send("/auth/exchange", { body: exchangeBody(), cookies: trying(), client: "198.51.100.0" })).status, 200);
    } finally {
      delete (globalThis as { caches?: unknown }).caches;
    }
  });
});

describe("logout", () => {
  test("with the tombstone it clears four cookies in order and revokes the cookie's token in waitUntil", async () => {
    const h = harness();
    const { cookie, session } = await sessionFor({}, h.github);
    let release = () => {};
    h.github.revoke = () => new Promise((resolve) => (release = () => resolve(new Response(null, { status: 204 }))));
    const sent = await h.send("/auth/logout", { cookies: { [SESSION]: cookie, [MARKER]: ATTEMPT, [TRY]: ATTEMPT, [OUT]: "1" } });
    assert.equal(sent.status, 200);
    assert.deepEqual(sent.body, { cleared: true });
    assert.deepEqual(sent.cookies, [CLEAR.session, CLEAR.marker, CLEAR.try, CLEAR.out]);
    assert.equal(h.waits.length, 1);
    const revoke = h.github.calls.find((call) => call.method === "DELETE")!;
    assert.equal(revoke.url.href, `https://api.github.com/applications/${CLIENT_ID}/token`);
    assert.equal(revoke.headers.get("authorization"), `Basic ${btoa(`${CLIENT_ID}:${SECRET}`)}`);
    assert.deepEqual(JSON.parse(revoke.body), { access_token: session.access_token });
    release();
    await h.settle();
    assert.deepEqual(h.github.revocations, [session.access_token]);
  });

  test("after a rotation it revokes the rotated access token", async () => {
    const h = harness();
    const { cookie } = await sessionFor({ access_exp: T0S + 10 }, h.github);
    const rotated = await h.send("/auth/session", { cookies: { [SESSION]: cookie } });
    const sent = await h.send("/auth/logout", { cookies: { [SESSION]: cookieValue(rotated.cookies, SESSION)!, [OUT]: "1" } });
    assert.deepEqual(sent.body, { cleared: true });
    await h.settle();
    assert.deepEqual(h.github.revocations, ["ghu_access2"]);
  });

  test("with the tombstone and no or an undecryptable session cookie it clears four cookies and calls nothing", async () => {
    const jars: Record<string, string>[] = [{ [OUT]: "1" }, { [OUT]: "1", [SESSION]: "garbage" }];
    for (const cookies of jars) {
      const h = harness();
      const sent = await h.send("/auth/logout", { cookies });
      assert.deepEqual(sent.body, { cleared: true });
      assert.deepEqual(sent.cookies, [CLEAR.session, CLEAR.marker, CLEAR.try, CLEAR.out]);
      assert.equal(h.github.calls.length, 0);
    }
  });

  test("without the tombstone it changes no cookie and calls nothing", async () => {
    const h = harness();
    const { cookie } = await sessionFor({}, h.github);
    const sent = await h.send("/auth/logout", { cookies: { [SESSION]: cookie, [MARKER]: ATTEMPT, [TRY]: ATTEMPT } });
    assert.equal(sent.status, 200);
    assert.deepEqual(sent.body, { cleared: false });
    assert.deepEqual(sent.cookies, []);
    assert.equal(h.github.calls.length, 0);
  });

  test("the revocation's 204, 404, 5xx or timeout never changes the answer", async () => {
    const outcomes: ((signal?: AbortSignal | null) => Promise<Response> | Response)[] = [
      () => new Response(null, { status: 204 }),
      () => json({ message: "Not Found" }, 404),
      () => json({ message: "down" }, 500),
      (signal) => hang(signal),
      () => Promise.reject(new TypeError("network")),
      elsewhere,
    ];
    for (const outcome of outcomes) {
      const h = harness();
      const { cookie } = await sessionFor({}, h.github);
      h.github.revoke = (_, signal) => outcome(signal);
      const sent = await h.send("/auth/logout", { cookies: { [SESSION]: cookie, [OUT]: "1" } });
      assert.deepEqual(sent.body, { cleared: true });
      assert.deepEqual(sent.cookies, [CLEAR.session, CLEAR.marker, CLEAR.try, CLEAR.out]);
      const settled = await h.settle();
      assert.deepEqual(
        settled.map((result) => result.status),
        ["fulfilled"],
      );
      assert.equal(h.github.calls.length, 1);
      assert.deepEqual(h.github.unlisted, []);
    }
  });
});

describe("request checks", () => {
  const ROUTES = ["/auth/exchange", "/auth/session", "/auth/logout"] as const;

  test("a missing, null or foreign Origin, a non-JSON body, another method or another host change nothing", async () => {
    for (const tombstone of [false, true]) {
      for (const path of ROUTES) {
        const h = harness();
        const { cookie } = await sessionFor({ access_exp: T0S + 10 }, h.github);
        const cookies = { [SESSION]: cookie, [TRY]: ATTEMPT, [MARKER]: ATTEMPT, ...(tombstone ? { [OUT]: "1" } : {}) };
        const body = exchangeBody();
        const cases: [Parameters<typeof h.send>[1], number][] = [
          [{ origin: null }, 403],
          [{ origin: "null" }, 403],
          [{ origin: "https://evil.example" }, 403],
          [{ origin: "https://sosie.page.evil.example" }, 403],
          [{ contentType: "text/plain" }, 403],
          [{ contentType: "application/x-www-form-urlencoded", raw: new URLSearchParams(body as Record<string, string>).toString() }, 403],
          [{ contentType: "multipart/form-data; boundary=x" }, 403],
          [{ raw: "[]" }, 403],
          [{ raw: "null" }, 403],
          [{ raw: "{" }, 403],
          [{ raw: JSON.stringify({ ...body, pad: "x".repeat(5000) }) }, 403],
          [{ method: "GET" }, 405],
          [{ method: "DELETE" }, 405],
          [{ method: "PUT" }, 405],
          [{ host: "https://abcd1234.sosie-2zn.pages.dev" }, 421],
          [{ host: "http://sosie.page" }, 421],
        ];
        for (const [init, status] of cases) {
          const sent = await h.send(path, { body, cookies, ...init });
          assert.equal(sent.status, status, `${path} ${JSON.stringify(init)}`);
          assert.deepEqual(sent.cookies, []);
          const text = await sent.response.text();
          assert.equal(/ghu_|ghr_/.test(text), false);
        }
        assert.equal(h.github.calls.length, 0);
      }
    }
  });

  test("a streamed body without Content-Length stops being read past 4096 bytes", async () => {
    const h = harness();
    let pulled = 0;
    const stream = new ReadableStream<Uint8Array>({
      pull(controller) {
        pulled += 1024;
        controller.enqueue(new TextEncoder().encode(" ".repeat(1024)));
        if (pulled >= 1 << 20) controller.close();
      },
    });
    const sent = await h.send("/auth/logout", { stream, cookies: { [OUT]: "1" } });
    assert.equal(sent.status, 403);
    assert.deepEqual(sent.cookies, []);
    assert.ok(pulled <= 8192, `read ${pulled} bytes`);
    const exact = await h.send("/auth/logout", { raw: `{}${" ".repeat(4094)}`, cookies: { [OUT]: "1" } });
    assert.deepEqual(exact.body, { cleared: true });
    const invalid = await h.send("/auth/logout", { stream: new Blob([new Uint8Array([0x7b, 0xff, 0x7d])]).stream(), cookies: { [OUT]: "1" } });
    assert.equal(invalid.status, 403);
  });

  test("no answer sets sosie_try or sosie_out, and only a logout with the tombstone clears them", async () => {
    const h = harness();
    const { cookie } = await sessionFor({ access_exp: T0S + 10 }, h.github);
    const jars: Record<string, string>[] = [{}, trying(), { ...trying(), [OUT]: "1" }, { [SESSION]: cookie }, { [SESSION]: cookie, [OUT]: "1" }, { [SESSION]: "bad" }];
    const touched: string[] = [];
    for (const cookies of jars) {
      for (const path of ["/auth/exchange", "/auth/session", "/auth/logout", "/auth/config", "/auth/health", "/auth/nope"]) {
        const sent = await h.send(path, { body: exchangeBody(), cookies });
        for (const line of sent.cookies.filter((line) => line.startsWith(`${TRY}=`) || line.startsWith(`${OUT}=`))) {
          assert.match(line, /^sosie_(try|out)=; Max-Age=0;/);
          touched.push(`${path} ${OUT in cookies}`);
        }
      }
    }
    assert.deepEqual([...new Set(touched)], ["/auth/logout true"]);
  });

  test("a worker without secrets refuses exchange and session but a logout still clears", async () => {
    const h = harness({ env: { GITHUB_CLIENT_SECRET: undefined } });
    assert.equal((await h.send("/auth/exchange", { body: exchangeBody(), cookies: trying() })).status, 503);
    assert.equal((await h.send("/auth/session", { cookies: { [SESSION]: "x" } })).status, 503);
    const out = await h.send("/auth/logout", { cookies: { [OUT]: "1", [SESSION]: "x" } });
    assert.deepEqual(out.body, { cleared: true });
    assert.equal(h.github.calls.length, 0);
  });
});
