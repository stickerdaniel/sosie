import { spawnSync } from "node:child_process";
import { copyFileSync, cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { expect, test } from "@playwright/test";
import { release } from "../plugins/readme.ts";
import { installTabs } from "../plugins/repo.ts";
import { WHEN_TO_USE } from "../src/lib/agents.ts";
import { OPERATOR } from "../src/lib/legal.ts";
import { PAGES } from "../src/lib/pages.ts";
import { defaults, generate, load, verify } from "../scripts/renders.ts";
import { images, LOCK, SLOTS, slots, topLevel } from "../../tools/slots.mjs";
import { MIRROR, mirrorTwins } from "../plugins/markdown-mirror.ts";
import { headerRules } from "./headers.ts";

const site = resolve(".");
const root = resolve("..");
const lock: Record<string, string> = JSON.parse(readFileSync(join(root, LOCK), "utf8"));

const scratch = () => mkdtempSync(join(tmpdir(), "sosie-site-"));

test("_headers sets the planned policy on every path, caches hashed assets for a year and types the Markdown twins", () => {
  expect(headerRules()).toEqual({
    "/*": {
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
      "strict-transport-security": "max-age=63072000; includeSubDomains",
    },
    "/install": { "content-type": "text/plain; charset=utf-8", "cache-control": "public, max-age=300" },
    "/install.ps1": { "content-type": "text/plain; charset=utf-8", "cache-control": "public, max-age=300" },
    "/_app/immutable/*": { "cache-control": "public, max-age=31536000, immutable" },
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
  expect(llms.replace(WHEN_TO_USE, "")).toBe(readFileSync(join(root, "README.md"), "utf8"));
  const licences = readFileSync("build/licences.txt", "utf8");
  for (const file of ["mona-sans-OFL.txt", "jetbrains-mono-OFL.txt"]) expect(licences).toContain(readFileSync(join("static/fonts", file), "utf8").trimEnd());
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

for (const { path } of PAGES) {
  test(`${path}.md carries the headings and paragraphs of ${path}`, async ({ page }) => {
    await page.setContent(readFileSync(`build${path}.html`, "utf8").replace(/<script\b[\s\S]*?<\/script>/g, ""));
    const markdown = readFileSync(`build${path}.md`, "utf8");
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
  expect(markdown).toMatch(/^---\ntitle: "sosie: GitHub → Image"\n/);
});

test("the home page head names its canonical URL, Markdown twin, social image and JSON-LD", async ({ page }) => {
  const html = readFileSync("build/index.html", "utf8");
  await page.setContent(html.replace(/<script(?![^>]*type="application\/ld\+json")\b[\s\S]*?<\/script>/g, ""));
  const head = page.locator("head");
  expect(await page.title()).toBe("sosie: GitHub → Image");
  await expect(head.locator('link[rel="canonical"]')).toHaveAttribute("href", "https://sosie.page/");
  await expect(head.locator('link[rel="alternate"][type="text/markdown"]')).toHaveAttribute("href", "https://sosie.page/index.md");
  await expect(head.locator('link[rel="alternate"][href="https://sosie.page/llms.txt"]')).toHaveCount(1);
  const og = await head.locator('meta[property^="og:"], meta[name^="twitter:"]').evaluateAll((metas) =>
    Object.fromEntries(metas.map((meta) => [meta.getAttribute("property") ?? meta.getAttribute("name"), meta.getAttribute("content")])),
  );
  expect(og).toMatchObject({
    "og:url": "https://sosie.page/",
    "og:title": "sosie: GitHub → Image",
    "twitter:title": "sosie: GitHub → Image",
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

for (const file of ["index.html", "404.html", ...PAGES.map((page) => `${page.path.slice(1)}.html`)]) {
  test(`the text of ${file}, hidden panels included, stays in the range of the subset site fonts`, async ({ page }) => {
    await page.setContent(readFileSync(join("build", file), "utf8").replace(/<script\b[\s\S]*?<\/script>/g, ""));
    const text = await page.evaluate(() => document.body.textContent ?? "");
    expect([...new Set(text)].filter((char) => !/[\x20-\x7E\u00A0-\u00FF\u2026\n\t]/.test(char))).toEqual([]);
  });
}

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

test("a slot whose render loses content fails the build before the lock check", async () => {
  const list = slots(root);
  const html = JSON.parse(readFileSync(join(root, "tests/fixtures/github/markdown/f03-task-list.json"), "utf8")).markdownHtml;
  list[1] = { ...list[1]!, input: JSON.stringify({ kind: "markdown", body: { html, origin: "markdown-endpoint" } }) };
  const first = images(list).find((image) => image.slot === list[1])!;
  const copy = scratch();
  try {
    await expect(generate({ ...defaults(), list, out: copy })).rejects.toThrow(
      new Error(`${first.file}: unsupported-element: input (render) simplifies the render`),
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
  expect(tabs.map((tab) => tab.label)).toEqual(["macOS", "Linux", "Windows", "Cargo"]);
  for (const tab of tabs.slice(0, 3)) {
    const path = tab.command.match(/https:\/\/sosie\.page\/(\S+)/)![1]!;
    expect(readFileSync(join("build", path), "utf8")).toBe(readFileSync(join("static", path), "utf8"));
  }
});

test("a README without a script line, or a Cargo line off the Cargo.toml version, fails the install tabs", () => {
  const copy = scratch();
  mkdirSync(join(copy, "crates/sosie-cli"), { recursive: true });
  copyFileSync(join(root, "crates/sosie-cli/Cargo.toml"), join(copy, "crates/sosie-cli/Cargo.toml"));
  const cargo = readFileSync(join(root, "Cargo.toml"), "utf8");
  const readme = readFileSync(join(root, "README.md"), "utf8");
  const version = cargo.match(/^version = "(.+)"$/m)![1]!;
  const next = version.replace(/^(\d+)\.(\d+)\.\d+$/, (_, major, minor) => `${major}.${Number(minor) + 1}.0`);
  writeFileSync(join(copy, "Cargo.toml"), cargo);
  writeFileSync(join(copy, "README.md"), readme);
  expect(installTabs(copy).length).toBe(4);
  writeFileSync(join(copy, "README.md"), readme.replace("irm https://sosie.page/install.ps1 | iex", "irm https://example.com/install.ps1 | iex"));
  expect(() => installTabs(copy)).toThrow(`the Install section lacks "irm https://sosie.page/install.ps1 | iex"`);
  writeFileSync(join(copy, "README.md"), readme);
  writeFileSync(join(copy, "Cargo.toml"), cargo.replace(`version = "${version}"`, `version = "${next}"`));
  expect(() => installTabs(copy)).toThrow(`installs no v${next}`);
  writeFileSync(join(copy, "README.md"), readme.replaceAll(`v${version}`, `v${next}`));
  expect(installTabs(copy).length).toBe(4);
  rmSync(copy, { recursive: true, force: true });
});
