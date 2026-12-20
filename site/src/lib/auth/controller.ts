import type { Jar, Seen } from "./jar.ts";
import { holder, type Locks } from "./lock.ts";
import type { Send, Sent } from "./request.ts";

export type Grant = { token: string; expiresAt: number; id: number; login: string; sid: string };

export type Tab =
  | { kind: "anon" }
  | { kind: "restoring"; sid: string }
  | ({ kind: "signed-in" } & Grant)
  | { kind: "unavailable"; sid: string };

export type Out = "none" | "clicked" | "confirmed" | "unconfirmed" | "unknown";

export type Notice =
  | "expired"
  | "cancelled"
  | "incomplete"
  | "replaced"
  | "busy"
  | "unavailable-here"
  | "unavailable-browser"
  | "no-locks"
  | "changed";

export type View = { tab: Tab; out: Out; notice: Notice | undefined; busy: boolean };

export type Admit = { kind: "auth"; token: string; sid: string; id: number } | { kind: "anon" } | { kind: "refused"; notice: "changed" | "unavailable" };

export type Settle = "idle" | "confirmed" | "unconfirmed" | "unknown";

type HoldEnd<T> = { kind: "cancelled" } | { kind: "timeout" } | { kind: "ran"; settle: Settle; value: T | undefined; sent: boolean };

export type Attempt = { a: string; verifier: string; return: string };

export interface Places {
  origin: string;
  here(): URL;
  replace(url: string): void;
  rewrite(url: string): void;
  assign(url: string): void;
}

export type Deps = {
  jar: Jar;
  locks: Locks | undefined;
  sender: (life: AbortSignal) => Send;
  storage: () => Storage;
  random: (bytes: number) => Uint8Array;
  digest: (data: Uint8Array<ArrayBuffer>) => Promise<ArrayBuffer>;
  hash: (token: string) => Promise<string>;
  channel: { post(): void; listen(handler: () => void): void } | undefined;
  places: Places;
  now: () => number;
  waitMs?: number;
};

const ATTEMPT_KEY = "sosie-attempt";
const OAUTH = ["code", "state", "error", "error_description", "error_uri"] as const;
const FRESH_MS = 300_000;
const USABLE_MS = 60_000;
const SHOWN_MS = 1_000;
const SHOWN_POLL_MS = 10;

const hex = (bytes: Uint8Array) => [...bytes].map((byte) => byte.toString(16).padStart(2, "0")).join("");
const base64url = (bytes: Uint8Array) => btoa(String.fromCharCode(...bytes)).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
const object = (body: unknown): Record<string, unknown> | undefined => (typeof body === "object" && body !== null && !Array.isArray(body) ? (body as Record<string, unknown>) : undefined);
const exchanged = (answer: Sent | undefined) => answer?.kind === "answer" && answer.status === 200 && object(answer.body)?.ok === true;

function grantOf(body: unknown): Grant | undefined {
  const value = object(body);
  if (!value) return undefined;
  const { token, expiresAt, id, login, sid } = value;
  if (typeof token !== "string" || !token || typeof expiresAt !== "number" || !Number.isSafeInteger(id) || (id as number) <= 0) return undefined;
  if (typeof login !== "string" || !login || typeof sid !== "string" || !/^[0-9a-f]{32}$/.test(sid)) return undefined;
  return { token, expiresAt, id: id as number, login, sid };
}

function attemptOf(text: string | null): Attempt | undefined {
  if (text === null) return undefined;
  try {
    const value = object(JSON.parse(text));
    if (!value || typeof value.a !== "string" || !/^[0-9a-f]{32}$/.test(value.a)) return undefined;
    if (typeof value.verifier !== "string" || !/^[A-Za-z0-9_-]{43}$/.test(value.verifier) || typeof value.return !== "string") return undefined;
    return { a: value.a, verifier: value.verifier, return: value.return };
  } catch {
    return undefined;
  }
}

export function returnPath(raw: string, origin: string): string {
  if (raw.includes("\\") || raw.startsWith("//")) return "/";
  try {
    const url = new URL(raw, origin);
    return url.origin === origin && !url.pathname.startsWith("/auth") ? `${url.pathname}${url.search}` : "/";
  } catch {
    return "/";
  }
}

export function withoutOAuth(url: URL): URL {
  const clean = new URL(url);
  for (const name of OAUTH) clean.searchParams.delete(name);
  return clean;
}

