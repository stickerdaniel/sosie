import type { Page } from "@playwright/test";
import { type Mock, sequence } from "../tests/mock.ts";
import { trace } from "../tests/traces.ts";
import { authorize, expect, landed, observe, refusal, test } from "./fixtures.ts";
import type { Servers } from "./servers.ts";

const COMMENT = trace("issue-comment");
const LINK = "link" in COMMENT.input ? COMMENT.input.link : "";

const tab = (page: Page) => page.locator("[data-auth-tab]");
const control = (page: Page, name: string) => page.locator(`[data-auth="${name}"]`);
const authorizations = (auth: Servers) => auth.stub.calls.filter((call) => call === "GET /login/oauth/authorize");
const held = (page: Page) => page.evaluate(async () => (await navigator.locks.query()).held?.length ?? 0);

async function open(page: Page, path = "/"): Promise<void> {
  await page.goto(path, { waitUntil: "load" });
  await expect(page.locator("[data-demo-ready]")).toBeAttached();
}

function quota(api: Mock): void {
  const reset = String(Math.floor(Date.now() / 1000) + 1380);
  api.handle(sequence([{ ...COMMENT.exchanges[0]!, status: 403, headers: { "X-RateLimit-Remaining": "0", "X-RateLimit-Reset": reset }, body: { text: "{}" } }]));
}

async function offered(page: Page): Promise<void> {
  await refusal(page);
  await expect(control(page, "sign-in")).toBeAttached();
}

async function refused(page: Page, api: Mock): Promise<void> {
  quota(api);
  await page.getByLabel("GitHub link").fill(LINK);
  await page.getByLabel("GitHub link").press("Enter");
  await offered(page);
}

async function signIn(page: Page, api: Mock, auth: Servers): Promise<void> {
  await auth.budget();
  await open(page);
  await refused(page, api);
  api.handle(sequence(COMMENT.exchanges));
  await authorize(page, () => control(page, "sign-in").click());
  await landed(page);
  await expect(tab(page)).toHaveAttribute("data-auth-tab", "signed-in");
}

test.describe("sign-in states in the page", () => {
  test("an authorize page that never navigates leaves the tab idle, unlocked and able to start again", async ({ page, auth, api }) => {
    auth.stub.authorize = "no-content";
    await open(page);
    await refused(page, api);
    await control(page, "sign-in").click();
    await expect.poll(() => authorizations(auth)).toHaveLength(1);
    await expect(tab(page)).toHaveAttribute("data-auth-busy", "false");
    await expect(control(page, "sign-in")).toBeEnabled();
    expect(await held(page)).toBe(0);
    await control(page, "sign-in").click();
    await expect.poll(() => authorizations(auth)).toHaveLength(2);
    expect(auth.proxy.count("/auth/config")).toBe(2);
    expect(auth.proxy.count("/auth/session")).toBe(0);
  });

  test("two fast clicks while /auth/config is held send one request and one navigation", async ({ page, auth, api }) => {
    await auth.budget();
    await open(page);
    await refused(page, api);
    const config = auth.proxy.hold("/auth/config", "before");
    await authorize(page, async () => {
      await control(page, "sign-in").click();
      await expect(control(page, "sign-in")).toBeDisabled();
      await control(page, "sign-in").dispatchEvent("click");
      await config.reached;
      config.release();
    });
    await landed(page);
    await expect(tab(page)).toHaveAttribute("data-auth-tab", "signed-in");
    expect(auth.proxy.count("/auth/config")).toBe(1);
    expect(authorizations(auth)).toHaveLength(1);
  });

  test("a failed exchange leaves no session, shows the notice, and a new click signs in", async ({ page, context, auth, api }) => {
    await auth.budget(2);
    auth.stub.overrides.push((form) => (form.has("code") ? { status: 503 } : undefined));
    await open(page);
    await refused(page, api);
    quota(api);
    await authorize(page, () => control(page, "sign-in").click());
    await landed(page);
    await expect(tab(page)).toHaveAttribute("data-auth-notice", "incomplete");
    await expect(page.getByText("Sign-in did not complete, try again.")).toBeVisible();
    const after = await observe(context);
    expect([after["__Secure-sosie_session"], after.sosie_signed_in]).toEqual([undefined, undefined]);
    expect(auth.stub.pairs).toHaveLength(0);
    auth.stub.overrides.length = 0;
    await offered(page);
    await authorize(page, () => control(page, "sign-in").click());
    await landed(page);
    await expect(tab(page)).toHaveAttribute("data-auth-tab", "signed-in");
  });

  test("a restore held at the proxy installs nothing when another tab signs out meanwhile", async ({ page, context, auth, api }) => {
    await signIn(page, api, auth);
    auth.proxy.reset();
    const restore = auth.proxy.hold("/auth/session", "before");
    const other = await context.newPage();
    await open(other);
    await restore.reached;
    await expect(tab(other)).toHaveAttribute("data-auth-tab", "restoring");
    await other.locator("[data-auth-tab]").evaluate((node) => {
      const seen: string[] = [];
      Object.assign(window, { tabsSeen: seen });
      new MutationObserver(() => seen.push(node.getAttribute("data-auth-tab") ?? "")).observe(node, { attributes: true, attributeFilter: ["data-auth-tab"] });
    });
    await control(page, "account").click();
    await control(page, "sign-out").click();
    await expect(tab(page)).toHaveAttribute("data-auth-out", "clicked");
    restore.release();
    await expect(tab(page)).toHaveAttribute("data-auth-out", "confirmed", { timeout: 15_000 });
    await expect(tab(other)).toHaveAttribute("data-auth-busy", "false");
    expect(await other.evaluate(() => (window as unknown as { tabsSeen: string[] }).tabsSeen)).not.toContain("signed-in");
    await expect(tab(other)).toHaveAttribute("data-auth-tab", "anon");
    expect(await observe(context)).toEqual({});
    expect(auth.stub.revoked).toHaveLength(1);
  });
});
