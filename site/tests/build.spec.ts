import { spawnSync } from "node:child_process";
import { copyFileSync, cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { expect, test } from "@playwright/test";
import { installTabs } from "../plugins/repo.ts";
import { defaults, generate, load, verify } from "../scripts/renders.ts";
import { LOCK, SLOTS, slots, topLevel } from "../../tools/slots.mjs";
import { siteHeaders } from "./headers.ts";

const site = resolve(".");
const root = resolve("..");
const lock: Record<string, string> = JSON.parse(readFileSync(join(root, LOCK), "utf8"));

const scratch = () => mkdtempSync(join(tmpdir(), "sosie-site-"));

test("_headers sets the planned policy on every path", () => {
  expect(siteHeaders()).toEqual({
    "content-security-policy": [
      "default-src 'self'",
      "script-src 'self' 'wasm-unsafe-eval'",
      "worker-src 'self'",
      "connect-src 'self' https://api.github.com https://avatars.githubusercontent.com",
      "img-src 'self' blob: data:",
      "style-src 'self' 'unsafe-hashes' 'sha256-S8qMpvofolR8Mpjy4kQvEm7m1q8clzU4dfDH0AmvZjo='",
      "font-src 'self'",
      "frame-ancestors 'none'",
    ].join("; "),
    "referrer-policy": "no-referrer",
    "x-content-type-options": "nosniff",
  });
});

test("the build holds _headers, one page, llms.txt, licences.txt and no test fixture", () => {
  expect(readFileSync("build/_headers", "utf8")).toBe(readFileSync("static/_headers", "utf8"));
  expect(existsSync("build/csp-check")).toBe(false);
  const html = readdirSync("build", { recursive: true, encoding: "utf8" }).filter((path) => path.endsWith(".html"));
  expect(html).toEqual(["index.html"]);
  expect(readFileSync("build/llms.txt", "utf8")).toBe(readFileSync(join(root, "README.md"), "utf8"));
  const licences = readFileSync("build/licences.txt", "utf8");
  for (const file of ["mona-sans-OFL.txt", "jetbrains-mono-OFL.txt"]) expect(licences).toContain(readFileSync(join("static/fonts", file), "utf8").trimEnd());
  for (const page of html) expect(readFileSync(join("build", page), "utf8")).not.toMatch(/<script(?![^>]*\bsrc=)[^>]*>/);
});

test("the build holds no replay-test path and the shipped module declares Resolve.link without the test constructors", () => {
  expect(readdirSync("build", { recursive: true, encoding: "utf8" }).filter((path) => path.includes("replay-test"))).toEqual([]);
  const types = readFileSync("build/wasm/sosie_web.d.ts", "utf8");
  expect(types).toMatch(/static link\(url: string, now_ms: number\): Resolve;/);
  expect(types).not.toMatch(/\b(spec|calls)\(/);
});

test("each engine project lists the four transport spec files", () => {
  const list = spawnSync("node_modules/.bin/playwright", ["test", "--list", "--reporter=json"], { encoding: "utf8", maxBuffer: 1 << 26 });
  expect(list.status, list.stderr).toBe(0);
  type Suite = { file: string; specs: Array<{ tests: Array<{ projectName: string }> }>; suites?: Suite[] };
  const listed = new Map<string, Set<string>>();
  const walk = (suite: Suite) => {
    for (const spec of suite.specs) for (const t of spec.tests) listed.set(t.projectName, (listed.get(t.projectName) ?? new Set()).add(suite.file));
    for (const inner of suite.suites ?? []) walk({ ...inner, file: suite.file });
  };
  for (const suite of JSON.parse(list.stdout).suites as Suite[]) walk(suite);
  for (const project of ["chromium", "firefox", "webkit"]) {
    for (const file of ["transport.served.spec.ts", "replay.served.spec.ts", "cooldown.served.spec.ts", "memory.served.spec.ts"]) {
      expect(listed.get(project), `${project} ${file}`).toContain(file);
    }
  }
});

test("the home page text, hidden panels included, stays in the range of the subset site fonts", async ({ page }) => {
  await page.setContent(readFileSync("build/index.html", "utf8").replace(/<script\b[\s\S]*?<\/script>/g, ""));
  const text = await page.evaluate(() => document.body.textContent ?? "");
  expect([...new Set(text)].filter((char) => !/[\x20-\x7E\u2026\n\t]/.test(char))).toEqual([]);
});

test("a broken internal link fails the build", () => {
  const copy = scratch();
  try {
    for (const entry of readdirSync(root)) {
      if (![".git", "site", "target"].includes(entry)) symlinkSync(join(root, entry), join(copy, entry));
    }
    for (const entry of ["src", "static", "plugins", "scripts", "renders.json", "renders.lock.json", "chart.json", "package.json", "tsconfig.json", "vite.config.ts"]) {
      cpSync(join(site, entry), join(copy, "site", entry), { recursive: true });
    }
    symlinkSync(join(site, "node_modules"), join(copy, "site/node_modules"));
    mkdirSync(join(copy, "site/src/routes/broken"));
    writeFileSync(join(copy, "site/src/routes/broken/+page.svelte"), '<a href="/nowhere">gone</a>\n');
    const build = spawnSync("bun", ["run", "build"], {
      cwd: join(copy, "site"),
      encoding: "utf8",
      env: { ...process.env, SOSIE_BUILD_SHA: "0".repeat(40) },
    });
    expect(build.stdout + build.stderr).toContain("renders: 32 files match");
    expect(build.status).not.toBe(0);
    expect(build.stdout + build.stderr).toContain("/nowhere");
  } finally {
    rmSync(copy, { recursive: true, force: true });
  }
});

test("every slot input parses as the planned kind and page", async () => {
  const sosie = await load(defaults().wasm);
  const kinds = Object.fromEntries(
    slots(root).map((slot) => {
      if (slot.export === "chart") return [slot.id, "chart"];
      const bytes = new TextEncoder().encode(slot.input);
      expect(sosie.text(bytes), slot.id).not.toBe("");
      const surface = JSON.parse(slot.input);
      return [slot.id, surface.page ? `${surface.kind}, ${surface.page}` : surface.kind];
    }),
  );
  expect(kinds).toEqual({
    hero: "review-comment",
    "issue-comment": "comment, issue",
    "pull-request-comment": "comment, pull",
    "markdown-body": "markdown",
    review: "review",
    "review-comment": "review-comment",
    "metric-chart": "chart",
  });
});

test("the built renders equal their lock", () => {
  expect(verify("build/renders", lock)).toEqual([]);
  expect(Object.keys(lock)).toHaveLength(32);
});

test("each built WebP draws the same canvas pixels as its locked PNG", async ({ page }) => {
  const pngs = Object.keys(lock).filter((file) => file.endsWith(".png"));
  expect(pngs).toHaveLength(16);
  for (const png of pngs) {
    const webp = png.replace(/\.png$/, ".webp");
    const url = (file: string, type: string) => `data:${type};base64,${readFileSync(join("build/renders", file)).toString("base64")}`;
    const decoded = await page.evaluate(
      async (sources) => {
        const decode = async (source: string) => {
          const bitmap = await createImageBitmap(await (await fetch(source)).blob(), { premultiplyAlpha: "none", colorSpaceConversion: "none" });
          const context = new OffscreenCanvas(bitmap.width, bitmap.height).getContext("2d")!;
          context.drawImage(bitmap, 0, 0);
          return { size: `${bitmap.width}x${bitmap.height}`, data: context.getImageData(0, 0, bitmap.width, bitmap.height).data };
        };
        const [png, webp] = [await decode(sources.png), await decode(sources.webp)];
        return { png: png.size, webp: webp.size, differing: png.data.filter((value, index) => value !== webp.data[index]).length };
      },
      { png: url(png, "image/png"), webp: url(webp, "image/webp") },
    );
    expect(decoded, webp).toEqual({ png: decoded.png, webp: decoded.png, differing: 0 });
  }
});

test("a built PNG swapped for another decodable PNG of the same size fails the lock check", () => {
  const copy = scratch();
  try {
    cpSync("build/renders", copy, { recursive: true });
    copyFileSync(join(copy, "hero-390-dark.png"), join(copy, "hero-390-light.png"));
    expect(verify(copy, lock)).toEqual([expect.stringContaining("hero-390-light.png: ")]);
  } finally {
    rmSync(copy, { recursive: true, force: true });
  }
});

async function generateWith(change: (slot: Record<string, unknown>) => Record<string, unknown>): Promise<string> {
  const copy = scratch();
  try {
    const list = JSON.parse(readFileSync(join(root, SLOTS), "utf8"));
    list.slots[1] = change(list.slots[1]);
    const file = join(copy, "renders.json");
    writeFileSync(file, JSON.stringify(list));
    await generate({ ...defaults(), slots: file, out: join(copy, "out") });
    return "built";
  } catch (error) {
    return String(error);
  } finally {
    rmSync(copy, { recursive: true, force: true });
  }
}

test("a generator input with a changed width fails the lock check", async () => {
  const outcome = await generateWith((slot) => ({ ...slot, widths: [391] }));
  expect(outcome).toContain("issue-comment-390-light.png: missing");
  expect(outcome).toContain("issue-comment-391-light.png: not in site/renders.lock.json");
});

test("a slot whose fixture is outside the parity suite fails the build", async () => {
  const fallback = "f03-task-list";
  expect(JSON.parse(readFileSync(join(root, `tests/fixtures/github/markdown/${fallback}.json`), "utf8")).suite).toBe("fallback");
  const outcome = await generateWith((slot) => ({ ...slot, build: "markdown", blocks: [["m55-release-notes", 0], [fallback, 0]] }));
  expect(outcome).toContain(`${fallback}: fixture is not in the parity suite`);
});

test("the Markdown slot splits a fixture into its top-level blocks and keeps a nested block whole", () => {
  const html = (fixture: string): string => JSON.parse(readFileSync(join(root, `tests/fixtures/github/markdown/${fixture}.json`), "utf8")).markdownHtml;
  const tags = (fixture: string) => topLevel(html(fixture)).map((block: string) => block.match(/^<(\w+)/)?.[1]);
  expect(tags("m55-release-notes")).toEqual(["h3", "ul", "h3", "ul", "p"]);
  expect(tags("m26-list-code")).toEqual(["ul"]);
  expect(tags("m39-shell")).toEqual(["div"]);
  expect(topLevel(html("m04-hard-break"))).toEqual([html("m04-hard-break")]);
});

test("each archive tab puts an executable sosie on the PATH from an archive laid out like tools/release/package.sh", () => {
  const tabs = installTabs(root).filter((tab) => tab.command.startsWith("curl "));
  expect(tabs.map((tab) => tab.label)).toEqual(["macOS arm64", "Linux x64"]);
  for (const tab of tabs) {
    const dir = scratch();
    const name = tab.command.match(/\/(sosie-[^/\s]+)\.tar\.gz /)![1]!;
    mkdirSync(join(dir, "stage", name), { recursive: true });
    writeFileSync(join(dir, "stage", name, "sosie"), "#!/bin/sh\necho sosie\n", { mode: 0o755 });
    expect(spawnSync("tar", ["-czf", join(dir, `${name}.tar.gz`), "-C", join(dir, "stage"), name]).status).toBe(0);
    const bin = join(dir, "bin");
    const command = tab.command.replace(/^curl -fsSL \S+/, `cat ${name}.tar.gz`).replaceAll("sudo ", "").replaceAll("/usr/local/bin", bin);
    const run = spawnSync("sh", ["-c", command], { cwd: dir, encoding: "utf8" });
    expect(run.status, run.stderr).toBe(0);
    expect(spawnSync(join(bin, "sosie"), { encoding: "utf8" }).stdout).toBe("sosie\n");
    rmSync(dir, { recursive: true, force: true });
  }
});

test("a Cargo.toml version that the README's install commands or archive table do not match fails the install tabs", () => {
  const copy = scratch();
  mkdirSync(join(copy, "crates/sosie-cli"), { recursive: true });
  copyFileSync(join(root, "README.md"), join(copy, "README.md"));
  copyFileSync(join(root, "crates/sosie-cli/Cargo.toml"), join(copy, "crates/sosie-cli/Cargo.toml"));
  mkdirSync(join(copy, "tools/release"), { recursive: true });
  copyFileSync(join(root, "tools/release/targets.json"), join(copy, "tools/release/targets.json"));
  const cargo = readFileSync(join(root, "Cargo.toml"), "utf8");
  const readme = readFileSync(join(root, "README.md"), "utf8");
  const version = cargo.match(/^version = "(.+)"$/m)![1]!;
  const next = version.replace(/^(\d+)\.(\d+)\.\d+$/, (_, major, minor) => `${major}.${Number(minor) + 1}.0`);
  writeFileSync(join(copy, "Cargo.toml"), cargo);
  expect(installTabs(copy).length).toBe(3);
  writeFileSync(join(copy, "Cargo.toml"), cargo.replace(`version = "${version}"`, `version = "${next}"`));
  expect(() => installTabs(copy)).toThrow(`the Install section downloads v${version}, Cargo.toml is at v${next}`);
  writeFileSync(join(copy, "README.md"), readme.replaceAll(`v${version}`, `v${next}`));
  expect(() => installTabs(copy)).toThrow(`the Install section downloads sosie-${version}-darwin-arm64.tar.gz, the v${next} release packs sosie-${next}-darwin-arm64.tar.gz`);
  writeFileSync(join(copy, "README.md"), readme.replaceAll(`v${version}`, `v${next}`).replaceAll(`sosie-${version}-darwin-arm64`, `sosie-${next}-darwin-arm64`));
  expect(() => installTabs(copy)).toThrow(`the Install table lists sosie-${version}-linux-x64.tar.gz for "Linux x86-64, glibc 2.35 or newer", the v${next} release packs sosie-${next}-linux-x64.tar.gz`);
  writeFileSync(join(copy, "README.md"), readme.replaceAll(`v${version}`, `v${next}`).replaceAll(`sosie-${version}-`, `sosie-${next}-`));
  expect(installTabs(copy).length).toBe(3);
  rmSync(copy, { recursive: true, force: true });
});
