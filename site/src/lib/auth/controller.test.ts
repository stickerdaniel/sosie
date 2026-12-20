import assert from "node:assert/strict";
import { test } from "bun:test";
import { createController, type Deps, returnPath, withoutOAuth } from "./controller.ts";
import type { Jar, Seen } from "./jar.ts";
import type { Locks } from "./lock.ts";
import type { Route, Sent } from "./request.ts";

type Call = { route: Route; body: Record<string, unknown> | undefined; answer(sent: Sent, apply?: () => void): void };

class FakeLocks implements Locks {
  #queue: Array<() => void> = [];
  #held = false;
  get held(): boolean {
    return this.#held;
  }
  hold(): () => void {
    this.#held = true;
    return () => this.#next();
  }
  #next() {
    const next = this.#queue.shift();
    if (next) next();
    else this.#held = false;
  }
  request = (async (_name: string, options: LockOptions, callback: (lock: Lock | null) => unknown) => {
    await new Promise<void>((granted, refused) => {
      const go = () => granted();
      if (!this.#held) {
        this.#held = true;
        go();
        return;
      }
      this.#queue.push(go);
      options.signal?.addEventListener("abort", () => {
        const at = this.#queue.indexOf(go);
        if (at >= 0) this.#queue.splice(at, 1);
        refused(new DOMException("aborted", "AbortError"));
      });
    });
    try {
      return await callback(null);
    } finally {
      this.#next();
    }
  }) as Locks["request"];
}

function harness(cookies: Partial<Seen> = {}) {
  const jar: Seen & { writes: string[] } = { marker: cookies.marker, out: cookies.out ?? false, attempt: cookies.attempt, writes: [] };
  const fakeJar: Jar = {
    read: () => ({ marker: jar.marker, out: jar.out, attempt: jar.attempt }),
    writeOut: () => {
      jar.out = true;
      jar.writes.push("out");
    },
    writeTry: (attempt) => {
      jar.attempt = attempt;
      jar.writes.push("try");
    },
    forget: () => {
      jar.attempt = undefined;
      jar.marker = undefined;
    },
  };
  const calls: Call[] = [];
  const waiters: Array<() => void> = [];
  const locks = new FakeLocks();
  const posted: number[] = [];
  let heard: (() => void) | undefined;
  const store = new Map<string, string>();
  const deps: Deps = {
    jar: fakeJar,
    locks,
    sender: (life) => (route, body) =>
      new Promise<Sent>((resolve) => {
        life.addEventListener("abort", () => resolve({ kind: "none", why: "pagehide" }));
        calls.push({
          route,
          body,
          answer: (sent, apply) => {
            apply?.();
            resolve(sent);
          },
        });
        for (const waiter of waiters.splice(0)) waiter();
      }),
    storage: () => ({ getItem: (key: string) => store.get(key) ?? null, setItem: (key: string, value: string) => void store.set(key, value), removeItem: (key: string) => void store.delete(key) }) as Storage,
    random: (bytes) => new Uint8Array(bytes).fill(7),
    digest: async () => new ArrayBuffer(32),
    hash: async (token) => token.slice(0, 16).padEnd(16, "0"),
    channel: { post: () => void posted.push(locks.held ? 1 : 0), listen: (handler) => (heard = handler) },
    places: { origin: "https://sosie.page", here: () => new URL("https://sosie.page/"), replace: () => undefined, rewrite: () => undefined, assign: () => undefined },
    now: () => 1_800_000_000_000,
    waitMs: 50,
  };
  const controller = createController(deps);
  let consumed = 0;
  const nextCall = async (): Promise<Call> => {
    const index = consumed++;
    while (calls.length <= index) await new Promise<void>((resolve) => waiters.push(resolve));
    return calls[index]!;
  };
  const idle = async () => {
    for (let round = 0; round < 50; round += 1) await new Promise((resolve) => setTimeout(resolve, 2));
  };
  const settled = async () => {
    do await idle();
    while (controller.view().busy);
  };
  return { controller, jar, calls, nextCall, idle, settled, locks, posted, deps, message: () => heard?.() };
}

const ok = (body: unknown, status = 200): Sent => ({ kind: "answer", status, body });
const SID = "a".repeat(32);
const OTHER = "b".repeat(32);
const grant = (sid = SID, token = "ghu_token_one_0001") => ({ token, expiresAt: 1_800_000_000_000 + 8 * 3600_000, id: 42, login: "octocat", sid });

test("a visitor without marker or tombstone sends no /auth request", async () => {
  const h = harness();
  h.controller.start();
  for (let index = 0; index < 3; index += 1) h.message();
  await h.idle();
  assert.equal(h.calls.length, 0);
  assert.equal(h.controller.view().tab.kind, "anon");
});

test("a marker restores with one locked /auth/session and installs the grant", async () => {
  const h = harness({ marker: SID });
  h.controller.start();
  const call = await h.nextCall();
  assert.equal(call.route, "/auth/session");
  call.answer(ok(grant()));
  await h.idle();
  assert.equal(h.controller.view().tab.kind, "signed-in");
  assert.equal(h.calls.length, 1);
});

