import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { ROUTES } from "./site-artifact.mjs";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const WRANGLER = join(root, "site/node_modules/.bin/wrangler");
const MARKER = "SOSIE_OUTSIDE_ARTIFACT_MARKER";

const freePort = () =>
  new Promise((resolve) => {
    const server = createServer().listen(0, "127.0.0.1", () => {
      const { port } = server.address();
      server.close(() => resolve(port));
    });
  });

async function pagesDev(build, args) {
  const port = await freePort();
  const cwd = mkdtempSync(join(tmpdir(), "wrangler-cwd-"));
  const child = spawn(WRANGLER, ["pages", "dev", build, "--ip", "127.0.0.1", "--port", String(port), "--show-interactive-dev-session=false", ...args], {
    cwd,
    env: { ...process.env, CLOUDFLARE_API_TOKEN: "fake-token-for-test", CLOUDFLARE_ACCOUNT_ID: "0".repeat(32), WRANGLER_SEND_METRICS: "false", CI: "true" },
  });
  let output = "";
  child.stdout.on("data", (chunk) => (output += chunk));
  child.stderr.on("data", (chunk) => (output += chunk));
  const exited = new Promise((resolve) => child.on("exit", (code) => resolve(code)));
  const deadline = Date.now() + 60_000;
  let served;
  while (Date.now() < deadline) {
    const code = await Promise.race([exited, new Promise((resolve) => setTimeout(() => resolve(undefined), 250))]);
    if (code !== undefined) {
      rmSync(cwd, { recursive: true, force: true });
      return { code, output, served };
    }
    served = await fetch(`http://127.0.0.1:${port}/auth/probe`).then((response) => response.text(), () => undefined);
    if (served !== undefined) break;
  }
  child.kill("SIGTERM");
  await exited;
  rmSync(cwd, { recursive: true, force: true });
  return { code: undefined, output, served };
}

test("Wrangler without bundling refuses a _worker.js that imports a file from outside the artifact", { timeout: 90_000 }, async () => {
  const dir = mkdtempSync(join(tmpdir(), "no-bundle-"));
  try {
    writeFileSync(join(dir, "sentinel.txt"), MARKER);
    const build = join(dir, "artifact/build");
    mkdirSync(build, { recursive: true });
    writeFileSync(join(build, "index.html"), "<!doctype html><title>fixture</title>\n");
    writeFileSync(join(build, "_routes.json"), ROUTES);
    writeFileSync(join(build, "_worker.js"), 'import marker from "fixture.txt";\nexport default { fetch: () => new Response(marker) };\n');
    writeFileSync(join(build, "tsconfig.json"), JSON.stringify({ compilerOptions: { baseUrl: ".", paths: { "fixture.txt": ["../../sentinel.txt"] } } }));

    const { code, output, served } = await pagesDev(build, ["--no-bundle"]);
    assert.equal(served, undefined, "the worker answered a request");
    assert.notEqual(code, 0);
    assert.match(output, /_worker\.js is not being bundled by Wrangler but it is importing from another file/);
    assert.doesNotMatch(output, new RegExp(MARKER));
    assert.doesNotMatch(output, /fake-token-for-test/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
