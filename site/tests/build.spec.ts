import { spawnSync } from "node:child_process";
import { cpSync, existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, symlinkSync, writeFileSync, mkdirSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { expect, test } from "@playwright/test";

const site = resolve(".");
const root = resolve("..");

test("the build holds _headers and no test fixture", () => {
  expect(readFileSync("build/_headers", "utf8")).toBe(readFileSync("static/_headers", "utf8"));
  expect(existsSync("build/csp-check")).toBe(false);
  const html = readdirSync("build", { recursive: true, encoding: "utf8" }).filter((path) => path.endsWith(".html"));
  expect(html.sort()).toEqual(["index.html", "licences.html"]);
  for (const page of html) expect(readFileSync(join("build", page), "utf8")).not.toMatch(/<script(?![^>]*\bsrc=)[^>]*>/);
});

test("a broken internal link fails the build", () => {
  const copy = mkdtempSync(join(tmpdir(), "sosie-site-"));
  try {
    for (const entry of readdirSync(root)) {
      if (![".git", "site", "target"].includes(entry)) symlinkSync(join(root, entry), join(copy, entry));
    }
    for (const entry of ["src", "static", "plugins", "package.json", "tsconfig.json", "vite.config.ts"]) {
      cpSync(join(site, entry), join(copy, "site", entry), { recursive: true });
    }
    symlinkSync(join(site, "node_modules"), join(copy, "site/node_modules"));
    mkdirSync(join(copy, "site/src/routes/broken"));
    writeFileSync(join(copy, "site/src/routes/broken/+page.svelte"), '<a href="/nowhere">gone</a>\n');
    const build = spawnSync("bun", ["run", "build"], { cwd: join(copy, "site"), encoding: "utf8" });
    expect(build.status).not.toBe(0);
    expect(build.stdout + build.stderr).toContain("/nowhere");
  } finally {
    rmSync(copy, { recursive: true, force: true });
  }
});
