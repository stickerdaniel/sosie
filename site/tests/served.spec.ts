import { readFileSync } from "node:fs";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { variant } from "../plugins/demo.ts";
import { brotliCompressSync } from "node:zlib";
import { expect, test } from "@playwright/test";
import { siteHeaders } from "./headers.ts";
import { PACK_FILES } from "../src/lib/sosie/assets.ts";
import { ASSETS } from "../src/lib/sosie/assets.gen.ts";

type CspCheck = { wasm: string; fetch: string };

declare global {
  interface Window {
    check(target: string): Promise<CspCheck>;
    violations: string[];
  }
}

const headers = siteHeaders();

for (const path of ["/", "/install", "/install.ps1", "/llms.txt", "/licences.txt", "/favicon.svg", "/favicon.ico", "/apple-touch-icon.png", "/renders/hero-1011-dark.png"]) {
  test(`${path} carries every header of _headers`, async ({ request }) => {
    const response = await request.get(path);
    expect(response.status()).toBe(200);
    expect(response.headers()).toMatchObject(headers);
  });
}

test("every font the home page's styles name carries the site headers and the immutable cache rule", async ({ request }) => {
  const sheets = [...readFileSync("build/index.html", "utf8").matchAll(/<link href="([^"]+\.css)" rel="stylesheet">/g)].map((match) => match[1]!);
  const fonts = new Set<string>();
  for (const sheet of sheets) for (const [, url] of (await (await request.get(sheet)).text()).matchAll(/url\((\/[^)]+\.woff2)\)/g)) fonts.add(url!);
  expect(fonts.size).toBe(4);
  for (const font of fonts) {
    const response = await request.head(font);
    expect(response.status(), font).toBe(200);
    expect(response.headers(), font).toMatchObject({ ...headers, "content-type": "font/woff2", "cache-control": "public, max-age=31536000, immutable" });
  }
});

test("every demo file carries the site headers and the immutable cache rule", async ({ request }) => {
  for (const path of [ASSETS.worker, ASSETS.wasm.url, ...PACK_FILES.map((file) => ASSETS.packs[file].url)]) {
    const response = await request.head(path);
    expect(response.status(), path).toBe(200);
    expect(response.headers(), path).toMatchObject({ ...headers, "cache-control": "public, max-age=31536000, immutable" });
  }
});

for (const path of ["/install", "/install.ps1"]) {
  test(`${path} wraps as plain text at 390 px without changing the script`, async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    const errors: string[] = [];
    page.on("console", (message) => {
      if (message.type() === "error") errors.push(message.text());
    });
    const response = (await page.goto(path))!;
    expect(response.headers()["content-type"]).toBe("text/plain; charset=utf-8");
    expect(response.headers()["cache-control"]).toBe("public, max-age=300");
    expect(await response.body()).toEqual(readFileSync(`static${path}`));
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
    expect.soft(overflow).toBe(0);
    expect(errors).toEqual([]);
  });
}

test("/git sends git clients to the GitHub repository with their path and query", async ({ request }) => {
  const repository = "https://github.com/stickerdaniel/sosie";
  for (const [path, location] of [
    ["/git", repository],
    ["/git/info/refs?service=git-upload-pack", `${repository}/info/refs?service=git-upload-pack`],
  ] as const) {
    const response = await request.get(path, { maxRedirects: 0 });
    expect(response.status()).toBe(301);
    expect(response.headers().location).toBe(location);
  }
});

test("each icon path serves its image type with the planned sizes", async ({ request }) => {
  const served = async (path: string) => {
    const response = await request.get(path);
    expect(response.status(), path).toBe(200);
    return { type: response.headers()["content-type"], body: await response.body() };
  };
  const svg = await served("/favicon.svg");
  expect(svg.type).toBe("image/svg+xml");
  expect(svg.body.toString("utf8")).toMatch(/^<svg\b/);

  const ico = await served("/favicon.ico");
  expect(ico.type).toMatch(/^image\/(x-icon|vnd\.microsoft\.icon)$/);
  expect(ico.body.subarray(0, 4)).toEqual(Buffer.from([0, 0, 1, 0]));
  const entries = Array.from({ length: ico.body.readUInt16LE(4) }, (_, i) => {
    const at = 6 + 16 * i;
    const image = ico.body.subarray(ico.body.readUInt32LE(at + 12));
    return { size: ico.body[at], png: image.readUInt32BE(16) === ico.body[at] && image.readUInt32BE(20) === ico.body[at] };
  });
  expect(entries).toEqual([16, 32, 48].map((size) => ({ size, png: true })));

  const touch = await served("/apple-touch-icon.png");
  expect(touch.type).toBe("image/png");
  expect({ width: touch.body.readUInt32BE(16), height: touch.body.readUInt32BE(20), colorType: touch.body[25] }).toEqual({ width: 180, height: 180, colorType: 2 });
});

