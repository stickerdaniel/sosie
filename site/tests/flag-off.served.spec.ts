import type { Page } from "@playwright/test";
import { variant } from "../plugins/demo.ts";
import { expect, test } from "./mock.ts";

const OFF = `http://127.0.0.1:${variant(process.cwd(), "off").port}`;
const LINK = "https://github.com/stickerdaniel/sosie-canary/issues/3#issuecomment-7323763965";
const ROUTES = ["/", "/about", "/contact", "/privacy", "/404", "/nowhere"];
const FOCUS_VERSION_CHECK = "/_app/version.json";

type Seen = { workers: number; urlReads: number; refReads: number; searchParams: number };

declare global {
  interface Window {
    seen: Seen;
  }
}

test.beforeEach(async ({ context }) => {
  await context.addInitScript(() => {
    const seen: Seen = { workers: 0, urlReads: 0, refReads: 0, searchParams: 0 };
    window.seen = seen;
    const count = () => {
      seen.workers += 1;
    };
    for (const name of ["Worker", "SharedWorker"] as const) {
      const Original = window[name];
      if (!Original) continue;
      window[name] = class extends (Original as typeof Worker) {
        constructor(...args: ConstructorParameters<typeof Worker>) {
          count();
          super(...args);
        }
      } as never;
    }
    if (navigator.serviceWorker) {
      const register = navigator.serviceWorker.register.bind(navigator.serviceWorker);
      navigator.serviceWorker.register = (...args) => {
        count();
        return register(...args);
      };
    }
    for (const method of ["get", "getAll", "has"] as const) {
      const original = URLSearchParams.prototype[method] as (this: URLSearchParams, key: string) => unknown;
      Object.defineProperty(URLSearchParams.prototype, method, {
        value(this: URLSearchParams, key: string, ...rest: unknown[]) {
          if (key === "url") seen.urlReads += 1;
          if (key === "ref") seen.refReads += 1;
          return (original as (...args: unknown[]) => unknown).call(this, key, ...rest);
        },
      });
    }
    const getter = Object.getOwnPropertyDescriptor(URL.prototype, "searchParams")!.get!;
    Object.defineProperty(URL.prototype, "searchParams", {
      get(this: URL) {
        if (this.search.includes("url=")) seen.searchParams += 1;
        return getter.call(this);
      },
    });
  });
});

async function visit(page: Page, path: string): Promise<{ paths: string[]; main: string; seen: Seen; address: string; history: number }> {
  const paths: string[] = [];
  page.on("request", (request) => paths.push(new URL(request.url()).origin === OFF ? new URL(request.url()).pathname : request.url()));
  await page.goto(`${OFF}${path}`, { waitUntil: "networkidle" });
  await page.waitForTimeout(300);
  return {
    paths: paths.filter((path) => path !== FOCUS_VERSION_CHECK).sort(),
    main: await page.locator("main").evaluate((node) => {
      const copy = node.cloneNode(true) as HTMLElement;
      for (const element of copy.querySelectorAll<HTMLElement>("[style]")) {
        element.style.removeProperty("--guide-period");
        if (!element.getAttribute("style")) element.removeAttribute("style");
      }
      return copy.innerHTML;
    }),
    seen: await page.evaluate(() => window.seen),
    address: page.url(),
    history: await page.evaluate(() => history.length),
  };
}

for (const route of ROUTES) {
  test(`F3: ${route} runs no demo, with and without ?url=`, async ({ page, context, mock }) => {
    const plain = await visit(page, route);
    const other = await context.newPage();
    const query = `?url=${encodeURIComponent(LINK)}`;
    const withLink = await visit(other, `${route}${query}`);
    for (const visited of [plain, withLink]) {
      expect(visited.paths.filter((path) => !path.startsWith("/")), "requests to other origins").toEqual([]);
      expect(visited.paths.filter((path) => path.startsWith("/demo/") || path.startsWith("/wasm/"))).toEqual([]);
      expect(visited.seen).toEqual({ workers: 0, urlReads: 0, refReads: 0, searchParams: 0 });
    }
    expect(new Set(withLink.paths)).toEqual(new Set(plain.paths));
    expect(withLink.main).toBe(plain.main);
    expect(withLink.address).toBe(`${OFF}${route}${query}`);
    expect(withLink.history).toBe(plain.history);
    for (const tab of [page, other]) {
      await expect(tab.locator('input, textarea, select, [contenteditable]:not([contenteditable="false"])')).toHaveCount(0);
      await expect(tab.getByRole("button", { name: "Render", exact: true })).toHaveCount(0);
      if (route !== "/404" && route !== "/nowhere") await expect(tab.locator('meta[name="sosie-demo"]')).toHaveAttribute("content", "off");
    }
    expect(mock.refused).toEqual([]);
  });
}

test("F3: a client navigation from /?url= to /about and back runs no demo and reads url no more than the router reads ref", async ({ page, mock }) => {
  const visited = await visit(page, `/?ref=x&url=${encodeURIComponent(LINK)}`);
  const requests: string[] = [];
  page.on("request", (request) => requests.push(request.url()));
  await page.getByRole("link", { name: "About" }).click();
  await page.waitForURL(/\/about$/);
  await page.goBack();
  await page.waitForURL(/url=/);
  await page.waitForTimeout(300);
  expect(requests.filter((url) => new URL(url).origin !== OFF || /^\/(demo|wasm)\//.test(new URL(url).pathname))).toEqual([]);
  const seen = await page.evaluate(() => window.seen);
  expect(seen.workers).toBe(0);
  expect(seen.urlReads).toBe(seen.refReads);
  expect(await page.evaluate(() => history.length)).toBe(visited.history + 1);
  expect(mock.refused).toEqual([]);
});
