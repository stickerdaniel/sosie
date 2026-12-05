import assert from "node:assert/strict";
import { request } from "@playwright/test";
import { test } from "bun:test";
import { MARKER, SESSION, TRY } from "./cookies.ts";
import { ATTEMPT, CODE, harness, VERIFIER } from "./testing.ts";

declare const Bun: {
  serve(options: { port: number; hostname: string; fetch(request: Request): Promise<Response> }): { port: number; stop(force?: boolean): void };
};

test("a browser cookie jar sends the session cookie to /auth/session only, never to /auth or /", async () => {
  const seen = new Map<string, string>();
  let h: ReturnType<typeof harness> | undefined;
  const server = Bun.serve({
    port: 0,
    hostname: "127.0.0.1",
    fetch: async (incoming) => {
      seen.set(new URL(incoming.url).pathname, incoming.headers.get("Cookie") ?? "");
      return h!.serve(incoming);
    },
  });
  const origin = `http://127.0.0.1:${server.port}`;
  h = harness({ env: { AUTH_ORIGIN: origin } });
  const github = h.github;
  github.token = () => Response.json(github.issue());
  const jar = await request.newContext({
    baseURL: origin,
    storageState: { cookies: [{ name: TRY, value: ATTEMPT, domain: "127.0.0.1", path: "/", expires: -1, httpOnly: false, secure: true, sameSite: "Lax" }], origins: [] },
  });
  try {
    const post = (path: string, data: unknown) => jar.post(path, { data, headers: { Origin: origin } });
    assert.equal((await post("/auth/exchange", { code: CODE, verifier: VERIFIER, attempt: ATTEMPT })).status(), 200);

    await jar.get("/auth");
    await jar.get("/");
    const session = await post("/auth/session", {});
    assert.equal(session.status(), 200);
    assert.equal(((await session.json()) as { token: string }).token, "ghu_access1");

    const names = (path: string) => (seen.get(path) ?? "").split("; ").map((pair) => pair.split("=")[0]);
    for (const path of ["/auth", "/"]) {
      assert.ok(names(path).includes(MARKER), path);
      assert.equal(names(path).includes(SESSION), false, path);
    }
    assert.ok(names("/auth/session").includes(SESSION));
  } finally {
    await jar.dispose();
    server.stop(true);
  }
});
