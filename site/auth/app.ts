import { clearCookie, Jar, MARKER, OUT, SESSION, setCookie, TRY } from "./cookies.ts";
import { type GitHub, gitHub, type TokenAnswer } from "./github.ts";
import { ATTEMPT, HASH, open, rootKey, seal, type Session, tokenHash } from "./seal.ts";

export type Build = { sha: string; clientId: string; headers: readonly (readonly [string, string])[] };

export type Env = {
  ASSETS: { fetch(request: Request): Promise<Response> };
  GITHUB_CLIENT_SECRET?: string;
  AUTH_COOKIE_KEY?: string;
  AUTH_ORIGIN?: string;
  GITHUB_AUTHORIZE_URL?: string;
  GITHUB_TOKEN_URL?: string;
  GITHUB_API?: string;
};

export type Context = { waitUntil(promise: Promise<unknown>): void };

export type Deps = {
  fetch: typeof fetch;
  now: () => number;
  admit: (now: number) => Promise<boolean>;
  timeoutMs: number;
};

export const DEFAULTS = {
  AUTH_ORIGIN: "https://sosie.page",
  GITHUB_AUTHORIZE_URL: "https://github.com/login/oauth/authorize",
  GITHUB_TOKEN_URL: "https://github.com/login/oauth/access_token",
  GITHUB_API: "https://api.github.com",
} as const;

const ROUTES = new Set(["/auth/health", "/auth/config", "/auth/exchange", "/auth/session", "/auth/logout"]);
const MAX_BODY = 4096;
const FRESH = 300;
const RETRY = 60;
const EXCHANGES_PER_MINUTE = 30;
const VERIFIER = /^[A-Za-z0-9_-]{43}$/;
const CODE = /^[\x21-\x7e]{1,256}$/;

async function cacheCounter(now: number): Promise<boolean> {
  try {
    const cache = (globalThis as { caches?: { default?: Cache } }).caches?.default;
    if (!cache) return true;
    const key = new Request(`https://auth-counter.invalid/${Math.floor(now / 60_000)}`);
    const count = Number((await (await cache.match(key))?.text()) ?? 0) || 0;
    if (count >= EXCHANGES_PER_MINUTE) return false;
    await cache.put(key, new Response(String(count + 1), { headers: { "Cache-Control": "max-age=120" } }));
  } catch {
    return true;
  }
  return true;
}

const PRODUCTION: Deps = { fetch: (input, init) => fetch(input, init), now: () => Date.now(), admit: cacheCounter, timeoutMs: 10_000 };

const jsonMedia = (value: string | null) => value?.split(";")[0]?.trim().toLowerCase() === "application/json";

async function readCapped(request: Request): Promise<Uint8Array | undefined> {
  if (Number(request.headers.get("Content-Length") ?? 0) > MAX_BODY) return undefined;
  const body = new Uint8Array(MAX_BODY);
  let size = 0;
  const reader = request.body?.getReader();
  for (let chunk = await reader?.read(); chunk && !chunk.done; chunk = await reader?.read()) {
    if (size + chunk.value.byteLength > MAX_BODY) {
      await reader?.cancel();
      return undefined;
    }
    body.set(chunk.value, size);
    size += chunk.value.byteLength;
  }
  return body.subarray(0, size);
}

async function readObject(request: Request): Promise<Record<string, unknown> | undefined> {
  const bytes = await readCapped(request);
  if (!bytes) return undefined;
  try {
    const value: unknown = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes));
    return typeof value === "object" && value !== null && !Array.isArray(value) ? (value as Record<string, unknown>) : undefined;
  } catch {
    return undefined;
  }
}

