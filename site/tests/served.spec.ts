import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { brotliCompressSync } from "node:zlib";
import { expect, test } from "@playwright/test";
import { siteHeaders } from "./headers.ts";

type CspCheck = { wasm: string; fetch: string };

declare global {
  interface Window {
    check(target: string): Promise<CspCheck>;
    violations: string[];
  }
}

const headers = siteHeaders();

for (const path of ["/", "/llms.txt", "/licences.txt", "/favicon.svg", "/fonts/sosie-sans-ascii-wdth-normal.woff2", "/renders/hero-1011-dark.png"]) {
  test(`${path} carries every header of _headers`, async ({ request }) => {
    const response = await request.get(path);
    expect(response.status()).toBe(200);
    expect(response.headers()).toMatchObject(headers);
  });
}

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

  await page.goto("/", { waitUntil: "networkidle" });
  const toggle = page.getByRole("switch", { name: "Dark theme" });
  await toggle.click();
  await expect(toggle).toHaveAttribute("aria-checked", "true");
  await expect(page.locator("html")).toHaveClass(/\bdark\b/);

  await page.reload({ waitUntil: "networkidle" });
  await expect(page.locator("html")).toHaveClass(/\bdark\b/);
  await page.getByRole("radio", { name: "Light" }).click();
  await page.getByRole("tab", { name: "Linux x64" }).click();
  await expect(page.getByRole("tabpanel")).toContainText("linux-x64");

  expect(await page.evaluate(() => window.violations)).toEqual([]);
  expect(errors).toEqual([]);
});

test("the home page shell stays under 150 KB brotli", async ({ page, browserName }) => {
  test.skip(browserName !== "chromium", "one engine measures the bytes");
  const bodies: Promise<Buffer>[] = [];
  page.on("response", (response) => {
    if (["document", "script", "stylesheet"].includes(response.request().resourceType())) bodies.push(response.body());
  });
  await page.goto("/", { waitUntil: "networkidle" });
  const bytes = (await Promise.all(bodies)).reduce((sum, body) => sum + brotliCompressSync(body).length, 0);
  test.info().annotations.push({ type: "shell", description: `${bodies.length} files, ${bytes} bytes brotli` });
  expect(bytes).toBeLessThan(150_000);
});