test("a failed settle is terminal: one logout, then none for messages and submits until Retry", async () => {
  const h = harness({ marker: SID, out: true });
  h.controller.start();
  (await h.nextCall()).answer(ok({ error: "unavailable" }, 503));
  await h.idle();
  for (let index = 0; index < 5; index += 1) h.message();
  await h.controller.gate();
  await h.idle();
  assert.equal(h.calls.length, 1);
  assert.equal(h.controller.view().out, "unconfirmed");
  h.controller.retry();
  const second = await h.nextCall();
  assert.equal(second.route, "/auth/logout");
  second.answer(ok({ cleared: true }), () => (h.jar.out = false));
  await h.idle();
  assert.equal(h.controller.view().out, "confirmed");
  assert.equal(h.calls.length, 2);
});

test("a positive answer that leaves the tombstone allows exactly one follow-up settle (P45-02)", async () => {
  const h = harness({ out: true });
  h.controller.start();
  (await h.nextCall()).answer(ok({ cleared: true }));
  (await h.nextCall()).answer(ok({ cleared: true }));
  await h.settled();
  for (let index = 0; index < 3; index += 1) h.message();
  await h.settled();
  assert.deepEqual(h.calls.map((call) => call.route), ["/auth/logout", "/auth/logout"]);
  assert.equal(h.controller.view().out, "unconfirmed");
});

test("a positive answer whose tombstone leaves the jar a moment later confirms with one logout", async () => {
  const h = harness({ marker: SID });
  h.controller.signOut();
  (await h.nextCall()).answer(ok({ cleared: true }), () => setTimeout(() => (h.jar.out = false), 15));
  await h.idle();
  assert.deepEqual(h.calls.map((call) => call.route), ["/auth/logout"]);
  assert.equal(h.controller.view().out, "confirmed");
});

test("a tombstone that stays after a positive answer frees the lock within a second while timers fire late", async () => {
  const realTimeout = globalThis.setTimeout;
  globalThis.setTimeout = ((handler: () => void, ms?: number) => realTimeout(handler, Math.max(ms ?? 0, 200))) as typeof setTimeout;
  try {
    const h = harness({ marker: SID });
    h.controller.signOut();
    const started = performance.now();
    (await h.nextCall()).answer(ok({ cleared: true }));
    await h.nextCall();
    assert.ok(performance.now() - started < 3_000, `the follow-up logout waited ${Math.round(performance.now() - started)} ms`);
  } finally {
    globalThis.setTimeout = realTimeout;
  }
}, 30_000);

test("a vanished tombstone with no valid answer ends unknown, never confirmed (P42-02)", async () => {
  const h = harness({ marker: SID, out: true });
  h.controller.signOut();
  (await h.nextCall()).answer({ kind: "none", why: "network" }, () => (h.jar.out = false));
  await h.idle();
  assert.equal(h.controller.view().out, "unknown");
});

test("a settle waiter whose tombstone vanishes ends unknown after its lock timeout and sends nothing (P45-01)", async () => {
  const h = harness({ marker: SID });
  const release = h.locks.hold();
  h.controller.signOut();
  await new Promise((resolve) => setTimeout(resolve, 5));
  h.jar.out = false;
  await new Promise((resolve) => setTimeout(resolve, 120));
  await h.idle();
  const view = h.controller.view();
  assert.equal(h.calls.length, 0);
  assert.equal(view.busy, false);
  assert.equal(view.out, "unknown");
  release();
});

test("an install fence drops a 200 that arrives after the marker changed", async () => {
  const h = harness({ marker: SID });
  h.controller.start();
  const call = await h.nextCall();
  h.jar.out = true;
  call.answer(ok(grant()));
  await h.idle();
  assert.notEqual(h.controller.view().tab.kind, "signed-in");
});

test("pagehide then a persisted pageshow during a held restore runs one reconcile of the new generation (P44-02)", async () => {
  const h = harness({ marker: SID });
  h.controller.start();
  const held = await h.nextCall();
  h.controller.pagehide();
  h.controller.pageshow(true);
  held.answer(ok(grant()));
  const fresh = await h.nextCall();
  assert.equal(fresh.route, "/auth/session");
  fresh.answer(ok(grant()));
  await h.idle();
  const view = h.controller.view();
  assert.equal(view.tab.kind, "signed-in");
  assert.equal(view.busy, false);
});

test("a rejected bearer stores its hash and the next /auth/session carries it", async () => {
  const h = harness({ marker: SID });
  h.controller.start();
  (await h.nextCall()).answer(ok(grant()));
  await h.idle();
  await h.controller.rejected("ghu_token_one_0001");
  const call = await h.nextCall();
  assert.deepEqual(call.body, { rejected: "ghu_token_one_00" });
  call.answer(ok(grant(SID, "ghu_token_one_0001")));
  await h.idle();
  assert.notEqual(h.controller.view().tab.kind, "signed-in");
});

