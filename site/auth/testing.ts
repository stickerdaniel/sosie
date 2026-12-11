import assert from "node:assert/strict";
import { createAuth, type Deps, type Env } from "./app.ts";
import { MARKER, OUT, SESSION, TRY } from "./cookies.ts";
import { open, rootKey, seal, type Session, tokenHash } from "./seal.ts";

export const ORIGIN = "https://sosie.page";
export const KEY = btoa(String.fromCharCode(...Array.from({ length: 32 }, (_, i) => (i * 37 + 11) & 255)));
export const ROOT = rootKey(KEY)!;
export const SECRET = "client-secret-0123456789abcdef";
export const CLIENT_ID = "Ov23liTESTCLIENT0001";
export const CSP = "default-src 'self'; frame-ancestors 'none'";
export const SHA = "0123456789abcdef0123456789abcdef01234567";
export const T0 = 1_800_000_000_000;
export const ATTEMPT = "0123456789abcdef0123456789abcdef";
export const OTHER = "fedcba9876543210fedcba9876543210";
export const CODE = "good-code";
export const VERIFIER = "v".repeat(43);
export const ACCESS_LIFE = 28_800;
export const REFRESH_LIFE = 15_897_600;

export const BUILD = {
  sha: SHA,
  clientId: CLIENT_ID,
  headers: [
    ["content-security-policy", CSP],
    ["referrer-policy", "no-referrer"],
    ["x-content-type-options", "nosniff"],
    ["strict-transport-security", "max-age=63072000; includeSubDomains"],
  ],
} as const;

export const ENV: Env = {
  ASSETS: { fetch: async () => new Response("static asset", { headers: { "Content-Type": "text/plain" } }) },
  GITHUB_CLIENT_SECRET: SECRET,
  AUTH_COOKIE_KEY: KEY,
};

export type Call = { url: URL; method: string; headers: Headers; body: string };

const TOKEN_URL = "https://github.com/login/oauth/access_token";
const API = "https://api.github.com";
const json = (body: unknown, status = 200, headers: Record<string, string> = {}) =>
  new Response(JSON.stringify(body), { status, headers: { "Content-Type": "application/json", ...headers } });

export const hang = (signal?: AbortSignal | null) =>
  new Promise<Response>((_, reject) => signal?.addEventListener("abort", () => reject(signal.reason ?? new Error("aborted"))));

type Handler = (call: Call, signal?: AbortSignal | null) => Response | Promise<Response>;

export class StubGitHub {
  readonly calls: Call[] = [];
  readonly unlisted: string[] = [];
  readonly liveRefresh = new Set<string>();
  readonly liveAccess = new Set<string>();
  token?: Handler;
  user?: Handler;
  revoke?: Handler;
  #serial = 0;

  issue(overrides: Record<string, unknown> = {}) {
    this.#serial += 1;
    const pair = { access_token: `ghu_access${this.#serial}`, refresh_token: `ghr_refresh${this.#serial}` };
    this.liveAccess.add(pair.access_token);
    this.liveRefresh.add(pair.refresh_token);
    return { ...pair, expires_in: ACCESS_LIFE, refresh_token_expires_in: REFRESH_LIFE, scope: "", token_type: "bearer", ...overrides };
  }

  #defaultToken: Handler = (call) => {
    const form = new URLSearchParams(call.body);
    if (form.get("client_id") !== CLIENT_ID || form.get("client_secret") !== SECRET) return json({ error: "incorrect_client_credentials" });
    if (form.get("grant_type") === "authorization_code") {
      const good = form.get("code") === CODE && form.get("code_verifier") === VERIFIER && form.get("redirect_uri") === `${ORIGIN}/`;
      return json(good ? this.issue() : { error: "bad_verification_code" });
    }
    const presented = form.get("refresh_token") ?? "";
    if (form.get("grant_type") !== "refresh_token" || !this.liveRefresh.delete(presented)) return json({ error: "bad_refresh_token" });
    return json(this.issue());
  };

  #defaultUser: Handler = (call) => {
    const token = call.headers.get("Authorization")?.replace(/^Bearer /, "") ?? "";
    return this.liveAccess.has(token) ? json({ id: 42, login: "octocat" }) : json({ message: "Bad credentials" }, 401);
  };

  fetch: typeof fetch = async (input, init) => {
    const request = new Request(input, init);
    const call: Call = { url: new URL(request.url), method: request.method, headers: request.headers, body: await request.text() };
    this.calls.push(call);
    const response = await this.#answer(call, init?.signal);
    const location = response.headers.get("Location");
    if (response.status >= 300 && response.status < 400 && location && request.redirect !== "manual") {
      return this.fetch(new URL(location, request.url), { method: call.method, headers: call.headers, body: call.body || undefined, signal: init?.signal });
    }
    return response;
  };

  #answer(call: Call, signal?: AbortSignal | null): Response | Promise<Response> {
    const url = call.url.href;
    if (url === TOKEN_URL && call.method === "POST") return (this.token ?? this.#defaultToken)(call, signal);
    if (url === `${API}/user` && call.method === "GET") return (this.user ?? this.#defaultUser)(call, signal);
    if (url === `${API}/applications/${CLIENT_ID}/token` && call.method === "DELETE") {
      return (this.revoke ?? (() => new Response(null, { status: 204 })))(call, signal);
    }
    this.unlisted.push(`${call.method} ${url}`);
    throw new Error(`unlisted request ${call.method} ${url}`);
  }

  get tokenCalls() {
    return this.calls.filter((call) => call.url.href === TOKEN_URL);
  }

  get revocations() {
    return this.calls.filter((call) => call.method === "DELETE").map((call) => (JSON.parse(call.body) as { access_token: string }).access_token);
  }
}

