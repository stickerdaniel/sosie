import { readFileSync } from "node:fs";
import type { Page } from "@playwright/test";
import { REVIEW_NOTICE, WARNING_COPY } from "../src/lib/demo/on/copy.ts";
import { type Exchange, type Mock, sequence } from "../tests/mock.ts";
import { trace } from "../tests/traces.ts";
import { authorize, counted, expect, landed, observe, refusal, storageReads, test } from "./fixtures.ts";

const COMMENT = trace("issue-comment");
const CANARY = trace("review-6151527002");
const LINK = "link" in COMMENT.input ? COMMENT.input.link : "";

const REVIEW = JSON.parse(readFileSync("../tests/fixtures/github/links/outdated/b-mixed.json", "utf8")) as { input: { link: string }; exchanges: Exchange[] };
const GRAPHQL = "https://api.github.com/graphql";

type Drawn = { reactions?: Record<string, number>; threads: Array<{ label?: string; collapsed?: boolean; reactions?: Record<string, number> }> };

const review = (page: Page) => page.locator("[data-demo-image]").and(page.getByAltText(/^Review drawn/));
const warnings = (page: Page) => page.locator('[data-demo-banner="warnings"] li');
const notice = (page: Page) => page.locator('[data-demo-banner="sign-in"]');

function drawn(page: Page, link: string): Promise<Drawn> {
  return page.evaluate(
    (key) =>
      new Promise<Drawn>((resolve, reject) => {
        const request = indexedDB.open("sosie-demo");
        request.onerror = () => reject(request.error);
        request.onsuccess = () => {
          const get = request.result.transaction("images").objectStore("images").get(key);
          get.onerror = () => reject(get.error);
          get.onsuccess = () => resolve(JSON.parse((get.result as { resolved: string }).resolved) as Drawn);
        };
      }),
    link,
  );
}

const tab = (page: Page) => page.locator("[data-auth-tab]");
const control = (page: Page, name: string) => page.locator(`[data-auth="${name}"]`);

async function open(page: Page, path = "/"): Promise<void> {
  await page.goto(path, { waitUntil: "load" });
  await expect(page.locator("[data-demo-ready]")).toBeAttached();
}

async function submit(page: Page, link = LINK): Promise<void> {
  await page.getByLabel("GitHub link").fill(link);
  await page.getByLabel("GitHub link").press("Enter");
}

function rateLimited(api: Mock): void {
  const reset = String(Math.floor(Date.now() / 1000) + 1380);
  api.handle(sequence([{ ...COMMENT.exchanges[0]!, status: 403, headers: { "X-RateLimit-Remaining": "0", "X-RateLimit-Reset": reset }, body: { text: "{}" } }]));
}

async function signIn(page: Page, api: Mock, path = "/"): Promise<void> {
  await open(page, path);
  rateLimited(api);
  await submit(page);
  await refusal(page);
  await expect(control(page, "sign-in")).toBeAttached();
  api.requests.length = 0;
  api.handle(sequence(COMMENT.exchanges));
  await authorize(page, () => control(page, "sign-in").dispatchEvent("click"));
  await landed(page);
  await expect(tab(page)).toHaveAttribute("data-auth-tab", "signed-in");
}