test("the worker script gets the site CSP, instantiates WebAssembly and cannot reach a third host", async ({ page }) => {
  const hits: string[] = [];
  const thirdHost = createServer((request, response) => {
    hits.push(request.url ?? "");
    response.writeHead(200, { "access-control-allow-origin": "*" }).end("reached");
  });
  await new Promise<void>((resolve) => thirdHost.listen(0, "127.0.0.1", resolve));
  try {
    const { port } = thirdHost.address() as AddressInfo;
    const workerScript = page.waitForResponse((response) => new URL(response.url()).pathname === "/csp-check/worker.js");
    await page.goto("/csp-check/");
    expect((await (await workerScript).allHeaders())["content-security-policy"]).toBe(headers["content-security-policy"]);
    const result = await page.evaluate((target) => window.check(target), `http://127.0.0.1:${port}/third-host`);
    expect(result).toEqual({ wasm: "instantiated", fetch: "refused" });
    expect(hits).toEqual([]);
  } finally {
    thirdHost.close();
  }
});

test("the pages hydrate under the CSP without a violation", async ({ page }) => {
  await page.addInitScript(() => {
    window.violations = [];
    document.addEventListener("securitypolicyviolation", (event) => {
      window.violations.push(`${event.effectiveDirective} ${event.blockedURI} ${event.sourceFile}:${event.lineNumber}`);
    });
  });
  const errors: string[] = [];
  page.on("pageerror", (error) => errors.push(error.message));
  page.on("console", (message) => {
    if (message.type() === "error") errors.push(message.text());
  });
  const heroShows = (theme: "light" | "dark") =>
    expect.poll(() => page.locator("img[data-hero]").evaluate((img: HTMLImageElement) => (img.complete && img.naturalWidth > 0 ? img.currentSrc : ""))).toMatch(new RegExp(`-${theme}\\.webp$`));

  await page.goto("/", { waitUntil: "networkidle" });
  const toggle = page.getByRole("switch", { name: "Dark theme" });
  await toggle.click();
  await expect(toggle).toHaveAttribute("aria-checked", "true");
  await expect(page.locator("html")).toHaveClass(/\bdark\b/);
  await heroShows("dark");

  await page.reload({ waitUntil: "networkidle" });
  await expect(page.locator("html")).toHaveClass(/\bdark\b/);
  await page.getByRole("radio", { name: "Light" }).click();
  await page.getByRole("tab", { name: "Windows" }).click();
  await expect(page.getByRole("tabpanel")).toContainText("install.ps1");
  await heroShows("light");

  expect(await page.evaluate(() => window.violations)).toEqual([]);
  expect(errors).toEqual([]);
});

for (const which of ["off", "on"] as const) {
  test(`the ${which} home page shell stays under 150 KB brotli`, async ({ page, browserName }) => {
    test.skip(browserName !== "chromium", "one engine measures the bytes");
    const bodies: Promise<Buffer>[] = [];
    page.on("response", (response) => {
      if (["document", "script", "stylesheet"].includes(response.request().resourceType())) bodies.push(response.body());
    });
    await page.goto(`http://127.0.0.1:${variant(process.cwd(), which).port}/`, { waitUntil: "networkidle" });
    await expect(page.locator('meta[name="sosie-demo"]')).toHaveAttribute("content", which);
    const bytes = (await Promise.all(bodies)).reduce((sum, body) => sum + brotliCompressSync(body).length, 0);
    test.info().annotations.push({ type: "shell", description: `${which}: ${bodies.length} files, ${bytes} bytes brotli` });
    expect(bytes).toBeLessThan(150_000);
  });
}
