import type { Page } from "@playwright/test";
import type { ServerResponse } from "node:http";
import type { Need } from "../src/lib/sosie/driver.ts";
import { EXPOSE, expect, test } from "./mock.ts";
import type { Ran, Run } from "./replay/worker.ts";

const API = "https://api.github.com";
const AVATARS = "https://avatars.githubusercontent.com";
const TOKEN = "ghu_bearer_test_token_0001";
const BEARER = `Bearer ${TOKEN}`;

async function open(page: Page): Promise<void> {
  await page.goto("/replay-test/");
  expect(await page.evaluate(() => window.sosie.ready)).toMatchObject({ ready: true });
}

const stub = async (page: Page, needs: Need[], token?: string) => (await page.evaluate((message) => window.sosie.run(message), { kind: "stub", needs, ...(token ? { token } : {}) } as Run)) as Ran;
const get = (url: string): Need => ({ method: "GET", url, accept: "application/vnd.github+json" });
const status = (code: number, headers: Record<string, string> = {}) => (_request: unknown, response: ServerResponse) => response.writeHead(code, { ...EXPOSE, ...headers }).end("{}");
const redirect = (location: string) => (_request: unknown, response: ServerResponse) => response.writeHead(302, { ...EXPOSE, location }).end();

test.describe("bearer and typed rejection", () => {
  test.beforeEach(async ({ page }) => open(page));

  test("an unredirected authenticated 401 from the API sets authRejected and carries the bearer", async ({ page, mock }) => {
    mock.handle(status(401));
    const r = await stub(page, [get(`${API}/repos/o/r/issues/comments/1`)], TOKEN);
    expect(r.result.authRejected).toBe(true);
    expect(mock.requests.map((request) => request.headers.authorization)).toEqual([BEARER]);
    expect(mock.preflights).toEqual([`${API}/repos/o/r/issues/comments/1`]);
  });

  test("an anonymous 401 sends no Authorization and sets no flag", async ({ page, mock }) => {
    mock.handle(status(401));
    const r = await stub(page, [get(`${API}/repos/o/r/issues/comments/1`)]);
    expect(r.result.authRejected).toBeUndefined();
    expect(mock.requests.map((request) => request.headers.authorization)).toEqual([undefined]);
  });

  test("a direct avatar-host 401 never carries the bearer and sets no flag", async ({ page, mock }) => {
    mock.handle(status(401));
    const r = await stub(page, [get(`${AVATARS}/u/1?v=4`)], TOKEN);
    expect(r.result.authRejected).toBeUndefined();
    expect(mock.requests.map((request) => request.headers.authorization)).toEqual([undefined]);
  });

  test("an API request redirected to the avatar host that answers 401 sets no flag, and the avatar hop has no bearer", async ({ page, mock }) => {
    mock.handle((request, response) => (request.url.startsWith(API) ? redirect(`${AVATARS}/u/1?v=4`) : status(401))(request, response));
    const r = await stub(page, [get(`${API}/redirect`)], TOKEN);
    expect(r.result.authRejected).toBeUndefined();
    expect(mock.requests.map((request) => [request.url, request.headers.authorization])).toEqual([
      [`${API}/redirect`, BEARER],
      [`${AVATARS}/u/1?v=4`, undefined],
    ]);
  });

  test("a chain that leaves the API host and returns to it with a 401 sets no flag and carries no bearer after the first hop", async ({ page, mock }) => {
    mock.handle((request, response) => {
      if (request.url === `${API}/start`) return redirect(`${AVATARS}/hop`)(request, response);
      if (request.url === `${AVATARS}/hop`) return redirect(`${API}/back`)(request, response);
      status(401)(request, response);
    });
    const r = await stub(page, [get(`${API}/start`)], TOKEN);
    expect(r.result.authRejected).toBeUndefined();
    expect(r.result.fetches, "one driver fetch counts once, however many hops it follows").toBe(1);
    expect(mock.requests.map((request) => [request.url, request.headers.authorization])).toEqual([
      [`${API}/start`, BEARER],
      [`${AVATARS}/hop`, undefined],
      [`${API}/back`, undefined],
    ]);
  });

  test("a same-origin API redirect that answers 401 sets no flag", async ({ page, mock }) => {
    mock.handle((request, response) => (request.url === `${API}/a` ? redirect(`${API}/b`) : status(401))(request, response));
    const r = await stub(page, [get(`${API}/a`)], TOKEN);
    expect(r.result.authRejected).toBeUndefined();
    expect(mock.requests).toHaveLength(2);
  });

  for (const [name, code, headers] of [
    ["403", 403, {}],
    ["404", 404, {}],
    ["primary 403", 403, { "x-ratelimit-remaining": "0", "x-ratelimit-reset": "1800000120" }],
    ["primary 429", 429, { "x-ratelimit-remaining": "0", "x-ratelimit-reset": "1800000120" }],
    ["secondary 403", 403, { "retry-after": "30" }],
    ["secondary 429", 429, { "retry-after": "30" }],
  ] as const) {
    test(`an authenticated API ${name} sets no flag`, async ({ page, mock }) => {
      mock.handle(status(code, headers));
      const r = await stub(page, [get(`${API}/repos/o/r`)], TOKEN);
      expect(r.result.authRejected).toBeUndefined();
      expect(mock.requests[0]?.headers.authorization).toBe(BEARER);
    });
  }

  test("an authenticated POST /markdown passes its preflight and carries the bearer", async ({ page, mock }) => {
    mock.handle(status(200));
    const r = await stub(page, [{ method: "POST", url: `${API}/markdown`, accept: "text/html", body: "{}" }], TOKEN);
    expect(r.fails).toEqual([]);
    expect(mock.preflights).toEqual([`${API}/markdown`]);
    expect(mock.requests.map((request) => request.headers.authorization)).toEqual([BEARER]);
  });

  test("an authenticated API redirect to an off-list host still ends fetch-failed under the CSP, and nothing reaches it", async ({ page, mock }) => {
    mock.handle((request, response) => redirect(`${mock.listener}/hit`)(request, response));
    const r = await stub(page, [get(`${API}/redirect`)], TOKEN);
    expect(r.fails.map((fail) => fail.code)).toEqual(["fetch-failed"]);
    expect(mock.listenerHits).toEqual([]);
  });
});
