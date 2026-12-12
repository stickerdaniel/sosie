import { createHash, randomBytes } from "node:crypto";
import { WAIT_MS } from "../src/lib/auth/lock.ts";
import { DEADLINE_MS } from "../src/lib/auth/request.ts";
import { test as base, type BrowserContext, expect, type Page } from "@playwright/test";
import { startMock, type Mock } from "../tests/mock.ts";
import { type Servers, STAGED, STAGED_OFF, startServers } from "./servers.ts";

export const NAMES = ["__Secure-sosie_session", "sosie_signed_in", "sosie_try", "sosie_out"] as const;
export type Name = (typeof NAMES)[number];
export type Crumb = { value: string; expires: number };
export type Observation = Partial<Record<Name, Crumb>>;

export const test = base.extend<{ auth: Servers; api: Mock }, { servers: Servers; variant: "on" | "off"; github: Mock & { close(): Promise<void> } }>({
  variant: ["on", { scope: "worker", option: true }],
  servers: [
    async ({ variant }, use) => {
      const servers = await startServers(variant === "on" ? STAGED : STAGED_OFF);
      await use(servers);
      await servers.close();
    },
    { scope: "worker", timeout: 90_000 },
  ],
  github: [
    async ({}, use) => {
      const mock = await startMock(STAGED);
      await use(mock);
      await mock.close();
    },
    { scope: "worker" },
  ],
  browser: [
    async ({ playwright, browserName, github }, use) => {
      const options = browserName === "chromium" ? { ignoreDefaultArgs: ["--disable-back-forward-cache"] } : {};
      const browser = await playwright[browserName].launch({ ...options, proxy: { server: github.proxy, bypass: "127.0.0.1" } });
      await use(browser);
      await browser.close();
    },
    { scope: "worker" },
  ],
  ignoreHTTPSErrors: true,
  baseURL: async ({ servers }, use) => use(servers.origin),
  api: async ({ github }, use) => {
    for (const list of [github.refused, github.mismatches, github.preflights, github.requests]) list.length = 0;
    github.handle();
    github.forget();
    await use(github);
  },
  auth: [
    async ({ servers }, use) => {
      servers.proxy.reset();
      servers.stub.authorize = "skip";
      servers.stub.issues.length = 0;
      servers.stub.overrides.length = 0;
      for (const list of [servers.stub.calls, servers.stub.pairs, servers.stub.revoked]) list.length = 0;
      for (const release of servers.stub.held.splice(0)) release();
      await use(servers);
    },
    { auto: true },
  ],
});

export { expect };

const LANDING_MS = 2 * (WAIT_MS + DEADLINE_MS);

export async function refusal(page: Page): Promise<void> {
  await expect(page.locator("[data-demo-error], [data-demo-limit]")).toBeAttached({ timeout: 30_000 });
}

export async function landed(page: Page): Promise<void> {
  await expect(page.locator("[data-auth-tab]")).toHaveAttribute("data-auth-busy", "false", { timeout: LANDING_MS });
}

export async function authorize(page: Page, start: () => Promise<void>): Promise<void> {
  const origin = new URL(page.url()).origin;
  const returned = page.waitForURL((url) => url.origin === origin && url.searchParams.has("state"), { waitUntil: "load" });
  await start();
  await returned;
}

export async function observe(context: BrowserContext): Promise<Observation> {
  const seen: Observation = {};
  for (const cookie of await context.cookies()) {
    if ((NAMES as readonly string[]).includes(cookie.name)) seen[cookie.name as Name] = { value: cookie.value, expires: cookie.expires };
  }
  return seen;
}

export const fingerprint = (observation: Observation) =>
  Object.fromEntries(Object.entries(observation).map(([name, crumb]) => [name, `${createHash("sha256").update(crumb.value).digest("hex").slice(0, 12)}@${Math.round(crumb.expires)}`]));

export function apply(before: Observation, setCookies: readonly string[], at: number): Observation {
  const after: Observation = { ...before };
  for (const line of setCookies) {
    const [pair = "", ...attributes] = line.split(";");
    const name = pair.slice(0, pair.indexOf("=")).trim() as Name;
    const value = pair.slice(pair.indexOf("=") + 1).trim();
    const age = attributes.map((attribute) => attribute.trim().match(/^Max-Age=(-?\d+)$/i)?.[1]).find(Boolean);
    if (age !== undefined && Number(age) <= 0) delete after[name];
    else after[name] = { value, expires: at / 1000 + Number(age) };
  }
  return after;
}

export function prefixes(before: Observation, setCookies: readonly string[], at: number): Observation[] {
  return setCookies.map((_, index) => apply(before, setCookies.slice(0, index + 1), at));
}

export function same(left: Observation, right: Observation, tolerance = 10): boolean {
  const names = new Set([...Object.keys(left), ...Object.keys(right)]);
  for (const name of names) {
    const a = left[name as Name];
    const b = right[name as Name];
    if (!a || !b || a.value !== b.value || Math.abs(a.expires - b.expires) > tolerance) return false;
  }
  return true;
}

export function pkce() {
  const verifier = randomBytes(32).toString("base64url");
  const attempt = randomBytes(16).toString("hex");
  return { verifier, attempt };
}

type Counted = { reads: number };

export async function counted(context: BrowserContext): Promise<void> {
  await context.addInitScript(() => {
    const seen = { reads: 0 };
    Object.assign(window, { storageSeen: seen });
    for (const name of ["getItem", "setItem", "removeItem"] as const) {
      const original = Storage.prototype[name] as (...args: unknown[]) => unknown;
      Storage.prototype[name] = function (this: Storage, ...args: unknown[]) {
        if (this === window.sessionStorage) seen.reads += 1;
        return original.apply(this, args);
      } as never;
    }
  });
}

export const storageReads = (page: Page) => page.evaluate(() => (window as unknown as { storageSeen: Counted }).storageSeen.reads);
