import { spawnSync } from "node:child_process";
import { copyFileSync, cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { expect, test } from "@playwright/test";
import { release } from "../plugins/readme.ts";
import { ICU_LICENCE, installTabs } from "../plugins/repo.ts";
import { WHEN_TO_USE } from "../src/lib/agents.ts";
import { OPERATOR } from "../src/lib/legal.ts";
import { PAGES } from "../src/lib/pages.ts";
import { defaults, generate, load, registerPacks, verify } from "../scripts/renders.ts";
import { LOSS } from "../../tools/loss.mjs";
import { MODULE, PACKED } from "../../tools/site-artifact.mjs";
import { images, LOCK, SLOTS, slots, topLevel } from "../../tools/slots.mjs";
import { MIRROR, mirrorTwins } from "../plugins/markdown-mirror.ts";
import { BUILDS, variant } from "../plugins/demo.ts";
import { headerRules } from "./headers.ts";
import { createHash } from "node:crypto";
import { PACK_FILES, type Assets } from "../src/lib/sosie/assets.ts";
import { ASSETS } from "../src/lib/sosie/assets.gen.ts";
import { adopt, baked, deviceRecord, type Fetched } from "./bench/record.ts";

const site = resolve(".");
const root = resolve("..");
const lock: Record<string, string> = JSON.parse(readFileSync(join(root, LOCK), "utf8"));

const scratch = () => mkdtempSync(join(tmpdir(), "sosie-site-"));

test("_headers sets the planned policy on every path, caches hashed assets for a year and types the Markdown twins", () => {
  const webkitPlainText = createHash("sha256").update("word-wrap: break-word; white-space: pre-wrap;").digest("base64");
  expect(headerRules()).toEqual({
    "/*": {
      "content-security-policy": [
        "default-src 'self'",
        "script-src 'self' 'wasm-unsafe-eval'",
        "worker-src 'self'",
        "connect-src 'self' https://api.github.com https://avatars.githubusercontent.com",
        "img-src 'self' blob: data:",
        `style-src 'self' 'unsafe-hashes' 'sha256-S8qMpvofolR8Mpjy4kQvEm7m1q8clzU4dfDH0AmvZjo=' 'sha256-${webkitPlainText}'`,
        "font-src 'self' data:",
        "frame-ancestors 'none'",
      ].join("; "),
      "referrer-policy": "no-referrer",
      "x-content-type-options": "nosniff",
      "strict-transport-security": "max-age=63072000; includeSubDomains",
    },
    "/install": { "content-type": "text/plain; charset=utf-8", "cache-control": "public, max-age=300" },
    "/install.ps1": { "content-type": "text/plain; charset=utf-8", "cache-control": "public, max-age=300" },
    "/_app/immutable/*": { "cache-control": "public, max-age=31536000, immutable" },
    "/demo/*": { "cache-control": "public, max-age=31536000, immutable" },
    "/index.md": { "content-type": "text/markdown; charset=utf-8", link: '<https://sosie.page/>; rel="canonical"' },
    "/_md/*": { "content-type": "text/markdown; charset=utf-8" },
    ...Object.fromEntries(
      PAGES.map((page) => [`${page.path}.md`, { "content-type": "text/markdown; charset=utf-8", link: `<https://sosie.page${page.path}>; rel="canonical"` }]),
    ),
  });
});

test("the build holds _headers, the home and 404 pages, the agent files and no test fixture", () => {
  expect(readFileSync("build/_headers", "utf8")).toBe(readFileSync("static/_headers", "utf8"));
  expect(existsSync("build/csp-check")).toBe(false);
  const html = readdirSync("build", { recursive: true, encoding: "utf8" }).filter((path) => path.endsWith(".html") && !path.startsWith(`${MIRROR}/`));
  expect(html.toSorted()).toEqual(["404.html", "about.html", "contact.html", "index.html", "privacy.html"]);
  const repository = /https:\/\/(github\.com\/stickerdaniel\/sosie\/(blob|tree)|raw\.githubusercontent\.com\/stickerdaniel\/sosie)\/main\//g;
  const llms = readFileSync("build/llms.txt", "utf8").replace(repository, "");
  expect(llms).toContain(`${WHEN_TO_USE}## Install`);
  expect(llms).not.toMatch(/^\[!\[/m);
  expect(llms.replace(WHEN_TO_USE, "")).toBe(readFileSync(join(root, "README.md"), "utf8").replace(/^(?:\[!\[.*\n)+\n/m, ""));
  const licences = readFileSync("build/licences.txt", "utf8");
  for (const file of ["mona-sans-OFL.txt", "jetbrains-mono-OFL.txt"]) expect(licences).toContain(readFileSync(join("src/lib/fonts", file), "utf8").trimEnd());
  expect(licences).toContain(readFileSync(join(root, ICU_LICENCE), "utf8").trimEnd());
  for (const page of html) expect(readFileSync(join("build", page), "utf8")).not.toMatch(/<script(?![^>]*\b(src=|type="application\/ld\+json"))[^>]*>/);
  expect(readFileSync("build/robots.txt", "utf8")).toBe("User-agent: *\nAllow: /\n\nSitemap: https://sosie.page/sitemap.xml\n");
  const sitemap = readFileSync("build/sitemap.xml", "utf8");
  for (const path of ["/", ...PAGES.map((page) => page.path)]) expect(sitemap).toContain(`<loc>https://sosie.page${path}</loc>`);
});

test("_md holds every Markdown twin under its page name and a Markdown 404 that links the page index", () => {
  const twins = readdirSync("build", { recursive: true, encoding: "utf8" }).filter((path) => path.endsWith(".md"));
  expect(twins).toContain("index.md");
  for (const twin of twins) expect(readFileSync(join("build", MIRROR, twin.replace(/\.md$/, ".html")), "utf8"), twin).toBe(readFileSync(join("build", twin), "utf8"));
  const notFound = readFileSync(join("build", MIRROR, "404.html"), "utf8");
  expect(notFound).toMatch(/^# 404 Not Found\n/);
  expect(notFound).toContain("(https://sosie.page/llms.txt)");
});

test("the mirror step takes any twin a new page adds, nested ones included", () => {
  const out = scratch();
  for (const [path, text] of [["about.md", "# About\n"], ["docs/usage.md", "# Usage\n"], ["index.md", "# Home\n"], ["llms.txt", "index\n"]]) {
    mkdirSync(join(out, path, ".."), { recursive: true });
    writeFileSync(join(out, path), text!);
  }
  mirrorTwins(out);
  expect(readdirSync(join(out, MIRROR), { recursive: true, encoding: "utf8" }).filter((path) => path.endsWith(".html")).toSorted()).toEqual(["404.html", "about.html", "docs/usage.html", "index.html"]);
  expect(readFileSync(join(out, MIRROR, "docs/usage.html"), "utf8")).toBe("# Usage\n");
  rmSync(out, { recursive: true });
});

for (const { path } of PAGES) for (const dir of [BUILDS.flag.dir, BUILDS.other.dir]) {
  test(`${dir}${path}.md carries the headings and paragraphs of ${path}`, async ({ page }) => {
    await page.setContent(readFileSync(`${dir}${path}.html`, "utf8").replace(/<script\b[\s\S]*?<\/script>/g, ""));
    const markdown = readFileSync(`${dir}${path}.md`, "utf8");
    const texts = await page.locator("article :is(h1, h2, p)").allTextContents();
    const prose = (await page.locator("article").textContent())!.replace(/\s+/g, " ").trim();
    expect(prose.length, "a trust page holds at least 500 characters of its own text").toBeGreaterThanOrEqual(500);
    for (const text of texts) expect(markdown.replace(/\[([^\]]+)\]\([^)]+\)/g, "$1")).toContain(text.trim());
    await expect(page.locator('link[rel="alternate"][type="text/markdown"]')).toHaveAttribute("href", `https://sosie.page${path}.md`);
  });
}

test("index.md carries the home page's headings, lede, tiles and every install command", async ({ page }) => {
  await page.setContent(readFileSync("build/index.html", "utf8").replace(/<script\b[\s\S]*?<\/script>/g, ""));
  const markdown = readFileSync("build/index.md", "utf8");
  const texts = await page.locator("h1, h1 + p, h2, h2 + p, h3, figcaption p").allTextContents();
  expect(texts.length).toBeGreaterThan(10);
  for (const text of texts) expect(markdown).toContain(text.trim());
  for (const tab of installTabs(root)) expect(markdown).toContain(`### ${tab.label}\n\n\`\`\`${tab.shell}\n${tab.command}\n\`\`\``);
  expect(markdown).toContain("```powershell\nirm https://sosie.page/install.ps1 | iex\n```");
  expect(markdown).toMatch(/^---\ntitle: "sosie: Render GitHub PRs and issues for human approval"\n/);
  for (const guide of [markdown, readFileSync("build/llms.txt", "utf8")]) {
    expect(guide).toContain("https://github.com/stickerdaniel/sosie/blob/main/docs/install.md#update");
  }
});

test("the static hero links to the repository file that draws it", async ({ page }) => {
  const { dir } = variant(site, "off");
  await page.setContent(readFileSync(join(dir, "index.html"), "utf8").replace(/<script\b[\s\S]*?<\/script>/g, ""));
  const href = await page.locator("img[data-hero]").locator("xpath=ancestor::div[.//a][1]//a").first().getAttribute("href");
  const prefix = `${release(root).repository}/blob/main/`;
  expect(href?.startsWith(prefix), href ?? "no link").toBe(true);
  const input = readFileSync(join(root, href!.slice(prefix.length)));
  const sosie = await load(defaults().wasm);
  registerPacks(sosie, root, input, 1011);
  const rendered = sosie.render(input, sosie.Theme.Light, sosie.Format.Png, 1011);
  const bytes = Buffer.from(rendered.bytes);
  rendered.free();
  expect(sha256(bytes)).toBe(sha256(readFileSync(join(dir, "renders/hero-1011-light.png"))));
});

test("the home page head names its canonical URL, Markdown twin, social image and JSON-LD", async ({ page }) => {
  const html = readFileSync("build/index.html", "utf8");
  await page.setContent(html.replace(/<script(?![^>]*type="application\/ld\+json")\b[\s\S]*?<\/script>/g, ""));
  const head = page.locator("head");
  expect(await page.title()).toBe("sosie: Render GitHub PRs and issues for human approval");
  await expect(head.locator('link[rel="canonical"]')).toHaveAttribute("href", "https://sosie.page/");
  await expect(head.locator('link[rel="alternate"][type="text/markdown"]')).toHaveAttribute("href", "https://sosie.page/index.md");
  await expect(head.locator('link[rel="alternate"][href="https://sosie.page/llms.txt"]')).toHaveCount(1);
  const og = await head.locator('meta[property^="og:"], meta[name^="twitter:"]').evaluateAll((metas) =>
    Object.fromEntries(metas.map((meta) => [meta.getAttribute("property") ?? meta.getAttribute("name"), meta.getAttribute("content")])),
  );
  expect(og).toMatchObject({
    "og:url": "https://sosie.page/",
    "og:title": "sosie: Render GitHub PRs and issues for human approval",
    "twitter:title": "sosie: Render GitHub PRs and issues for human approval",
    "og:image": "https://sosie.page/renders/hero-1011-light.png",
    "twitter:card": "summary_large_image",
    "twitter:image": "https://sosie.page/renders/hero-1011-light.png",
  });
  const png = readFileSync("build/renders/hero-1011-light.png");
  expect([og["og:image:width"], og["og:image:height"]]).toEqual([String(png.readUInt32BE(16)), String(png.readUInt32BE(20))]);
  const graph = JSON.parse(await head.locator('script[type="application/ld+json"]').textContent() ?? "")["@graph"];
  expect(graph.map((node: { "@type": string }) => node["@type"])).toEqual(["WebSite", "SoftwareApplication", "Organization"]);
  expect(graph[0].url).toBe("https://sosie.page/");
  expect(graph[1].softwareVersion).toBe(release(root).version.slice(1));
  expect(graph[2]).toMatchObject({
    "@id": graph[0].publisher["@id"],
    contactPoint: { "@type": "ContactPoint", contactType: "customer support", email: OPERATOR.email },
    address: { "@type": "PostalAddress", streetAddress: "Jülicher Str. 209q/s", postalCode: "52070", addressLocality: "Aachen", addressCountry: "DE" },
  });
});

test("the 404 page keeps crawlers out and links home", () => {
  const html = readFileSync("build/404.html", "utf8");
  expect(html).toContain('<meta name="robots" content="noindex"');
  expect(html).not.toContain('rel="canonical"');
  expect(html).not.toContain("application/ld+json");
  expect(html).toMatch(/<a href="\/"[^>]*>Go to the home page<\/a>/);
});

test("the build holds no replay-test path and the shipped module declares Resolve.link without the test constructors", () => {
  expect(readdirSync("build", { recursive: true, encoding: "utf8" }).filter((path) => path.includes("replay-test"))).toEqual([]);
  const types = readFileSync("build/wasm/sosie_web.d.ts", "utf8");
  expect(types).toMatch(/static link\(url: string, now_ms: number\): Resolve;/);
  expect(types).not.toMatch(/\b(spec|calls)\(/);
});

function listed(config?: string): Map<string, Set<string>> {
  const list = spawnSync("node_modules/.bin/playwright", ["test", "--list", "--reporter=json", ...(config ? ["--config", config] : [])], { encoding: "utf8", maxBuffer: 1 << 26 });
  expect(list.status, list.stderr).toBe(0);
  type Suite = { file: string; specs: Array<{ tests: Array<{ projectName: string }> }>; suites?: Suite[] };
  const listed = new Map<string, Set<string>>();
  const walk = (suite: Suite) => {
    for (const spec of suite.specs) for (const t of spec.tests) listed.set(t.projectName, (listed.get(t.projectName) ?? new Set()).add(suite.file));
    for (const inner of suite.suites ?? []) walk({ ...inner, file: suite.file });
  };
  for (const suite of JSON.parse(list.stdout).suites as Suite[]) walk(suite);
  return listed;
}

test("each engine project lists the served spec files, and only the bench config lists the bench", () => {
  const served = listed();
  for (const project of ["chromium", "firefox", "webkit"]) {
    for (const file of ["transport.served.spec.ts", "replay.served.spec.ts", "cooldown.served.spec.ts", "memory.served.spec.ts", "demo.served.spec.ts", "demo-ui.served.spec.ts", "flag-off.served.spec.ts"]) {
      expect(served.get(project), `${project} ${file}`).toContain(file);
    }
  }
  expect(served.get("build")).toEqual(new Set(["build.spec.ts", "install.spec.ts", "variants.spec.ts"]));
  for (const files of served.values()) {
    expect(files).not.toContain("demo.bench.spec.ts");
    expect(files).not.toContain("device.bench.spec.ts");
  }
  const bench = listed("playwright.bench.config.ts");
  expect([...bench.keys()].toSorted()).toEqual(["chromium", "firefox", "webkit"]);
  for (const files of bench.values()) expect([...files]).toEqual(["demo.bench.spec.ts"]);
  const device = listed("playwright.device.config.ts");
  expect([...device.keys()].toSorted()).toEqual(["chromium-desktop", "chromium-mobile", "firefox-desktop", "firefox-mobile", "webkit-desktop", "webkit-mobile"]);
  for (const files of device.values()) expect([...files]).toEqual(["device.bench.spec.ts"]);
});

const sha256 = (bytes: Uint8Array) => createHash("sha256").update(bytes).digest("hex");
const lazyRows = [
  ...JSON.parse(readFileSync(join(root, "assets/fonts.lock.json"), "utf8")).fonts,
  ...JSON.parse(readFileSync(join(root, "assets/dictionaries.lock.json"), "utf8")).dictionaries,
] as Array<{ file: string; bytes: number; sha256: string }>;

function planned(wasm: string): Assets {
  const script = `import { defaults, plan } from "./scripts/demo.ts"; const p = await plan({ ...defaults(), wasm: ${JSON.stringify(wasm)} }); console.log(JSON.stringify(p.assets));`;
  const run = spawnSync("bun", ["-e", script], { encoding: "utf8" });
  expect(run.status, run.stderr).toBe(0);
  return JSON.parse(run.stdout);
}

function glueCopy(): string {
  const dir = scratch();
  cpSync("static/wasm", dir, { recursive: true });
  return dir;
}

test("build/demo holds exactly the files ASSETS names, each named by its own hash or its lock row", () => {
  const files = readdirSync("build/demo").toSorted();
  const named = [ASSETS.worker, ASSETS.wasm.url, ...PACK_FILES.map((file) => ASSETS.packs[file].url)].map((url) => url.slice("/demo/".length));
  expect(files).toEqual(named.toSorted());
  for (const url of [ASSETS.worker, ASSETS.wasm.url]) {
    const bytes = readFileSync(join("build", url));
    expect(url, url).toContain(`.${sha256(bytes).slice(0, 16)}.`);
  }
  expect(sha256(readFileSync(join("build", ASSETS.wasm.url)))).toBe(ASSETS.wasm.sha256);
  expect(ASSETS.wasm.url.slice(1), "the deploy packs the module under this name").toMatch(MODULE);
  expect(files.filter((file) => `demo/${file}`.startsWith(PACKED)), "files that the deploy serves with Content-Encoding: br").toEqual([ASSETS.wasm.url.slice("/demo/".length)]);
  for (const file of PACK_FILES) {
    const row = lazyRows.find((r) => r.file === file)!;
    const bytes = readFileSync(join("build", ASSETS.packs[file].url));
    expect({ bytes: bytes.length, sha256: sha256(bytes) }, file).toEqual({ bytes: row.bytes, sha256: row.sha256 });
    expect(ASSETS.packs[file]).toMatchObject({ bytes: row.bytes, sha256: row.sha256 });
  }
});

test("demo.ts writes the same files from the site and the repository root, and removes a stale one", () => {
  const snapshot = () => Object.fromEntries([...readdirSync("static/demo").toSorted().map((file) => [file, sha256(readFileSync(join("static/demo", file)))]), ["assets.gen.ts", sha256(readFileSync("src/lib/sosie/assets.gen.ts"))]]);
  const demo = (cwd = site) => {
    const run = spawnSync("bun", [join(site, "scripts/demo.ts")], { encoding: "utf8", cwd });
    expect(run.status, run.stderr).toBe(0);
  };
  demo();
  const first = snapshot();
  writeFileSync("static/demo/worker.0000000000000000.js", "stale");
  demo(root);
  expect(snapshot()).toEqual(first);
});

test("a module with an extra custom section gets a new name and leaves the worker name unchanged", () => {
  const before = planned(resolve("static/wasm"));
  const dir = glueCopy();
  const module = join(dir, "sosie_web_bg.wasm");
  writeFileSync(module, Buffer.concat([readFileSync(module), Buffer.from([0x00, 0x05, 0x04, 0x74, 0x65, 0x73, 0x74])]));
  const after = planned(dir);
  expect(after.wasm.url).not.toBe(before.wasm.url);
  expect(after.wasm.sha256).toBe(sha256(readFileSync(module)));
  expect(after.wasm.url).toContain(`.${after.wasm.sha256.slice(0, 16)}.`);
  expect(after.worker).toBe(before.worker);
});

test("a glue change inside __wbg_init changes the worker bundle and its name", () => {
  const before = planned(resolve("static/wasm"));
  const dir = glueCopy();
  const glue = join(dir, "sosie_web.js");
  const source = readFileSync(glue, "utf8");
  const head = "async function __wbg_init(module_or_path) {";
  expect(source).toContain(head);
  writeFileSync(glue, source.replace(head, `${head}\n    globalThis.__sosieGlueTest = 1;`));
  const after = planned(dir);
  const bundle = (assets: Assets, wasm: string) => {
    const script = `import { defaults, plan } from "./scripts/demo.ts"; const p = await plan({ ...defaults(), wasm: ${JSON.stringify(wasm)} }); process.stdout.write(Buffer.from(p.files.get(${JSON.stringify(assets.worker.slice("/demo/".length))})));`;
    return spawnSync("bun", ["-e", script], { maxBuffer: 1 << 26 }).stdout;
  };
  const one = bundle(before, resolve("static/wasm"));
  const two = bundle(after, dir);
  expect(one.equals(two)).toBe(false);
  expect(before.worker).toContain(`.${sha256(one).slice(0, 16)}.`);
  expect(after.worker).toContain(`.${sha256(two).slice(0, 16)}.`);
});

for (const file of ["index.html", "404.html", ...PAGES.map((page) => `${page.path.slice(1)}.html`)]) {
  test(`${file} preloads its scripts at low priority after every other link`, () => {
    const head = readFileSync(join("build", file), "utf8").split("</head>")[0]!;
    const links = [...head.matchAll(/<link\b[^>]*>/g)].map(([tag]) => tag);
    const scripts = links.filter((tag) => tag.includes('rel="modulepreload"'));
    expect(scripts.length).toBeGreaterThan(0);
    expect(scripts.filter((tag) => !tag.includes('fetchpriority="low"'))).toEqual([]);
    expect(links.slice(-scripts.length)).toEqual(scripts);
  });
}

test("the build holds no demo test fixture, and the home page names no demo URL", () => {
  const paths = readdirSync("build", { recursive: true, encoding: "utf8" });
  expect(paths.filter((path) => path.startsWith("demo-test") || path.startsWith(join("demo", "faults")))).toEqual([]);
  expect(readFileSync("build/index.html", "utf8")).not.toContain("/demo/");
});

for (const file of ["index.html", "404.html", ...PAGES.map((page) => `${page.path.slice(1)}.html`)]) {
  test(`the text of ${file}, hidden panels included, stays in the range of the subset site fonts`, async ({ page }) => {
    await page.setContent(readFileSync(join("build", file), "utf8").replace(/<script\b[\s\S]*?<\/script>/g, ""));
    const text = await page.evaluate(() => document.body.textContent ?? "");
    expect([...new Set(text)].filter((char) => !/[\x20-\x7E\u00A0-\u00FF\u2026\u2192\n\t]/.test(char))).toEqual([]);
  });
}

test("a broken internal link fails the build", () => {
  const copy = scratch();
  try {
    for (const entry of readdirSync(root)) {
      if (![".git", "site", "target"].includes(entry)) symlinkSync(join(root, entry), join(copy, entry));
    }
    for (const entry of ["src", "static", "plugins", "scripts", "demo.json", "renders.json", "renders.lock.json", "chart.json", "package.json", "tsconfig.json", "vite.config.ts"]) {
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
  const fallback = LOSS.fixture;
  expect(JSON.parse(readFileSync(join(root, `tests/fixtures/github/markdown/${fallback}.json`), "utf8")).suite).toBe("fallback");
  const outcome = await generateWith((slot) => ({ ...slot, build: "markdown", blocks: [["m55-release-notes", 0], [fallback, 0]] }));
  expect(outcome).toContain(`${fallback}: fixture is not in the parity suite`);
});

test("a slot whose render loses content fails the build before the lock check", async () => {
  const list = slots(root);
  const html = JSON.parse(readFileSync(join(root, `tests/fixtures/github/markdown/${LOSS.fixture}.json`), "utf8")).markdownHtml;
  list[1] = { ...list[1]!, input: JSON.stringify({ kind: "markdown", body: { html, origin: "markdown-endpoint" } }) };
  const first = images(list).find((image) => image.slot === list[1])!;
  const copy = scratch();
  try {
    await expect(generate({ ...defaults(), list, out: copy })).rejects.toThrow(
      new Error(`${first.file}: ${LOSS.code}: ${LOSS.element} (render) simplifies the render`),
    );
  } finally {
    rmSync(copy, { recursive: true, force: true });
  }
});

test("the Markdown slot splits a fixture into its top-level blocks and keeps a nested block whole", () => {
  const html = (fixture: string): string => JSON.parse(readFileSync(join(root, `tests/fixtures/github/markdown/${fixture}.json`), "utf8")).markdownHtml;
  const tags = (fixture: string) => topLevel(html(fixture)).map((block: string) => block.match(/^<(\w+)/)?.[1]);
  expect(tags("m55-release-notes")).toEqual(["h3", "ul", "h3", "ul", "p"]);
  expect(tags("m26-list-code")).toEqual(["ul"]);
  expect(tags("m39-shell")).toEqual(["div"]);
  expect(topLevel(html("m04-hard-break"))).toEqual([html("m04-hard-break")]);
});

test("each script tab pipes a script that the site serves into its shell", () => {
  const tabs = installTabs(root);
  expect(tabs.map((tab) => tab.label)).toEqual(["macOS", "Linux", "Windows"]);
  for (const tab of tabs) {
    const path = tab.command.match(/https:\/\/sosie\.page\/(\S+)/)![1]!;
    expect(readFileSync(join("build", path), "utf8")).toBe(readFileSync(join("static", path), "utf8"));
  }
});

test("the install tabs require both scripts and follow stable releases independently of the workspace version", () => {
  const copy = scratch();
  mkdirSync(join(copy, "docs"));
  const cargo = readFileSync(join(root, "Cargo.toml"), "utf8");
  const readme = readFileSync(join(root, "README.md"), "utf8");
  const install = readFileSync(join(root, "docs/install.md"), "utf8");
  const version = cargo.match(/^version = "(.+)"$/m)![1]!;
  const next = version.replace(/^(\d+)\.(\d+)\.\d+$/, (_, major, minor) => `${major}.${Number(minor) + 1}.0`);
  writeFileSync(join(copy, "Cargo.toml"), cargo);
  writeFileSync(join(copy, "README.md"), readme);
  writeFileSync(join(copy, "docs/install.md"), install);
  expect(installTabs(copy).length).toBe(3);
  writeFileSync(join(copy, "README.md"), readme.replace("irm https://sosie.page/install.ps1 | iex", "irm https://example.com/install.ps1 | iex"));
  expect(() => installTabs(copy)).toThrow(`the Manual install section lacks "irm https://sosie.page/install.ps1 | iex"`);
  writeFileSync(join(copy, "README.md"), readme);
  writeFileSync(join(copy, "Cargo.toml"), cargo.replace(`version = "${version}"`, `version = "${next}"`));
  expect(installTabs(copy)).toEqual(installTabs(root));
  writeFileSync(join(copy, "docs/install.md"), install.replace('--tag "$tag"', `--tag v${version}`));
  expect(() => installTabs(copy)).toThrow("use the latest release instead of a fixed version");
  rmSync(copy, { recursive: true, force: true });
});

const META = { run: 1, digest: `sha256:${"0".repeat(64)}`, head: "a".repeat(40), merge: "b".repeat(40) };

function candidate(work: string): { target: string; recorded: string } {
  const target = join(work, "build");
  const recorded = join(work, "recorded");
  mkdirSync(target);
  writeFileSync(join(target, "index.html"), "candidate");
  mkdirSync(recorded);
  writeFileSync(join(recorded, "record.json"), "old record");
  return { target, recorded };
}

function artifactOf(work: string, rename = false): string {
  const dir = join(work, "artifact");
  cpSync("static/demo", join(dir, "build", "demo"), { recursive: true });
  if (rename) {
    const worker = join(dir, "build", ASSETS.worker);
    writeFileSync(worker.replace(/worker\.[0-9a-f]{16}\.js$/, "worker.ffffffffffffffff.js"), readFileSync(worker));
    rmSync(worker);
  }
  return dir;
}

const servedFrom =
  (extracted: string, change: (url: string, answer: Fetched) => Fetched = (_url, answer) => answer) =>
  async (url: string): Promise<Fetched> =>
    change(url, { status: 200, headers: { "content-type": "application/octet-stream", "cache-control": "public, max-age=31536000, immutable" }, body: readFileSync(join(extracted, "build", url)) });

const staleModule: Assets = { ...ASSETS, wasm: { ...ASSETS.wasm, bytes: ASSETS.wasm.bytes + 1, sha256: "0".repeat(64) } };
const stalePack: Assets = { ...ASSETS, packs: { ...ASSETS.packs, "NotoColorEmoji.ttf": { ...ASSETS.packs["NotoColorEmoji.ttf"], sha256: "0".repeat(64) } } };

const REFUSALS: Array<[string, { rename?: boolean; roots?: boolean; assets?: Assets; change?: (url: string, answer: Fetched) => Fetched }, RegExp]> = [
  ["a renamed worker", { rename: true }, /differs from the local build/],
  ["a local root whose demo files differ", { roots: true }, /demo differs from static\/demo/],
  ["a manifest whose module size and hash are stale under the same names", { assets: staleModule }, /assets\.gen\.ts names wasm/],
  ["a manifest whose emoji pack hash is stale under the same name", { assets: stalePack }, /assets\.gen\.ts names NotoColorEmoji/],
  ["a late HTTP 503 for the module", { change: (url, answer) => (url === ASSETS.wasm.url ? { ...answer, status: 503 } : answer) }, /HTTP 503/],
  ["preview bytes of the emoji pack that differ from the artifact", { change: (url, answer) => (url === ASSETS.packs["NotoColorEmoji.ttf"].url ? { ...answer, body: answer.body.subarray(1) } : answer) }, /differs from the artifact/],
];

for (const [name, refusal, error] of REFUSALS) {
  test(`the bench refuses ${name} and keeps the candidate build and the old record`, async () => {
    const work = scratch();
    const { target, recorded } = candidate(work);
    const extracted = artifactOf(work, refusal.rename);
    const roots: string[] = [];
    if (refusal.roots) {
      roots.push(join(work, "build-other"));
      mkdirSync(join(roots[0]!, "demo"), { recursive: true });
    }
    await expect(adopt({ extracted, local: "static/demo", assets: refusal.assets ?? ASSETS, target, recorded, fetch: servedFrom(extracted, refusal.change), meta: META, roots })).rejects.toThrow(error);
    expect(readdirSync(target)).toEqual(["index.html"]);
    expect(readFileSync(join(target, "index.html"), "utf8")).toBe("candidate");
    expect(readdirSync(recorded)).toEqual(["record.json"]);
    expect(readFileSync(join(recorded, "record.json"), "utf8")).toBe("old record");
  });
}

test("the bench adopts a verified artifact, records and observes every demo file", async () => {
  const work = scratch();
  const { target, recorded } = candidate(work);
  const extracted = artifactOf(work);
  const other = join(work, "build-other");
  cpSync("static/demo", join(other, "demo"), { recursive: true });
  const record = await adopt({ extracted, local: "static/demo", assets: ASSETS, target, recorded, fetch: servedFrom(extracted), meta: META, roots: [other] });
  expect(readdirSync(join(other, "demo")).toSorted()).toEqual(readdirSync("static/demo").toSorted());
  expect(readdirSync(join(target, "demo")).toSorted()).toEqual(readdirSync("static/demo").toSorted());
  expect(existsSync(join(target, "index.html"))).toBe(false);
  expect(record.mode === "preview" && record.roots).toEqual([other]);
  expect(record.mode === "preview" && Object.keys(record.files).toSorted()).toEqual(readdirSync("static/demo").map((file) => `/demo/${file}`).toSorted());
  expect(record.mode === "preview" && record.observed.map((o) => o.url).toSorted()).toEqual(readdirSync("static/demo").map((file) => `/demo/${file}`).toSorted());
  expect(JSON.parse(readFileSync(join(recorded, "record.json"), "utf8"))).toEqual(record);
});

test("the device gates refuse a preview record that checked only one variant root", () => {
  const recorded = join(scratch(), "recorded");
  mkdirSync(recorded);
  const name = (url: string) => url.slice("/demo/".length);
  const files = Object.fromEntries([ASSETS.wasm.url, ASSETS.worker].map((url) => [url, { encoding: "br", type: "application/octet-stream", body: name(url) }]));
  for (const url of Object.keys(files)) writeFileSync(join(recorded, name(url)), "payload");
  const file = join(recorded, "record.json");
  const write = (roots: string[]) => writeFileSync(file, JSON.stringify({ mode: "preview", ...META, roots, files, observed: [] }));
  write([BUILDS.flag.dir]);
  expect(() => deviceRecord(ASSETS, file)).toThrow(`did not check ${BUILDS.other.dir}`);
  write([BUILDS.flag.dir, BUILDS.other.dir]);
  expect(deviceRecord(ASSETS, file).roots).toEqual([BUILDS.flag.dir, BUILDS.other.dir]);
});

test("the bench reads M only from the single sha binding of _worker.js", () => {
  const sha = "618607cc20c5c73fdb2677edd9070cf4b4d8c2df";
  expect(baked(`import x from "y";\nvar sha = "${sha}";\nuse(sha);\n`)).toBe(sha);
  expect(() => baked(`var other = "${sha}";\n`)).toThrow(/0 sha bindings/);
  expect(() => baked(`var sha = "${sha}";\nvar copy = "${sha}";\n`)).toThrow(/2 times/);
  expect(() => baked(`var sha = "${sha}";\nvar sha = "${"c".repeat(40)}";\n`)).toThrow(/2 sha bindings/);
});