export function createController(deps: Deps) {
  let tab: Tab = { kind: "anon" };
  let out: Out = "none";
  let notice: Notice | undefined;
  let busy = false;
  let again = false;
  let returned = false;
  let away = false;
  let settleFailed = false;
  let followedUp = false;
  let rejectedHash: string | undefined;
  let lifeGeneration = 0;
  let authGeneration = 0;
  let life = new AbortController();
  let waiting: { resolve(admit: Admit): void; anon: boolean } | undefined;
  let announce = false;
  const listeners = new Set<(view: View) => void>();
  const identityListeners = new Set<(tab: Tab) => void>();

  const view = (): View => ({ tab, out, notice, busy });
  const render = () => {
    for (const listener of listeners) listener(view());
  };
  const send = (route: Parameters<Send>[0], body?: Record<string, unknown>) => deps.sender(life.signal)(route, body);
  const changed = () => {
    authGeneration += 1;
    for (const listener of identityListeners) listener(tab);
  };

  function localSignOut(): void {
    if (tab.kind === "anon") return;
    tab = { kind: "anon" };
    changed();
  }

  function install(grant: Grant): void {
    tab = { kind: "signed-in", ...grant };
    if (out === "confirmed") out = "none";
    else if (out === "clicked" || out === "unconfirmed") out = "unknown";
    changed();
  }

  async function settle(): Promise<{ settle: Settle; sent: boolean }> {
    const seen = deps.jar.read();
    if (!seen.out) {
      if (out === "clicked" || out === "unconfirmed") out = "unknown";
      return { settle: "idle", sent: false };
    }
    if (out === "confirmed") out = "none";
    if (settleFailed) return { settle: "unconfirmed", sent: false };
    let answer: Sent;
    try {
      deps.jar.forget();
      answer = await send("/auth/logout", {});
    } catch {
      answer = { kind: "none", why: "network" };
    }
    const positive = answer.kind === "answer" && answer.status === 200 && object(answer.body)?.cleared === true;
    if (positive) await shown((seen) => !seen.out);
    let after: Seen;
    try {
      after = deps.jar.read();
    } catch {
      after = { marker: undefined, out: true, attempt: undefined };
    }
    let result: Settle;
    if (positive && !after.out && !after.marker && !after.attempt) {
      followedUp = false;
      result = "confirmed";
    } else if (after.out) {
      if (!positive) settleFailed = true;
      else if (!followedUp) {
        followedUp = true;
        again = true;
      } else settleFailed = true;
      result = "unconfirmed";
    } else result = "unknown";
    out = result;
    return { settle: result, sent: true };
  }

  async function hold<T>(generation: number, payload: (sent: () => void) => Promise<T | undefined>): Promise<HoldEnd<T>> {
    if (!deps.locks) return { kind: "timeout" };
    let sent = false;
    const held = await holder(deps.locks, life.signal, deps.waitMs)(async (): Promise<HoldEnd<T>> => {
      if (announce) {
        announce = false;
        deps.channel?.post();
      }
      if (generation !== lifeGeneration) return { kind: "cancelled" };
      const first = await settle();
      sent ||= first.sent;
      if (generation !== lifeGeneration) return { kind: "cancelled" };
      if (first.settle === "unconfirmed" || first.settle === "unknown") return { kind: "ran", settle: first.settle, value: undefined, sent };
      try {
        const value = await payload(() => (sent = true));
        return { kind: "ran", settle: first.settle, value, sent };
      } catch {
        return { kind: "ran", settle: first.settle, value: undefined, sent };
      }
    }).catch(() => ({ kind: "ran", value: { kind: "cancelled" } as HoldEnd<T> }) as const);
    if (sent || announce) deps.channel?.post();
    announce = false;
    if (held.kind === "ran") return held.value.kind === "cancelled" || generation !== lifeGeneration ? { kind: "cancelled" } : held.value;
    if (held.kind === "cancelled" || generation !== lifeGeneration) return { kind: "cancelled" };
    again = true;
    if (deps.jar.read().out) {
      settleFailed = true;
      if (out !== "confirmed") out = "unconfirmed";
      localSignOut();
    }
    return { kind: "timeout" };
  }

  async function operation(work: (generation: number) => Promise<void>): Promise<void> {
    busy = true;
    render();
    try {
      await work(lifeGeneration);
    } finally {
      busy = false;
      if (again && !away) {
        again = false;
        reconcile();
      }
      if (!busy && !again && waiting) passWaiting();
      render();
    }
  }

  async function restorePayload(generation: number, expected: string, markSent: () => void): Promise<"done"> {
    let marker = deps.jar.read().marker;
    if (!marker) {
      localSignOut();
      return "done";
    }
    if (marker !== expected) tab = { kind: "restoring", sid: marker };
    const captured = authGeneration;
    markSent();
    const answer = await send("/auth/session", rejectedHash ? { rejected: rejectedHash } : {});
    if (generation !== lifeGeneration) return "done";
    if (answer.kind === "none" && answer.why === "pagehide") {
      tab = { kind: "anon" };
      return "done";
    }
    if (answer.kind === "answer" && answer.status === 200) {
      const grant = grantOf(answer.body);
      const seen = deps.jar.read();
      marker = seen.marker;
      const hash = grant ? await deps.hash(grant.token) : undefined;
      if (grant && captured === authGeneration && marker === grant.sid && !seen.out && hash !== rejectedHash) {
        rejectedHash = undefined;
        install(grant);
        return "done";
      }
      if (grant) {
        localSignOut();
        tab = { kind: "anon" };
        again = true;
        return "done";
      }
    }
    if (answer.kind === "answer" && answer.status === 401 && object(answer.body)?.signedIn === false) {
      rejectedHash = undefined;
      if (object(answer.body)?.reason === "expired") notice = "expired";
      localSignOut();
      return "done";
    }
    keepOrUnavailable(marker ?? expected);
    return "done";
  }

  async function shown(done: (seen: Seen) => boolean): Promise<void> {
    for (const deadline = performance.now() + SHOWN_MS; performance.now() < deadline; ) {
      try {
        if (done(deps.jar.read())) return;
      } catch {
        return;
      }
      await new Promise((resolve) => setTimeout(resolve, SHOWN_POLL_MS));
    }
  }

  function keepOrUnavailable(sid: string): void {
    if (tab.kind === "signed-in" && !rejectedHash && tab.expiresAt - deps.now() > USABLE_MS) return;
    if (tab.kind === "signed-in") changed();
    tab = { kind: "unavailable", sid };
  }

  function restore(sid: string): void {
    if (busy) {
      again = true;
      return;
    }
    if (tab.kind !== "signed-in") tab = { kind: "restoring", sid };
    void operation(async (generation) => {
      const end = await hold(generation, (markSent) => restorePayload(generation, sid, markSent));
      if (end.kind === "cancelled") {
        if (tab.kind === "restoring") tab = { kind: "anon" };
        return;
      }
      if (end.kind === "timeout") {
        if (deps.jar.read().out) localSignOut();
        else keepOrUnavailable(sid);
        return;
      }
      if (end.settle === "unconfirmed" || end.settle === "unknown") {
        localSignOut();
        tab = { kind: "anon" };
      }
    });
  }

  function settleOnly(): void {
    void operation(async (generation) => {
      await hold(generation, async () => {
        if (deps.jar.read().marker) again = true;
        return undefined;
      });
    });
  }

  function reconcile(): void {
    if (!deps.locks) {
      const seen = deps.jar.read();
      if (seen.marker || seen.out) notice = "no-locks";
      render();
      return;
    }
    const seen = deps.jar.read();
    if (seen.out) {
      localSignOut();
      if (out === "confirmed") out = "none";
      if (busy) again = true;
      else if (!settleFailed) settleOnly();
      render();
      return;
    }
    settleFailed = false;
    followedUp = false;
    if (!busy && (out === "clicked" || out === "unconfirmed")) out = "unknown";
    if (!seen.marker) {
      localSignOut();
      render();
      return;
    }
    if ((tab.kind === "signed-in" || tab.kind === "restoring") && tab.sid === seen.marker) return render();
    if (tab.kind === "unavailable" && tab.sid === seen.marker) return render();
    if (busy) {
      again = true;
      return render();
    }
    if (tab.kind === "signed-in") localSignOut();
    restore(seen.marker);
    render();
  }

  function signOut(): void {
    deps.jar.writeOut();
    settleFailed = false;
    followedUp = false;
    out = "clicked";
    notice = undefined;
    localSignOut();
    announce = true;
    reconcile();
  }

  function retry(): void {
    if (busy) return;
    settleFailed = false;
    followedUp = false;
    notice = undefined;
    if (tab.kind === "unavailable") {
      restore(tab.sid);
      return;
    }
    reconcile();
  }

  function storageWorks(): boolean {
    try {
      const storage = deps.storage();
      storage.setItem("sosie-probe", "1");
      const back = storage.getItem("sosie-probe");
      storage.removeItem("sosie-probe");
      return back === "1";
    } catch {
      return false;
    }
  }

  function removeAttempt(): void {
    try {
      deps.storage().removeItem(ATTEMPT_KEY);
    } catch {
      return;
    }
  }

  async function config(): Promise<{ origin: string; authorize: URL; clientId: string } | undefined> {
    const answer = await send("/auth/config");
    const body = answer.kind === "answer" && answer.status === 200 ? object(answer.body) : undefined;
    if (!body || body.origin !== deps.places.origin || typeof body.authorize !== "string" || typeof body.clientId !== "string") return undefined;
    try {
      const authorize = new URL(body.authorize);
      return authorize.protocol === "https:" ? { origin: body.origin, authorize, clientId: body.clientId } : undefined;
    } catch {
      return undefined;
    }
  }

  function signIn(): void {
    if (busy || !deps.locks) return;
    settleFailed = false;
    followedUp = false;
    notice = undefined;
    void operation(async (generation) => {
      const found = await config();
      if (generation !== lifeGeneration) return;
      if (!found) {
        notice = "unavailable-here";
        return;
      }
      const a = hex(deps.random(16));
      const verifier = base64url(deps.random(32));
      const challenge = base64url(new Uint8Array(await deps.digest(new TextEncoder().encode(verifier))));
      const here = withoutOAuth(deps.places.here());
      const record: Attempt = { a, verifier, return: `${here.pathname}${here.search}` };
      let target: string | undefined;
      const end = await hold(generation, async (markSent) => {
        const seen = deps.jar.read();
        if (seen.marker) {
          again = true;
          return undefined;
        }
        try {
          deps.storage().setItem(ATTEMPT_KEY, JSON.stringify(record));
          if (deps.storage().getItem(ATTEMPT_KEY) !== JSON.stringify(record)) throw new Error("storage");
        } catch {
          removeAttempt();
          notice = "unavailable-browser";
          return undefined;
        }
        deps.jar.writeTry(a);
        const admitted = deps.jar.read();
        if (admitted.attempt !== a) {
          removeAttempt();
          notice = "unavailable-browser";
          return undefined;
        }
        if (admitted.out) {
          if (out === "confirmed") out = "none";
          const second = await settle();
          if (second.sent) markSent();
          removeAttempt();
          return undefined;
        }
        const url = new URL(found.authorize);
        url.search = new URLSearchParams({
          client_id: found.clientId,
          redirect_uri: `${found.origin}/`,
          scope: "",
          state: a,
          code_challenge: challenge,
          code_challenge_method: "S256",
          allow_signup: "false",
        }).toString();
        return url.href;
      });
      if (end.kind === "timeout") {
        if (!deps.jar.read().out) notice = "busy";
        return;
      }
      if (end.kind !== "ran" || generation !== lifeGeneration) return;
      target = end.value;
      if (!target) return;
      try {
        deps.places.assign(target);
      } catch {
        removeAttempt();
        notice = "unavailable-here";
      }
    });
  }

  function landing(): void {
    const address = deps.places.here();
    const params = address.searchParams;
    if (!params.has("code") && !params.has("state")) return;
    const states = params.getAll("state");
    const codes = params.getAll("code");
    const errors = params.getAll("error");
    deps.places.rewrite(withoutOAuth(address).href);
    let record: Attempt | undefined;
    try {
      const storage = deps.storage();
      const text = storage.getItem(ATTEMPT_KEY);
      record = attemptOf(text);
      if (text !== null && !record) storage.removeItem(ATTEMPT_KEY);
    } catch {
      return;
    }
    if (!record || states.length !== 1 || states[0] !== record.a) return;
    removeAttempt();
    const withCode = codes.length === 1 && codes[0] !== "" && errors.length === 0;
    const withError = errors.length === 1 && codes.length === 0;
    if (!withCode && !withError) {
      notice = "incomplete";
      return;
    }
    const target = returnPath(record.return, deps.places.origin);
    const current = withoutOAuth(address);
    const moved = new URL(target, deps.places.origin).pathname !== current.pathname;
    if (!moved) deps.places.rewrite(target);
    if (withError) {
      notice = "cancelled";
      if (moved) deps.places.replace(target);
      return;
    }
    const attempt = record;
    returned = true;
    void operation(async (generation) => {
      let answer: Sent | undefined;
      const end = await hold(generation, async (markSent) => {
        markSent();
        answer = await send("/auth/exchange", { code: codes[0], verifier: attempt.verifier, attempt: attempt.a });
        if (exchanged(answer)) await shown((seen) => Boolean(seen.marker));
        return answer;
      });
      if (end.kind === "cancelled") return;
      if (end.kind === "timeout") {
        if (!deps.jar.read().out) notice = "incomplete";
        return;
      }
      if (end.settle === "unconfirmed" || end.settle === "unknown") return;
      if (exchanged(answer)) {
        if (moved) {
          deps.places.replace(target);
          return;
        }
        const marker = deps.jar.read().marker;
        if (!marker) {
          notice = "incomplete";
          return;
        }
        if (generation === lifeGeneration) {
          tab = { kind: "restoring", sid: marker };
          const restored = await hold(generation, (markSent) => restorePayload(generation, marker, markSent));
          if (restored.kind !== "ran" && tab.kind === "restoring") tab = { kind: "anon" };
        }
        return;
      }
      if (answer?.kind === "answer" && answer.status === 409) notice = "replaced";
      else if (answer?.kind === "answer" && answer.status === 429) notice = "busy";
      else if (answer?.kind === "answer" && object(answer.body) !== undefined && answer.status !== 200) notice = "incomplete";
      else if (deps.jar.read().marker !== attempt.a) notice = "incomplete";
      else if (moved) deps.places.replace(target);
    });
  }

  function admitNow(anonAtArrival: boolean): Admit {
    if (tab.kind === "signed-in") {
      if (tab.expiresAt - deps.now() > USABLE_MS) return { kind: "auth", token: tab.token, sid: tab.sid, id: tab.id };
      return { kind: "refused", notice: "unavailable" };
    }
    if (tab.kind === "anon" && anonAtArrival) return { kind: "anon" };
    return { kind: "refused", notice: tab.kind === "unavailable" ? "unavailable" : "changed" };
  }

  function passWaiting(): void {
    const current = waiting;
    waiting = undefined;
    if (!current) return;
    reconcile();
    if (busy) current.resolve({ kind: "refused", notice: "changed" });
    else current.resolve(admitNow(current.anon));
  }

  function gate(): Promise<Admit> {
    reconcile();
    if (tab.kind === "signed-in" && tab.expiresAt - deps.now() < FRESH_MS) restore(tab.sid);
    else if (tab.kind === "unavailable") restore(tab.sid);
    if (!busy) return Promise.resolve(admitNow(true));
    waiting?.resolve({ kind: "refused", notice: "changed" });
    const anon = tab.kind === "anon";
    return new Promise((resolve) => (waiting = { resolve, anon }));
  }

  async function rejected(token: string): Promise<void> {
    rejectedHash = await deps.hash(token);
    if (tab.kind === "signed-in" && (await deps.hash(tab.token)) === rejectedHash) {
      const sid = tab.sid;
      tab = { kind: "anon" };
      changed();
      if (busy) again = true;
      else restore(sid);
    } else if (busy) again = true;
    else reconcile();
    render();
  }

  function stillCurrent(sid: string): boolean {
    const seen = deps.jar.read();
    return !seen.out && seen.marker === sid;
  }

  return {
    view,
    subscribe(listener: (view: View) => void) {
      listeners.add(listener);
      listener(view());
      return () => listeners.delete(listener);
    },
    onIdentity(listener: (tab: Tab) => void) {
      identityListeners.add(listener);
      return () => identityListeners.delete(listener);
    },
    get returned() {
      return returned;
    },
    get supported() {
      return deps.locks !== undefined;
    },
    canOffer(): boolean {
      return deps.locks !== undefined && tab.kind === "anon" && storageWorks();
    },
    start(): void {
      landing();
      reconcile();
      deps.channel?.listen(() => message());
    },
    signIn,
    signOut,
    retry,
    gate,
    rejected,
    stillCurrent,
    dismiss(): void {
      notice = undefined;
      render();
    },
    visible(): void {
      message();
    },
    pagehide(): void {
      away = true;
      lifeGeneration += 1;
      life.abort();
      life = new AbortController();
      if (tab.kind === "restoring") tab = { kind: "anon" };
      waiting = undefined;
    },
    pageshow(persisted: boolean): void {
      if (!persisted) return;
      away = false;
      settleFailed = false;
      followedUp = false;
      if (busy) again = true;
      else reconcile();
    },
  };

  function message(): void {
    if (deps.jar.read().out) localSignOut();
    if (busy) {
      again = true;
      render();
      return;
    }
    reconcile();
  }
}

export type Controller = ReturnType<typeof createController>;
