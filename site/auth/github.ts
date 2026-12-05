import { TOKEN } from "./seal.ts";

export type Grant = { access_token: string; refresh_token: string; expires_in: number; refresh_token_expires_in: number };

export type TokenAnswer =
  | { kind: "grant"; grant: Grant }
  | { kind: "unfit"; access_token?: string }
  | { kind: "refused"; error: string }
  | { kind: "busy"; retryAfter?: number }
  | { kind: "down" };

export type User = { id: number; login: string };

export type GitHubConfig = {
  tokenUrl: string;
  api: string;
  clientId: string;
  clientSecret: string;
  fetch: typeof fetch;
  timeoutMs: number;
};

const USER_AGENT = "sosie.page";
const ACCESS_LIFE = [120, 28_800] as const;
const REFRESH_LIFE = [86_400, 15_897_600] as const;

const within = (value: unknown, [low, high]: readonly [number, number]): value is number => Number.isSafeInteger(value) && (value as number) >= low && (value as number) <= high;

function retryAfter(response: Response): number | undefined {
  const value = response.headers.get("Retry-After")?.trim();
  return value && /^\d{1,6}$/.test(value) ? Math.min(Math.max(Number(value), 1), 3600) : undefined;
}

export function fitGrant(body: Record<string, unknown>): TokenAnswer {
  const issued = typeof body.access_token === "string" && TOKEN.test(body.access_token) ? body.access_token : undefined;
  if (
    issued &&
    body.token_type === "bearer" &&
    body.scope === "" &&
    typeof body.refresh_token === "string" &&
    TOKEN.test(body.refresh_token) &&
    within(body.expires_in, ACCESS_LIFE) &&
    within(body.refresh_token_expires_in, REFRESH_LIFE)
  ) {
    return {
      kind: "grant",
      grant: { access_token: issued, refresh_token: body.refresh_token, expires_in: body.expires_in, refresh_token_expires_in: body.refresh_token_expires_in },
    };
  }
  return { kind: "unfit", access_token: issued };
}

export function gitHub(config: GitHubConfig) {
  const basic = `Basic ${btoa(`${config.clientId}:${config.clientSecret}`)}`;

  async function token(fields: Record<string, string>): Promise<TokenAnswer> {
    let response: Response;
    let body: unknown;
    try {
      response = await config.fetch(config.tokenUrl, {
        method: "POST",
        headers: { Accept: "application/json", "Content-Type": "application/x-www-form-urlencoded", "User-Agent": USER_AGENT },
        body: new URLSearchParams({ client_id: config.clientId, client_secret: config.clientSecret, ...fields }),
        signal: AbortSignal.timeout(config.timeoutMs),
      });
      if (response.status === 403 || response.status === 429) return { kind: "busy", retryAfter: retryAfter(response) };
      if (response.status !== 200) return { kind: "down" };
      body = await response.json();
    } catch {
      return { kind: "down" };
    }
    if (typeof body !== "object" || body === null || Array.isArray(body)) return { kind: "down" };
    const answer = body as Record<string, unknown>;
    if ("error" in answer) return typeof answer.error === "string" ? { kind: "refused", error: answer.error } : { kind: "down" };
    return fitGrant(answer);
  }

  return {
    exchange: (code: string, verifier: string, redirectUri: string) =>
      token({ grant_type: "authorization_code", code, code_verifier: verifier, redirect_uri: redirectUri }),

    refresh: (refreshToken: string) => token({ grant_type: "refresh_token", refresh_token: refreshToken }),

    async user(accessToken: string): Promise<User | undefined> {
      try {
        const response = await config.fetch(`${config.api}/user`, {
          headers: {
            Accept: "application/vnd.github+json",
            Authorization: `Bearer ${accessToken}`,
            "User-Agent": USER_AGENT,
            "X-GitHub-Api-Version": "2022-11-28",
          },
          signal: AbortSignal.timeout(config.timeoutMs),
        });
        if (response.status !== 200) return undefined;
        const body: unknown = await response.json();
        if (typeof body !== "object" || body === null) return undefined;
        const { id, login } = body as Record<string, unknown>;
        return Number.isSafeInteger(id) && (id as number) > 0 && typeof login === "string" && login.length > 0 ? { id: id as number, login } : undefined;
      } catch {
        return undefined;
      }
    },

    async revoke(accessToken: string): Promise<void> {
      try {
        const response = await config.fetch(`${config.api}/applications/${config.clientId}/token`, {
          method: "DELETE",
          headers: {
            Accept: "application/vnd.github+json",
            Authorization: basic,
            "Content-Type": "application/json",
            "User-Agent": USER_AGENT,
            "X-GitHub-Api-Version": "2022-11-28",
          },
          body: JSON.stringify({ access_token: accessToken }),
          signal: AbortSignal.timeout(config.timeoutMs),
        });
        await response.body?.cancel();
      } catch {
        return;
      }
    },
  };
}

export type GitHub = ReturnType<typeof gitHub>;
