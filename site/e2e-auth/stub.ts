import { createHash, randomBytes } from "node:crypto";
import type { IncomingMessage, ServerResponse } from "node:http";

export const SECRET = "e2e-client-secret-0123456789abcdef0123";
export const ACCESS_LIFE = 28_800;
export const REFRESH_LIFE = 15_897_600;

export type User = { id: number; login: string };
export type Issue = { expires_in?: number; refresh_token_expires_in?: number; scope?: string };
export type Pair = { access: string; refresh: string; user: User };
export type Grant = { challenge: string | undefined; redirect: string; user: User; used: boolean };
export type AuthorizeMode = "skip" | "deny" | "no-content" | "hold";
export type Reply = { status: number; headers?: Record<string, string>; body?: string } | "hang";
export type Override = (form: URLSearchParams) => Reply | undefined;

export const OCTOCAT: User = { id: 42, login: "octocat" };

const challengeOf = (verifier: string) => createHash("sha256").update(verifier).digest("base64url");
const token = (prefix: string) => `${prefix}_${randomBytes(18).toString("base64url")}`;

function readBody(request: IncomingMessage): Promise<string> {
  return new Promise((resolve) => {
    const parts: Buffer[] = [];
    request.on("data", (part: Buffer) => parts.push(part));
    request.on("end", () => resolve(Buffer.concat(parts).toString("utf8")));
  });
}

export class Stub {
  readonly grants = new Map<string, Grant>();
  readonly pairs: Pair[] = [];
  readonly live = new Set<string>();
  readonly revoked: string[] = [];
  readonly calls: string[] = [];
  readonly issues: Issue[] = [];
  readonly overrides: Override[] = [];
  authorize: AuthorizeMode = "skip";
  user: User = OCTOCAT;
  held: Array<() => void> = [];

  constructor(readonly clientId: string, readonly redirect: string) {}

  mint(verifier: string | undefined, user = this.user, redirect = this.redirect): string {
    const code = token("code");
    this.grants.set(code, { challenge: verifier === undefined ? undefined : challengeOf(verifier), redirect, user, used: false });
    return code;
  }

  pairOf(access: string): Pair | undefined {
    return this.pairs.find((pair) => pair.access === access);
  }

  #issue(user: User): Record<string, unknown> {
    const pair: Pair = { access: token("ghu"), refresh: token("ghr"), user };
    this.pairs.push(pair);
    this.live.add(pair.access);
    this.live.add(pair.refresh);
    const shape = this.issues.shift() ?? {};
    return { access_token: pair.access, refresh_token: pair.refresh, token_type: "bearer", scope: "", expires_in: ACCESS_LIFE, refresh_token_expires_in: REFRESH_LIFE, ...shape };
  }

  #token(form: URLSearchParams): Reply {
    const json = (body: unknown): Reply => ({ status: 200, headers: { "content-type": "application/json" }, body: JSON.stringify(body) });
    if (form.get("client_id") !== this.clientId || form.get("client_secret") !== SECRET) return json({ error: "incorrect_client_credentials" });
    for (const override of this.overrides) {
      const reply = override(form);
      if (reply) return reply;
    }
    if (form.get("grant_type") === "refresh_token") {
      const presented = form.get("refresh_token") ?? "";
      const pair = this.pairs.find((candidate) => candidate.refresh === presented);
      if (!pair || !this.live.has(presented)) return json({ error: "bad_refresh_token" });
      this.live.delete(presented);
      this.live.delete(pair.access);
      return json(this.#issue(pair.user));
    }
    const grant = this.grants.get(form.get("code") ?? "");
    const verifier = form.get("code_verifier") ?? undefined;
    const fits =
      grant !== undefined &&
      !grant.used &&
      form.get("redirect_uri") === grant.redirect &&
      (grant.challenge === undefined ? verifier === undefined : verifier !== undefined && challengeOf(verifier) === grant.challenge);
    if (!grant || !fits) return json({ error: "bad_verification_code" });
    grant.used = true;
    return json(this.#issue(grant.user));
  }

  #basic(request: IncomingMessage): boolean {
    return request.headers.authorization === `Basic ${Buffer.from(`${this.clientId}:${SECRET}`).toString("base64")}`;
  }

  handle = (request: IncomingMessage, response: ServerResponse): void => {
    void (async () => {
      const url = new URL(request.url ?? "/", "http://stub");
      const body = await readBody(request);
      this.calls.push(`${request.method} ${url.pathname}`);
      const send = (reply: Reply) => {
        if (reply === "hang") {
          this.held.push(() => response.destroy());
          return;
        }
        response.writeHead(reply.status, reply.headers ?? {}).end(reply.body ?? "");
      };
      if (request.method === "POST" && url.pathname === "/login/oauth/access_token") return send(this.#token(new URLSearchParams(body)));
      if (request.method === "GET" && url.pathname === "/user") {
        const access = request.headers.authorization?.replace(/^Bearer /, "") ?? "";
        const pair = this.pairOf(access);
        return send(pair && this.live.has(access) ? { status: 200, headers: { "content-type": "application/json" }, body: JSON.stringify(pair.user) } : { status: 401, body: "{}" });
      }
      if (request.method === "DELETE" && url.pathname === `/applications/${this.clientId}/token`) {
        if (!this.#basic(request)) return send({ status: 401 });
        const access = (JSON.parse(body) as { access_token?: string }).access_token ?? "";
        this.revoked.push(access);
        this.live.delete(access);
        return send({ status: 204 });
      }
      if (request.method === "GET" && url.pathname === "/login/oauth/authorize") {
        const params = url.searchParams;
        const redirect = params.get("redirect_uri") ?? "";
        if (params.get("client_id") !== this.clientId || redirect !== this.redirect) return send({ status: 400, body: "bad client or redirect" });
        if (this.authorize === "no-content") return send({ status: 204 });
        if (this.authorize === "hold") return send("hang");
        const back = new URL(redirect);
        if (this.authorize === "deny") back.searchParams.set("error", "access_denied");
        else {
          const challenge = params.get("code_challenge_method") === "S256" ? params.get("code_challenge") : null;
          const code = token("code");
          this.grants.set(code, { challenge: challenge ?? undefined, redirect, user: this.user, used: false });
          back.searchParams.set("code", code);
        }
        back.searchParams.set("state", params.get("state") ?? "");
        return send({ status: 302, headers: { location: back.href } });
      }
      send({ status: 404 });
    })();
  };
}
