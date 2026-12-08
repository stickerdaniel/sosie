export const DEADLINE_MS = 30_000;

export type Route = "/auth/config" | "/auth/exchange" | "/auth/session" | "/auth/logout";

export type Sent = { kind: "answer"; status: number; body: unknown } | { kind: "none"; why: "pagehide" | "deadline" | "network" };

export type Send = (route: Route, body?: Record<string, unknown>) => Promise<Sent>;

const json = (response: Response) => response.headers.get("Content-Type")?.split(";")[0]?.trim().toLowerCase() === "application/json";

export function sender(life: AbortSignal, deadlineMs = DEADLINE_MS): Send {
  return async (route, body) => {
    if (life.aborted) return { kind: "none", why: "pagehide" };
    const request = new AbortController();
    let why: "pagehide" | "deadline" | undefined;
    const onLife = () => {
      why ??= "pagehide";
      request.abort();
    };
    life.addEventListener("abort", onLife);
    const timer = setTimeout(() => {
      why ??= "deadline";
      request.abort();
    }, deadlineMs);
    try {
      const response = await fetch(route, {
        method: body ? "POST" : "GET",
        headers: body ? { "Content-Type": "application/json" } : {},
        body: body ? JSON.stringify(body) : null,
        credentials: "same-origin",
        cache: "no-store",
        redirect: "error",
        signal: request.signal,
      });
      const text = await response.text();
      let parsed: unknown;
      try {
        parsed = json(response) ? JSON.parse(text) : undefined;
      } catch {
        parsed = undefined;
      }
      return { kind: "answer", status: response.status, body: parsed };
    } catch {
      return { kind: "none", why: why ?? "network" };
    } finally {
      clearTimeout(timer);
      life.removeEventListener("abort", onLife);
    }
  };
}