test.describe("sign-in in the page", () => {
  test("a visitor who never signs in sends no /auth request and touches no sessionStorage before a refusal", async ({ page, context, auth, api }) => {
    await counted(context);
    await open(page);
    api.handle(sequence(COMMENT.exchanges));
    await submit(page);
    await expect(page.locator("[data-demo-image]")).toBeVisible({ timeout: 30_000 });
    for (let index = 0; index < 3; index += 1) await page.evaluate(() => document.dispatchEvent(new Event("visibilitychange")));
    expect(auth.proxy.auth()).toEqual([]);
    expect(await storageReads(page)).toBe(0);
    await expect(control(page, "sign-in")).toHaveCount(0);
    expect(api.requests.every((request) => request.headers.authorization === undefined)).toBe(true);
  });

  test("round trip: the refusal offers sign-in, the tab lands back on its path and stays signed in", async ({ page, context, auth, api }) => {
    await signIn(page, api, "/?keep=1");
    const address = new URL(page.url());
    expect([address.pathname, address.searchParams.has("code"), address.searchParams.has("state"), address.searchParams.get("keep")]).toEqual(["/", false, false, "1"]);
    expect(await page.evaluate(() => sessionStorage.getItem("sosie-attempt"))).toBeNull();
    expect(["/auth/config", "/auth/exchange", "/auth/session"].map((route) => auth.proxy.count(route))).toEqual([1, 1, 1]);
    await expect(tab(page)).toHaveAttribute("data-auth-login", "octocat");
    auth.proxy.reset();
    await page.reload();
    await expect(tab(page)).toHaveAttribute("data-auth-tab", "signed-in");
    expect(auth.proxy.auth().map((seen) => seen.path)).toEqual(["/auth/session"]);
    expect(auth.stub.calls.filter((call) => call.startsWith("POST /login/oauth/access_token"))).toHaveLength(1);
    const second = await context.newPage();
    await open(second);
    await expect(tab(second)).toHaveAttribute("data-auth-tab", "signed-in");
  });

  test("the header shows no account pill signed out; signed in through the review notice, the pill shows the login and its menu signs out", async ({ page, api }) => {
    const link = "link" in CANARY.input ? CANARY.input.link : "";
    await open(page);
    await landed(page);
    const pill = page.getByRole("banner").locator('[data-auth="account"]');
    await expect(pill).toBeHidden();
    api.handle(sequence(CANARY.exchanges));
    await submit(page, link);
    await expect(review(page)).toBeVisible({ timeout: 30_000 });
    await expect(pill).toBeHidden();
    await authorize(page, () => notice(page).getByRole("button", { name: "Sign in", exact: true }).click());
    await landed(page);
    await expect(pill).toHaveText("octocat");
    await expect(page.getByRole("button", { name: "Sign out" })).toBeHidden();
    await pill.click();
    const menu = page.locator("#account-menu");
    await expect(menu).toBeVisible();
    await expect(menu).toContainText("Signed in as octocat");
    await page.keyboard.press("Escape");
    await expect(menu).toBeHidden();
    await expect(pill).toBeFocused();
    await pill.click();
    await menu.getByRole("button", { name: "Sign out" }).click();
    await expect(tab(page)).toHaveAttribute("data-auth-out", "confirmed");
    await expect(pill).toBeHidden();
  });

  test("the link submitted before sign-in resolves after the landing with the bearer on api.github.com only", async ({ page, auth, api }) => {
    await signIn(page, api);
    const token = auth.stub.pairs.at(-1)!.access;
    await expect(page.locator("[data-demo-image]")).toBeVisible({ timeout: 30_000 });
    const sent = api.requests.map((request) => [new URL(request.url).host, request.headers.authorization]);
    expect(sent.filter(([host]) => host === "api.github.com").length).toBeGreaterThan(0);
    expect(sent.filter(([host]) => host === "api.github.com").every(([, header]) => header === `Bearer ${token}`)).toBe(true);
    expect(sent.filter(([host]) => host !== "api.github.com").every(([, header]) => header === undefined)).toBe(true);
  });

  test("a link drawn before a refused re-render resolves again with the bearer after sign-in", async ({ page, auth, api }) => {
    await open(page);
    api.handle(sequence(COMMENT.exchanges));
    await submit(page);
    await expect(page.locator("[data-demo-image]")).toBeVisible({ timeout: 30_000 });
    rateLimited(api);
    await submit(page);
    await refusal(page);
    api.requests.length = 0;
    api.handle(sequence(COMMENT.exchanges));
    await authorize(page, () => control(page, "sign-in").dispatchEvent("click"));
    await landed(page);
    await expect(tab(page)).toHaveAttribute("data-auth-tab", "signed-in");
    await expect(page.locator("[data-demo-image]")).toBeVisible({ timeout: 30_000 });
    const token = auth.stub.pairs.at(-1)!.access;
    const github = api.requests.filter((request) => new URL(request.url).host === "api.github.com");
    expect(github.length).toBeGreaterThan(0);
    expect(github.every((request) => request.headers.authorization === `Bearer ${token}`)).toBe(true);
  });

  test("sign-out confirms in the clicking tab and signs out the other tab on the message alone", async ({ page, context, auth, api }) => {
    await signIn(page, api);
    const other = await context.newPage();
    await open(other);
    await expect(tab(other)).toHaveAttribute("data-auth-tab", "signed-in");
    await control(page, "sign-out").dispatchEvent("click");
    await expect(tab(page)).toHaveAttribute("data-auth-out", "confirmed");
    await expect(page.locator('[data-auth-banner="out"]')).toHaveCount(1);
    await expect(tab(other)).toHaveAttribute("data-auth-tab", "anon");
    await expect(tab(other)).toHaveAttribute("data-auth-out", "none");
    expect(await observe(context)).toEqual({});
    expect(auth.stub.revoked).toHaveLength(1);
    auth.proxy.reset();
    await other.reload();
    await expect(tab(other)).toHaveAttribute("data-auth-tab", "anon");
    expect(auth.proxy.auth()).toEqual([]);
  });

  test("a sign-out that loses its tombstone asks to sign out again, with the button below the message on a 200 px screen", async ({ page, context, auth, api }) => {
    await signIn(page, api);
    auth.proxy.hold("/auth/logout", "drop");
    await control(page, "sign-out").dispatchEvent("click");
    await expect(tab(page)).toHaveAttribute("data-auth-out", "unconfirmed");
    await context.clearCookies({ name: "sosie_out" });
    await control(page, "retry").click();
    const banner = page.locator('[data-auth-banner="out"]');
    await expect(banner).toContainText("Sign-out is not confirmed in this tab.");
    for (const { width, height, below } of [
      { width: 280, height: 131.125, below: false },
      { width: 200, height: 159.313, below: true },
    ]) {
      await page.setViewportSize({ width, height: 844 });
      const [box, link, button] = await Promise.all([banner.boundingBox(), banner.getByRole("link", { name: "GitHub settings" }).boundingBox(), control(page, "sign-out-again").boundingBox()]);
      expect(box!.height, `banner height at ${width} px`).toBeCloseTo(height, 0);
      expect(button!.y >= link!.y + link!.height, `Sign out again below the message at ${width} px`).toBe(below);
    }
  });

  test.describe("sign-out from the pill on /about", () => {
    const banner = (page: Page) => page.locator('[data-auth-banner="out"]');

    async function signOutOnAbout(page: Page, api: Mock): Promise<void> {
      await signIn(page, api);
      await page.goto("/about", { waitUntil: "load" });
      await landed(page);
      await page.getByRole("banner").locator('[data-auth="account"]').click();
      await page.locator("#account-menu").getByRole("button", { name: "Sign out" }).click();
    }

    test("a held answer shows Signing out, then Signed out with the GitHub settings link", async ({ page, auth, api }) => {
      const held = auth.proxy.hold("/auth/logout", "before");
      await signOutOnAbout(page, api);
      await held.reached;
      await expect(banner(page)).toHaveText("Signing out…");
      held.release();
      await expect(banner(page)).toContainText("Signed out.");
      await expect(banner(page).getByRole("link", { name: "GitHub settings" })).toBeVisible();
      await expect(banner(page)).toHaveCount(1);
    });

    test("a dropped answer shows Retry", async ({ page, auth, api }) => {
      auth.proxy.hold("/auth/logout", "drop");
      await signOutOnAbout(page, api);
      await expect(banner(page)).toContainText("Sign-out is not confirmed yet.");
      await expect(banner(page).getByRole("button", { name: "Retry" })).toBeVisible();
    });
  });

  test("Retry in the account menu keeps keyboard focus on the pill after a failed and a successful restore", async ({ page, api }) => {
    await signIn(page, api);
    let fail = true;
    let release = () => {};
    let pause = Promise.resolve();
    await page.route("**/auth/session", async (route) => {
      await pause;
      if (fail) await route.fulfill({ status: 503, json: { signedIn: null } });
      else await route.continue();
    });
    await open(page);
    await expect(tab(page)).toHaveAttribute("data-auth-tab", "unavailable");
    const pill = control(page, "account");
    for (const outcome of ["unavailable", "signed-in"] as const) {
      await pill.focus();
      await page.keyboard.press("Enter");
      await control(page, "retry").focus();
      fail = outcome === "unavailable";
      pause = new Promise((resolve) => (release = resolve));
      await page.keyboard.press("Enter");
      await expect(tab(page)).toHaveAttribute("data-auth-tab", "restoring");
      release();
      await expect(tab(page)).toHaveAttribute("data-auth-tab", outcome);
      await expect(pill).toBeFocused();
      await expect(pill).toHaveAttribute("aria-expanded", "false");
    }
  });

  test("Retry leaves keyboard focus on the GitHub link field when the user moves there during the restore", async ({ page, api }) => {
    await signIn(page, api);
    let release = () => {};
    let pause = Promise.resolve();
    await page.route("**/auth/session", async (route) => {
      await pause;
      await route.fulfill({ status: 503, json: { signedIn: null } });
    });
    await open(page);
    await expect(tab(page)).toHaveAttribute("data-auth-tab", "unavailable");
    await control(page, "account").focus();
    await page.keyboard.press("Enter");
    await control(page, "retry").focus();
    pause = new Promise((resolve) => (release = resolve));
    await page.keyboard.press("Enter");
    await expect(tab(page)).toHaveAttribute("data-auth-tab", "restoring");
    const field = page.getByLabel("GitHub link");
    await field.fill("");
    await field.focus();
    await page.keyboard.type("abc");
    release();
    await expect(tab(page)).toHaveAttribute("data-auth-tab", "unavailable");
    await page.keyboard.type("d");
    await expect(field).toBeFocused();
    await expect(field).toHaveValue("abcd");
  });

  test("landing URLs that match no stored attempt lose their OAuth parameters and send no exchange", async ({ page, auth }) => {
    const nested = encodeURIComponent("https://example.com/?code=x#discussion_r1");
    for (const query of [`code=c&state=${"a".repeat(32)}`, "code=c", `state=s&state=t`, `state=${"b".repeat(32)}&error=access_denied`]) {
      await open(page, `/?url=${nested}&${query}`);
      const address = new URL(page.url());
      expect(["code", "state", "error"].some((name) => address.searchParams.has(name))).toBe(false);
      expect(address.searchParams.get("url")).toBe("https://example.com/?code=x#discussion_r1");
    }
    expect(auth.proxy.count("/auth/exchange")).toBe(0);
  });

  test("a cancel at GitHub lands back with the cancelled notice and no exchange", async ({ page, auth, api }) => {
    auth.stub.authorize = "deny";
    await open(page);
    rateLimited(api);
    await submit(page);
    await authorize(page, () => control(page, "sign-in").dispatchEvent("click"));
    await expect(tab(page)).toHaveAttribute("data-auth-notice", "cancelled", { timeout: 15_000 });
    expect(auth.proxy.count("/auth/exchange")).toBe(0);
    expect(await observe(page.context())).toMatchObject({});
  });

  test("an exchange whose sign-in marker never arrives reports an incomplete sign-in", async ({ page, auth, api }) => {
    await open(page);
    rateLimited(api);
    await submit(page);
    await refusal(page);
    auth.proxy.always("/auth/exchange", (cookies) => cookies.filter((cookie) => !cookie.startsWith("sosie_signed_in=")));
    rateLimited(api);
    await authorize(page, () => control(page, "sign-in").dispatchEvent("click"));
    await landed(page);
    await expect(tab(page)).toHaveAttribute("data-auth-notice", "incomplete", { timeout: 15_000 });
    await expect(page.getByText("Sign-in did not complete, try again.")).toBeVisible();
    expect(await page.evaluate(async () => (await navigator.locks.query()).held?.length ?? 0)).toBe(0);
  });

  test("a signed-out review shows the sign-in notice in place of the reaction and thread state warnings, with its thread reactions drawn", async ({ page, api }) => {
    const link = "link" in CANARY.input ? CANARY.input.link : "";
    const reviewId = Number(link.split("pullrequestreview-")[1]);
    const exchanges = CANARY.exchanges.map((exchange) => {
      if (!exchange.url.includes("/comments?") || !("text" in exchange.body)) return exchange;
      const comments = JSON.parse(exchange.body.text) as Array<{ pull_request_review_id: number; reactions: Record<string, unknown> }>;
      const own = comments.find((comment) => comment.pull_request_review_id === reviewId)!;
      own.reactions = { ...own.reactions, "+1": 1, total_count: 1 };
      return { ...exchange, body: { text: JSON.stringify(comments) } };
    });
    await open(page);
    api.handle(sequence(exchanges));
    await submit(page, link);
    await expect(review(page)).toBeVisible({ timeout: 30_000 });
    await expect(notice(page)).toContainText(REVIEW_NOTICE);
    await expect(warnings(page)).toHaveText([WARNING_COPY["overflow-clipped"]]);
    expect(api.mismatches).toEqual([]);
    const { reactions, threads } = await drawn(page, link);
    expect(reactions).toBeUndefined();
    expect(threads[0]!.reactions).toEqual({ "+1": 1 });
  });

  test("the review notice signs in for the drawn review, not for a link typed after it", async ({ page, auth, api }) => {
    auth.stub.authorize = "deny";
    const link = "link" in CANARY.input ? CANARY.input.link : "";
    await open(page);
    api.handle(sequence(CANARY.exchanges));
    await submit(page, link);
    await expect(review(page)).toBeVisible({ timeout: 30_000 });
    await page.getByLabel("GitHub link").fill(LINK);
    await authorize(page, () => notice(page).getByRole("button", { name: "Sign in", exact: true }).click());
    await expect(tab(page)).toHaveAttribute("data-auth-notice", "cancelled", { timeout: 15_000 });
    expect(new URL(page.url()).searchParams.get("url")).toBe(link);
  });

  test("the review notice's Sign in shows the arrow cursor while it waits for the sign-in setup", async ({ page, auth, api }) => {
    auth.stub.authorize = "deny";
    await open(page);
    api.handle(sequence(CANARY.exchanges));
    await submit(page, "link" in CANARY.input ? CANARY.input.link : "");
    await expect(review(page)).toBeVisible({ timeout: 30_000 });
    const signIn = notice(page).getByRole("button", { name: "Sign in", exact: true });
    await expect(signIn).toHaveCSS("cursor", "pointer");
    const config = auth.proxy.hold("/auth/config", "before");
    await authorize(page, async () => {
      await signIn.click();
      await expect(signIn).toBeDisabled();
      await expect(signIn).toHaveCSS("cursor", "default");
      await config.reached;
      config.release();
    });
    await expect(tab(page)).toHaveAttribute("data-auth-notice", "cancelled", { timeout: 15_000 });
  });

  test("a signed-in review asks GraphQL with the bearer and draws its reactions and resolved threads", async ({ page, auth, api }) => {
    await signIn(page, api);
    await expect(page.locator("[data-demo-image]")).toBeVisible({ timeout: 30_000 });
    const token = auth.stub.pairs.at(-1)!.access;
    api.requests.length = 0;
    api.handle(sequence(REVIEW.exchanges));
    await submit(page, REVIEW.input.link);
    await expect(review(page)).toBeVisible({ timeout: 30_000 });
    expect(api.mismatches).toEqual([]);
    const asked = api.requests.filter((request) => request.url === GRAPHQL);
    expect(asked.map((request) => [request.method, request.headers.authorization])).toEqual([
      ["POST", `Bearer ${token}`],
      ["POST", `Bearer ${token}`],
    ]);
    await expect(page.locator('[data-reveal="done"]').locator(review(page))).toBeVisible();
    await expect(warnings(page)).toHaveCount(0);
    await expect(notice(page)).toHaveCount(0);
    const { reactions, threads } = await drawn(page, REVIEW.input.link);
    expect(reactions).toEqual({ "+1": 1 });
    expect(threads.filter((thread) => thread.label === "resolved").map((thread) => thread.collapsed)).toEqual([true, true, true]);
  });
});