test("a signed-in browser never starts a sign-in (rule 4)", async () => {
  const h = harness({ marker: OTHER });
  let assigned = 0;
  h.deps.places.assign = () => void (assigned += 1);
  h.controller.signIn();
  (await h.nextCall()).answer(ok({ origin: "https://sosie.page", authorize: "https://github.com/login/oauth/authorize", clientId: "Ov23liTEST000000001" }));
  await h.idle();
  assert.equal(assigned, 0);
  assert.equal(h.jar.writes.includes("try"), false);
});

test("a start with a tombstone at the admission read settles again and does not navigate", async () => {
  const h = harness();
  let assigned = 0;
  h.deps.places.assign = () => void (assigned += 1);
  const realTry = h.deps.jar.writeTry;
  h.deps.jar.writeTry = (attempt) => {
    realTry(attempt);
    h.jar.out = true;
  };
  h.controller.signIn();
  (await h.nextCall()).answer(ok({ origin: "https://sosie.page", authorize: "https://github.com/login/oauth/authorize", clientId: "Ov23liTEST000000001" }));
  const logout = await h.nextCall();
  assert.equal(logout.route, "/auth/logout");
  logout.answer(ok({ cleared: true }), () => {
    h.jar.out = false;
    h.jar.attempt = undefined;
  });
  await h.idle();
  assert.equal(assigned, 0);
  assert.equal(h.controller.view().out, "confirmed");
});

test("a landing whose marker shows after the exchange answer restores and signs in", async () => {
  const h = harness();
  const attempt = "c".repeat(32);
  h.deps.storage().setItem("sosie-attempt", JSON.stringify({ a: attempt, verifier: "v".repeat(43), return: "/" }));
  h.deps.places.here = () => new URL(`https://sosie.page/?code=granted&state=${attempt}`);
  h.controller.start();
  const exchange = await h.nextCall();
  assert.equal(exchange.route, "/auth/exchange");
  exchange.answer(ok({ ok: true }));
  setTimeout(() => (h.jar.marker = SID), 20);
  await h.idle();
  assert.deepEqual(h.calls.map((call) => call.route), ["/auth/exchange", "/auth/session"]);
  (await h.nextCall()).answer(ok(grant()));
  await h.idle();
  assert.equal(h.controller.view().tab.kind, "signed-in");
});

test("the landing helpers keep the nested url and refuse foreign returns", () => {
  const url = new URL("https://sosie.page/?url=https%3A%2F%2Fgithub.com%2Fo%2Fr%2Fpull%2F1%3Fcode%3Dx%23discussion_r1&code=c&state=s&error_uri=e");
  assert.equal(withoutOAuth(url).search, "?url=https%3A%2F%2Fgithub.com%2Fo%2Fr%2Fpull%2F1%3Fcode%3Dx%23discussion_r1");
  for (const raw of ["//evil.example/", "https://evil.example/", "/auth/session", "/\\evil"]) assert.equal(returnPath(raw, "https://sosie.page"), "/");
  assert.equal(returnPath("/about?x=1", "https://sosie.page"), "/about?x=1");
});

test("a sign-out click tells other tabs only once its own lock hold has started", async () => {
  const h = harness({ marker: SID });
  h.controller.start();
  (await h.nextCall()).answer(ok(grant()));
  await h.idle();
  h.posted.length = 0;
  h.controller.signOut();
  const logout = await h.nextCall();
  assert.equal(logout.route, "/auth/logout");
  assert.deepEqual(h.posted, [1]);
  logout.answer(ok({ cleared: true }), () => {
    h.jar.out = false;
    h.jar.marker = undefined;
  });
  await h.idle();
  assert.equal(h.controller.view().out, "confirmed");
});

test("a submit that waited through an operation passes once the follow-up reconcile starts nothing", async () => {
  const h = harness({ marker: SID });
  h.controller.start();
  const restore = await h.nextCall();
  h.jar.marker = OTHER;
  const admitted = h.controller.gate();
  h.jar.marker = SID;
  restore.answer(ok(grant()));
  const result = await Promise.race([admitted, new Promise<"stuck">((resolve) => setTimeout(() => resolve("stuck"), 300))]);
  assert.deepEqual(result, { kind: "auth", token: grant().token, sid: SID, id: 42 });
});

test("while another tab holds the lock, a sign-out click tells other tabs only when its own hold starts", async () => {
  const h = harness({ marker: SID });
  h.controller.start();
  (await h.nextCall()).answer(ok(grant()));
  await h.idle();
  h.posted.length = 0;
  const release = h.locks.hold();
  h.controller.signOut();
  await new Promise((resolve) => setTimeout(resolve, 10));
  assert.deepEqual(h.posted, []);
  release();
  const logout = await h.nextCall();
  assert.equal(logout.route, "/auth/logout");
  assert.deepEqual(h.posted, [1]);
});