export function createAuth(build: Build, overrides: Partial<Deps> = {}) {
  const deps: Deps = { ...PRODUCTION, ...overrides };
  const base = [
    ...build.headers.filter(([name]) => !/^(cache-control|content-type|referrer-policy|x-content-type-options)$/i.test(name)),
    ["Cache-Control", "no-store"],
    ["Referrer-Policy", "no-referrer"],
    ["X-Content-Type-Options", "nosniff"],
    ["Content-Type", "application/json; charset=utf-8"],
  ] as const;

  const json = (status: number, body: unknown, cookies: readonly string[] = [], extra: readonly [string, string][] = []) => {
    const headers = new Headers();
    for (const [name, value] of [...base, ...extra]) headers.set(name, value);
    for (const cookie of cookies) headers.append("Set-Cookie", cookie);
    return new Response(JSON.stringify(body), { status, headers });
  };

  const sessionCookies = (sealed: string, session: Session, now: number) => {
    const maxAge = Math.max(session.refresh_exp - Math.floor(now / 1000), 0);
    return [setCookie(SESSION, sealed, maxAge), setCookie(MARKER, session.sid, maxAge)];
  };

  const granted = (session: Session) => ({ token: session.access_token, expiresAt: session.access_exp * 1000, id: session.id, login: session.login, sid: session.sid });

  function configure(env: Env) {
    const origin = new URL(env.AUTH_ORIGIN ?? DEFAULTS.AUTH_ORIGIN).origin;
    const authorize = env.GITHUB_AUTHORIZE_URL ?? DEFAULTS.GITHUB_AUTHORIZE_URL;
    const tokenUrl = env.GITHUB_TOKEN_URL ?? DEFAULTS.GITHUB_TOKEN_URL;
    const api = (env.GITHUB_API ?? DEFAULTS.GITHUB_API).replace(/\/+$/, "");
    const clientSecret = env.GITHUB_CLIENT_SECRET?.trim() || undefined;
    const root = rootKey(env.AUTH_COOKIE_KEY);
    const github = clientSecret ? gitHub({ tokenUrl, api, clientId: build.clientId, clientSecret, fetch: deps.fetch, timeoutMs: deps.timeoutMs }) : undefined;
    const defaults =
      origin === DEFAULTS.AUTH_ORIGIN && authorize === DEFAULTS.GITHUB_AUTHORIZE_URL && tokenUrl === DEFAULTS.GITHUB_TOKEN_URL && api === DEFAULTS.GITHUB_API;
    return { origin, authorize, tokenUrl, api, root, github, defaults };
  }

  type Config = ReturnType<typeof configure>;
  type Ready = { root: Uint8Array<ArrayBuffer>; github: GitHub };

  const ready = (config: Config): Ready | undefined => (config.root && config.github ? { root: config.root, github: config.github } : undefined);
  const unconfigured = () => json(503, { error: "unconfigured" });

  async function commit(secrets: Ready, grant: Extract<TokenAnswer, { kind: "grant" }>["grant"], who: { id: number; login: string; sid: string }) {
    const now = deps.now();
    const seconds = Math.floor(now / 1000);
    const session: Session = {
      access_token: grant.access_token,
      access_exp: seconds + grant.expires_in,
      refresh_token: grant.refresh_token,
      refresh_exp: seconds + grant.refresh_token_expires_in,
      id: who.id,
      login: who.login,
      sid: who.sid,
      h: await tokenHash(grant.access_token),
      v: 1,
    };
    return { session, cookies: sessionCookies(await seal(secrets.root, session), session, now) };
  }

  async function exchange(body: Record<string, unknown>, jar: Jar, config: Config, ctx: Context): Promise<Response> {
    const { attempt, code, verifier } = body;
    if (typeof attempt !== "string" || !ATTEMPT.test(attempt)) return json(400, { error: "invalid" });
    if (jar.has(OUT) || jar.only(TRY) !== attempt) return json(409, { superseded: true });
    const secrets = ready(config);
    if (!secrets) return unconfigured();
    const held = jar.first(SESSION);
    if (held !== undefined && (await open(secrets.root, held))?.sid === attempt) return json(200, { ok: true });
    if (typeof code !== "string" || !CODE.test(code) || typeof verifier !== "string" || !VERIFIER.test(verifier)) return json(400, { error: "failed" });
    if (!(await deps.admit(deps.now()))) return json(429, { error: "busy" });

    const answer = await secrets.github.exchange(code, verifier, `${config.origin}/`);
    switch (answer.kind) {
      case "busy":
        return json(429, { error: "busy" });
      case "down":
        return json(503, { error: "unavailable" });
      case "refused":
        return json(400, { error: "failed" });
      case "unfit":
        if (answer.access_token) ctx.waitUntil(secrets.github.revoke(answer.access_token));
        return json(400, { error: "failed" });
    }
    const user = await secrets.github.user(answer.grant.access_token);
    if (!user) {
      ctx.waitUntil(secrets.github.revoke(answer.grant.access_token));
      return json(400, { error: "failed" });
    }
    const { cookies } = await commit(secrets, answer.grant, { ...user, sid: attempt });
    return json(200, { ok: true }, cookies);
  }

  async function session(body: Record<string, unknown>, jar: Jar, config: Config, ctx: Context): Promise<Response> {
    const { rejected } = body;
    if (rejected !== undefined && (typeof rejected !== "string" || !HASH.test(rejected))) return json(400, { error: "invalid" });
    if (jar.has(OUT)) return json(401, { signedIn: false });
    const held = jar.first(SESSION);
    if (held === undefined) return json(401, { signedIn: false }, [clearCookie(MARKER)]);
    const secrets = ready(config);
    if (!secrets) return unconfigured();
    const expired = () => json(401, { signedIn: false, reason: "expired" }, [clearCookie(SESSION), clearCookie(MARKER)]);
    const current = await open(secrets.root, held);
    const now = deps.now();
    if (!current || current.refresh_exp <= Math.floor(now / 1000)) return expired();
    if (rejected !== current.h && current.access_exp - Math.floor(now / 1000) > FRESH) return json(200, granted(current));

    const unavailable = (retryAfter = RETRY) => json(503, { retryAfter }, [], [["Retry-After", String(retryAfter)]]);
    if (!(await deps.admit(now))) return unavailable();
    const answer = await secrets.github.refresh(current.refresh_token);
    switch (answer.kind) {
      case "refused":
        return answer.error === "bad_refresh_token" ? expired() : unavailable();
      case "busy":
        return unavailable(answer.retryAfter);
      case "down":
        return unavailable();
      case "unfit":
        if (answer.access_token) ctx.waitUntil(secrets.github.revoke(answer.access_token));
        return unavailable();
    }
    const rotated = await commit(secrets, answer.grant, current);
    return json(200, granted(rotated.session), rotated.cookies);
  }

  async function logout(jar: Jar, config: Config, ctx: Context): Promise<Response> {
    if (!jar.has(OUT)) return json(200, { cleared: false });
    const held = jar.first(SESSION);
    const secrets = ready(config);
    const current = held !== undefined && secrets ? await open(secrets.root, held) : undefined;
    if (current && secrets) ctx.waitUntil(secrets.github.revoke(current.access_token));
    return json(200, { cleared: true }, [clearCookie(SESSION), clearCookie(MARKER), clearCookie(TRY), clearCookie(OUT)]);
  }

  async function route(request: Request, env: Env, ctx: Context): Promise<Response> {
    const url = new URL(request.url);
    if (!url.pathname.startsWith("/auth/")) return env.ASSETS.fetch(request);
    const config = configure(env);
    const path = url.pathname;
    const only = (method: string) => json(405, { error: "method" }, [], [["Allow", method]]);

    if (path === "/auth/health") {
      if (request.method !== "GET") return only("GET");
      const origins = { auth: config.origin, authorize: config.authorize, token: config.tokenUrl, api: config.api };
      return json(200, { sha: build.sha, defaults: config.defaults, origins, secrets: Boolean(ready(config)) });
    }
    if (!ROUTES.has(path)) return json(404, { error: "not found" });
    if (url.origin !== config.origin) return json(421, { error: "misdirected" });
    if (path === "/auth/config") {
      if (request.method !== "GET") return only("GET");
      return json(200, { origin: config.origin, authorize: config.authorize, clientId: build.clientId });
    }
    if (request.method !== "POST") return only("POST");
    if (request.headers.get("Origin") !== config.origin || !jsonMedia(request.headers.get("Content-Type"))) return json(403, { error: "forbidden" });
    const body = await readObject(request);
    if (!body) return json(403, { error: "forbidden" });
    const jar = new Jar(request.headers.get("Cookie"));
    if (path === "/auth/exchange") return exchange(body, jar, config, ctx);
    if (path === "/auth/session") return session(body, jar, config, ctx);
    return logout(jar, config, ctx);
  }

  return {
    async fetch(request: Request, env: Env, ctx: Context): Promise<Response> {
      try {
        return await route(request, env, ctx);
      } catch {
        return json(500, { error: "internal" });
      }
    },
  };
}
