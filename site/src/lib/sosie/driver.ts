export const HOSTS = ["https://api.github.com/", "https://avatars.githubusercontent.com/"] as const;
export const MARKDOWN = "https://api.github.com/markdown";
export const GRAPHQL = "https://api.github.com/graphql";
export const ANSWER_CAP = 16_777_216;
export const LINK_TOTAL = 33_554_432;
export const MAX_FETCHES = 30;
export const REQUEST_MS = 10_000;
export const LINK_MS = 30_000;

export type Failure = "fetch-refused" | "fetch-timeout" | "response-too-large" | "budget-exceeded" | "fetch-failed";

export type Need = {
  readonly method: string;
  readonly url: string;
  readonly accept: string;
  readonly body?: string | undefined;
};

export type Step = { readonly need?: Need | undefined; readonly done?: string | undefined };

export type Received = {
  status: number;
  body: Uint8Array;
  rateRemaining: string | null;
  rateReset: string | null;
  retryAfter: string | null;
};

export type Failed = { code: Failure; message: string };

export interface Stepper {
  step(): Step;
  answer(init: Received & { ms: number }): void;
  fail(init: Failed & { ms: number }): void;
}

export type Clock = { now(): number; elapsed(): number };

export type Counts = { fetches: number; answers: number; delivered: number; read: number };

export type Outcome = Counts & ({ done: string } | { error: unknown }) & { authRejected?: true };

export const BEARER_HOST = "api.github.com";

const onList = (url: string) => HOSTS.some((host) => url.startsWith(host));

const timeout = (what: string) => new DOMException(what, "TimeoutError");

function allowed(need: Need, token: string | undefined): boolean {
  if (!onList(need.url)) return false;
  if (need.method === "POST") return need.url === MARKDOWN || (need.url === GRAPHQL && token !== undefined);
  return need.method === "GET";
}

function joined(parts: Uint8Array[], length: number): Uint8Array {
  const body = new Uint8Array(length);
  let at = 0;
  for (const part of parts) {
    body.set(part, at);
    at += part.length;
  }
  return body;
}

type Answered = Received & { authRejected: boolean };

async function send(need: Need, counts: Counts, link: AbortSignal, refresh: boolean, token: string | undefined): Promise<Answered | Failed> {
  if (!allowed(need, token)) return { code: "fetch-refused", message: `${need.method} ${need.url} is outside ${HOSTS.join(" and ")}` };
  if (counts.fetches >= MAX_FETCHES) return { code: "budget-exceeded", message: `${need.url} would be request ${counts.fetches + 1}, past ${MAX_FETCHES}` };
  if (link.aborted) return { code: "fetch-timeout", message: `the link passed its ${LINK_MS} ms deadline before ${need.url}` };
  const limit = Math.min(ANSWER_CAP, LINK_TOTAL - counts.delivered);
  const over = (bytes: number): Failed =>
    bytes > ANSWER_CAP
      ? { code: "response-too-large", message: `${need.url} answered more than ${ANSWER_CAP} bytes` }
      : { code: "budget-exceeded", message: `${need.url} answered more than the ${limit} bytes left of the link's ${LINK_TOTAL}` };
  const request = new AbortController();
  const timer = setTimeout(() => request.abort(timeout(`${need.url} took longer than ${REQUEST_MS} ms`)), REQUEST_MS);
  const onLink = () => request.abort(link.reason);
  link.addEventListener("abort", onLink);
  counts.fetches += 1;
  const bearer = token !== undefined && new URL(need.url).host === BEARER_HOST;
  const headers: Record<string, string> = need.method === "POST" ? { Accept: need.accept, "Content-Type": "application/json" } : { Accept: need.accept };
  if (bearer) headers.Authorization = `Bearer ${token}`;
  try {
    const response = await fetch(need.url, {
      method: need.method,
      headers,
      body: need.body,
      cache: refresh ? "no-cache" : "default",
      credentials: "omit",
      redirect: "follow",
      signal: request.signal,
    });
    if (!onList(response.url)) {
      request.abort();
      return { code: "fetch-refused", message: `${need.url} redirected to ${response.url}, outside ${HOSTS.join(" and ")}` };
    }
    const length = Number(response.headers.get("content-length") ?? Number.NaN);
    if (length > limit) {
      request.abort();
      return over(length);
    }
    const parts: Uint8Array[] = [];
    let read = 0;
    const reader = response.body?.getReader();
    for (;;) {
      const chunk = await reader?.read();
      if (!chunk || chunk.done) break;
      read += chunk.value.length;
      counts.read = Math.max(counts.read, read);
      if (read > limit) {
        request.abort();
        return over(read);
      }
      parts.push(chunk.value);
    }
    return {
      authRejected: bearer && response.status === 401 && !response.redirected && new URL(response.url).host === BEARER_HOST,
      status: response.status,
      body: joined(parts, read),
      rateRemaining: response.headers.get("x-ratelimit-remaining"),
      rateReset: response.headers.get("x-ratelimit-reset"),
      retryAfter: response.headers.get("retry-after"),
    };
  } catch (error) {
    const reason: unknown = request.signal.reason;
    if (request.signal.aborted && reason instanceof DOMException && reason.name === "TimeoutError") {
      return { code: "fetch-timeout", message: reason.message };
    }
    return { code: "fetch-failed", message: `${need.url}: ${String(error)}` };
  } finally {
    clearTimeout(timer);
    link.removeEventListener("abort", onLink);
  }
}

export async function drive(stepper: Stepper, clock: Clock, onAnswer?: (counts: Counts) => void, refresh = false, token?: string): Promise<Outcome> {
  const counts: Counts = { fetches: 0, answers: 0, delivered: 0, read: 0 };
  let rejected = false;
  const flag = (): { authRejected?: true } => (rejected ? { authRejected: true } : {});
  const link = new AbortController();
  const deadline = setTimeout(() => link.abort(timeout(`the link took longer than ${LINK_MS} ms`)), LINK_MS);
  try {
    for (;;) {
      const step = stepper.step();
      if (step.done !== undefined) return { ...counts, done: step.done, ...flag() };
      if (!step.need) throw new Error("the stepper returned neither a request nor a result");
      const result = await send(step.need, counts, link.signal, refresh, token);
      const ms = clock.elapsed();
      if ("status" in result) {
        const { authRejected, ...received } = result;
        rejected ||= authRejected;
        stepper.answer({ ...received, ms });
        counts.answers += 1;
        counts.delivered += result.body.length;
        onAnswer?.({ ...counts });
      } else {
        stepper.fail({ ...result, ms });
      }
    }
  } catch (error) {
    return { ...counts, error, ...flag() };
  } finally {
    clearTimeout(deadline);
  }
}
