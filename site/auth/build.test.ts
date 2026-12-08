import assert from "node:assert/strict";
import { mkdtempSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { test } from "bun:test";
import { expectedHeaders, ROUTES } from "../../tools/site-artifact.mjs";
import type { Context, Env } from "./app.ts";
import { writeWorker } from "./build.ts";

const SITE = fileURLToPath(new URL("..", import.meta.url));

test("the build writes exactly _worker.js and the fixed _routes.json, with the SHA, client id and site headers baked in", async () => {
  const out = mkdtempSync(join(tmpdir(), "sosie-auth-"));
  const sha = "ab".repeat(20);
  process.env.SOSIE_BUILD_SHA = sha;
  try {
    await writeWorker(SITE, out);
    assert.deepEqual(readdirSync(out).sort(), ["_routes.json", "_worker.js"]);
    assert.equal(readFileSync(join(out, "_routes.json"), "utf8"), '{"version":1,"include":["/auth/*"],"exclude":[]}');
    assert.equal(ROUTES, readFileSync(join(out, "_routes.json"), "utf8"));
    const bytes = readFileSync(join(out, "_worker.js"));
    assert.ok(bytes.length > 0);
    const source = new TextDecoder("utf-8", { fatal: true }).decode(bytes);
    assert.equal(/process\.env|\bconsole\./.test(source), false);
    assert.equal(/^\s*(import|export\s+\*|export\s*\{[^}]*\}\s*from)\b|\bimport\s*\(|\brequire\s*\(/m.test(source), false);

    const worker = (await import(pathToFileURL(join(out, "_worker.js")).href)).default as {
      fetch(request: Request, env: Env, ctx: Context): Promise<Response>;
    };
    const env: Env = { ASSETS: { fetch: async () => new Response("asset") } };
    const ctx: Context = { waitUntil: () => {} };
    const health = await worker.fetch(new Request("https://sosie.page/auth/health"), env, ctx);
    assert.equal(((await health.json()) as { sha: string }).sha, sha);
    const csp = (expectedHeaders(readFileSync(join(SITE, "static/_headers"), "utf8"), "/auth/health") as Map<string, string>).get("content-security-policy");
    assert.ok(csp);
    assert.equal(health.headers.get("content-security-policy"), csp);
    const config = await worker.fetch(new Request("https://sosie.page/auth/config"), env, ctx);
    const { clientId } = JSON.parse(readFileSync(join(SITE, "auth.json"), "utf8")) as { clientId: string };
    assert.equal(((await config.json()) as { clientId: string }).clientId, clientId);
    assert.equal(await (await worker.fetch(new Request("https://sosie.page/"), env, ctx)).text(), "asset");
  } finally {
    delete process.env.SOSIE_BUILD_SHA;
    rmSync(out, { recursive: true, force: true });
  }
});

test("SOSIE_AUTH_CLIENT_ID replaces the client id of auth.json, and an invalid one fails the build", async () => {
  const out = mkdtempSync(join(tmpdir(), "sosie-auth-"));
  process.env.SOSIE_BUILD_SHA = "cd".repeat(20);
  try {
    process.env.SOSIE_AUTH_CLIENT_ID = "Ov23liPREVIEWCLIENT01";
    await writeWorker(SITE, out);
    const worker = (await import(`${pathToFileURL(join(out, "_worker.js")).href}?preview`)).default as {
      fetch(request: Request, env: Env, ctx: Context): Promise<Response>;
    };
    const config = await worker.fetch(new Request("https://sosie.page/auth/config"), { ASSETS: { fetch: async () => new Response("") } }, { waitUntil: () => {} });
    assert.equal(((await config.json()) as { clientId: string }).clientId, "Ov23liPREVIEWCLIENT01");
    process.env.SOSIE_AUTH_CLIENT_ID = "not an id";
    await assert.rejects(writeWorker(SITE, out), /no OAuth client id/);
  } finally {
    delete process.env.SOSIE_BUILD_SHA;
    delete process.env.SOSIE_AUTH_CLIENT_ID;
    rmSync(out, { recursive: true, force: true });
  }
});