export type Sent = { response: Response; status: number; body: Record<string, unknown>; cookies: string[] };

export const STUBS: StubGitHub[] = [];

export function harness(options: { now?: number; admit?: Deps["admit"]; env?: Partial<Env> } = {}) {
  const github = new StubGitHub();
  STUBS.push(github);
  const waits: Promise<unknown>[] = [];
  const clock = { now: options.now ?? T0 };
  const auth = createAuth(BUILD, { fetch: github.fetch, now: () => clock.now, admit: options.admit ?? (async () => true), timeoutMs: 50 });
  const env: Env = { ...ENV, ...options.env };

  const serve = (request: Request) => auth.fetch(request, env, { waitUntil: (promise) => void waits.push(promise) });

  async function send(
    path: string,
    init: { method?: string; body?: unknown; cookies?: Record<string, string>; origin?: string | null; contentType?: string; host?: string; client?: string; raw?: string; stream?: ReadableStream<Uint8Array> } = {},
  ): Promise<Sent> {
    const method = init.method ?? (path === "/auth/config" || path === "/auth/health" ? "GET" : "POST");
    const headers = new Headers();
    const origin = init.origin === undefined ? ORIGIN : init.origin;
    if (origin !== null) headers.set("Origin", origin);
    if (method !== "GET" && method !== "HEAD") headers.set("Content-Type", init.contentType ?? "application/json");
    if (init.client) headers.set("CF-Connecting-IP", init.client);
    const jar = Object.entries(init.cookies ?? {});
    if (jar.length) headers.set("Cookie", jar.map(([name, value]) => `${name}=${value}`).join("; "));
    const body = method === "GET" || method === "HEAD" ? undefined : (init.stream ?? init.raw ?? JSON.stringify(init.body ?? {}));
    const request = new Request(`${init.host ?? ORIGIN}${path}`, { method, headers, body, duplex: "half" } as RequestInit);
    const response = await serve(request);
    const text = await response.clone().text();
    if (path.startsWith("/auth/")) {
      assert.equal(response.headers.get("cache-control"), "no-store");
      assert.equal(response.headers.get("referrer-policy"), "no-referrer");
      assert.equal(response.headers.get("x-content-type-options"), "nosniff");
      assert.equal(response.headers.get("content-type"), "application/json; charset=utf-8");
      assert.equal(response.headers.get("content-security-policy"), CSP);
      assert.equal(response.headers.get("access-control-allow-origin"), null);
    }
    return { response, status: response.status, body: text && path.startsWith("/auth/") ? JSON.parse(text) : {}, cookies: response.headers.getSetCookie() };
  }

  return { github, waits, clock, env, send, serve, settle: () => Promise.allSettled(waits) };
}

export async function sessionFor(overrides: Partial<Session> = {}, github?: StubGitHub): Promise<{ session: Session; cookie: string }> {
  const pair = github?.issue() ?? { access_token: "ghu_preset", refresh_token: "ghr_preset" };
  const seconds = Math.floor(T0 / 1000);
  const session: Session = {
    access_token: pair.access_token,
    access_exp: seconds + ACCESS_LIFE,
    refresh_token: pair.refresh_token,
    refresh_exp: seconds + REFRESH_LIFE,
    id: 42,
    login: "octocat",
    sid: ATTEMPT,
    h: "",
    v: 1,
    ...overrides,
  };
  session.h = overrides.h ?? (await tokenHash(session.access_token));
  return { session, cookie: await seal(ROOT, session) };
}

export const cookieValue = (cookies: string[], name: string) => {
  const line = cookies.find((cookie) => cookie.startsWith(`${name}=`));
  return line?.slice(name.length + 1).split(";")[0];
};

export const openCookie = async (cookies: string[]) => {
  const value = cookieValue(cookies, SESSION);
  return value ? open(ROOT, value) : undefined;
};

export const SET = {
  session: (value: string, maxAge: number) => `${SESSION}=${value}; Max-Age=${maxAge}; Path=/auth/; Secure; HttpOnly; SameSite=Strict`,
  marker: (sid: string, maxAge: number) => `${MARKER}=${sid}; Max-Age=${maxAge}; Path=/; Secure; SameSite=Lax`,
};

export const CLEAR = {
  session: `${SESSION}=; Max-Age=0; Path=/auth/; Secure; HttpOnly; SameSite=Strict`,
  marker: `${MARKER}=; Max-Age=0; Path=/; Secure; SameSite=Lax`,
  try: `${TRY}=; Max-Age=0; Path=/; Secure; SameSite=Lax`,
  out: `${OUT}=; Max-Age=0; Path=/; Secure; SameSite=Lax`,
};

export const LOGGED: string[] = [];
for (const level of ["log", "info", "warn", "error", "debug"] as const) {
  console[level] = (...args: unknown[]) => void LOGGED.push(args.map(String).join(" "));
}
