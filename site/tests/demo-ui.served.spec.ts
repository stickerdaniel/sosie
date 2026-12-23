import type { Locator, Page } from "@playwright/test";
import AxeBuilder from "@axe-core/playwright";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import sharp from "sharp";
import { CHIPS } from "../src/lib/demo/on/chips.ts";
import { CLIP_HINT, ERROR_COPY, fallbackCopy, LIMIT_NOTICE, resetsIn, REVIEW_NOTICE, SIGN_IN_NOTICE, SIGN_IN_WARNING, WARNING_COPY } from "../src/lib/demo/on/copy.ts";
import { ASSETS } from "../src/lib/sosie/assets.gen.ts";
import { expect, sequence, stream, test, type Exchange, type Handler, type Mock } from "./mock.ts";
import { trace, TRACES, type Trace } from "./traces.ts";

const LOCK: Record<string, string> = JSON.parse(readFileSync(join(TRACES, "renders.lock.json"), "utf8"));
const MiB = 1 << 20;
async function lagsAtMostOneStep(amount: Locator, held: number, total: number): Promise<void> {
  const step = total / 100 / 1e6;
  const rounding = 0.05;
  const lag = async () => held / 1e6 - parseFloat(await amount.innerText());
  await expect.poll(lag).toBeLessThanOrEqual(step + rounding);
  expect(await lag()).toBeGreaterThanOrEqual(-rounding);
}
const GITHUB = new Set(["https://api.github.com", "https://avatars.githubusercontent.com"]);
const CHIP_TRACES = ["issue-comment", "pull-comment", "issue-comment-emoji", "review-comment-file", "review-6151527002"] as const;
const COMMENT = trace("issue-comment");
const EMOJI = trace("issue-comment-emoji");
const EMOJI_PACK = ASSETS.packs["NotoColorEmoji.ttf"].url;

type Probe = { made: number; terminated: number; live: string[]; status: string[]; held: number; scripts: number };
type Frame = { phase: string; width: number; height: number; stretch: number; overflow: boolean; focusable: boolean; exposed: boolean; top: number; warned: boolean; radius: number };

declare global {
  interface Window {
    probe: { made: number; terminated: number; live: Set<string>; blobs: Map<string, Blob | MediaSource>; status: string[]; links: string[]; gate: { holding: boolean; held: Array<() => void> } };
    reveal: Frame[];
    midway: { height?: number | null; opacity?: number | null };
    loss: { lost?: string; next?: string; action?: string };
    shakes: number;
  }
}

const IMAGE_HTML = '<p dir="auto"><a target="_blank" rel="noopener noreferrer nofollow" href="https://example.invalid/a.png"><img src="https://example.invalid/a.png" alt="example" style="max-width: 100%;"></a></p>';
const LONG = "let clipped = [" + Array.from({ length: 12 }, (_, i) => `value_${i}`).join(", ") + "];";
const CODE_HTML = `<div class="snippet-clipboard-content notranslate position-relative overflow-auto" data-snippet-clipboard-copy-content="${LONG}"><pre class="notranslate"><code class="notranslate">${LONG}\n</code></pre></div>`;
const linkOf = (t: Trace) => ("link" in t.input ? t.input.link : "");
const notFound = (t: Trace): Exchange => ({ ...t.exchanges[0]!, status: 404, headers: {}, body: { text: '{"message":"Not Found"}' } });
const requested: string[] = [];
const authorized: string[] = [];

test.beforeEach(async ({ page }) => {
  requested.length = 0;
  authorized.length = 0;
  page.context().on("request", (request) => {
    requested.push(request.url());
    if ("authorization" in request.headers()) authorized.push(request.url());
  });
  await page.addInitScript(() => {
    const probe: Window["probe"] = { made: 0, terminated: 0, live: new Set(), blobs: new Map(), status: [], links: [], gate: { holding: false, held: [] } };
    window.probe = probe;
    const Original = window.Worker;
    window.Worker = class extends Original {
      constructor(...args: ConstructorParameters<typeof Worker>) {
        probe.made += 1;
        super(...args);
      }
      override terminate(): void {
        probe.terminated += 1;
        super.terminate();
      }
    };
    const post = Original.prototype.postMessage as (this: Worker, ...args: unknown[]) => void;
    Original.prototype.postMessage = function (this: Worker, ...args: unknown[]) {
      const [message] = args;
      if (message && typeof message === "object" && "link" in message) probe.links.push(String(message.link));
      post.apply(this, args);
    };
    const create = URL.createObjectURL.bind(URL);
    const revoke = URL.revokeObjectURL.bind(URL);
    URL.createObjectURL = (blob) => {
      const url = create(blob);
      probe.live.add(url);
      probe.blobs.set(url, blob);
      return url;
    };
    URL.revokeObjectURL = (url) => {
      probe.live.delete(url);
      revoke(url);
    };
    const decode = HTMLImageElement.prototype.decode;
    HTMLImageElement.prototype.decode = function (this: HTMLImageElement) {
      if (!probe.gate.holding) return decode.call(this);
      return new Promise<void>((resolve, reject) => probe.gate.held.push(() => decode.call(this).then(resolve, reject)));
    };
    new MutationObserver(() => {
      const text = document.querySelector('[role="status"]')?.textContent ?? "";
      if (text && probe.status.at(-1) !== text) probe.status.push(text);
    }).observe(document, { subtree: true, childList: true, characterData: true });
  });
});

test.afterEach(async ({ mock }) => {
  const origins = new Set(requested.map((url) => new URL(url).origin));
  const foreign = [...origins].filter((origin) => !GITHUB.has(origin) && !/^http:\/\/127\.0\.0\.1:\d+$/.test(origin) && origin !== "null");
  expect(foreign, "requests to hosts outside the two GitHub hosts and the test origins").toEqual([]);
  expect(requested.filter((url) => url.startsWith("http") && new URL(url).pathname.startsWith("/auth/")), "sign-in requests").toEqual([]);
  expect(mock.demoHits.filter((path) => path.startsWith("/auth/")), "sign-in requests at the demo server").toEqual([]);
  expect(mock.requests.filter((r) => "authorization" in r.headers).map((r) => r.url), "GitHub requests with Authorization").toEqual([]);
  expect(authorized, "browser requests with Authorization").toEqual([]);
});

const probe = (page: Page): Promise<Probe> =>
  page.evaluate(() => ({
    made: window.probe.made,
    terminated: window.probe.terminated,
    live: [...window.probe.live],
    status: [...window.probe.status],
    held: window.probe.gate.held.length,
    scripts: document.scripts.length,
  }));

const ready = (page: Page) => expect(page.getByRole("button", { name: "Render", exact: true })).toBeEnabled();

async function open(page: Page, mock: Mock, { query = "", now = COMMENT.now, width = 390 as 390 | 1011 } = {}): Promise<void> {
  await page.clock.setFixedTime(now);
  await page.goto(`${mock.demo}/${query}`, { waitUntil: "load" });
  await expect(page.locator('meta[name="sosie-demo"]')).toHaveAttribute("content", "on");
  await ready(page);
  await page.getByRole("radio", { name: "Light" }).click();
  await page.getByRole("radio", { name: width === 390 ? "Narrow" : "Wide" }).click();
}

const warmed = (mock: Mock) => expect.poll(() => mock.demoHits.filter((path) => path === ASSETS.wasm.url).length).toBe(1);

async function enter(page: Page, link: string, how: "Enter" | "Render" = "Enter"): Promise<void> {
  await ready(page);
  await page.getByLabel("GitHub link").fill(link);
  if (how === "Enter") await page.getByLabel("GitHub link").press("Enter");
  else await page.getByRole("button", { name: "Render", exact: true }).click();
}

async function png(page: Page): Promise<string> {
  await expect(page.locator("[data-demo-image]")).toBeVisible({ timeout: 30_000 });
  const download = page.waitForEvent("download");
  await page.getByRole("link", { name: "Download PNG" }).click();
  return page.evaluate(async (url) => {
    const blob = window.probe.blobs.get(url);
    if (!(blob instanceof Blob)) throw new Error(`Download PNG points at ${url}, which is no Blob URL`);
    const digest = await crypto.subtle.digest("SHA-256", await blob.arrayBuffer());
    return Array.from(new Uint8Array(digest), (byte) => byte.toString(16).padStart(2, "0")).join("");
  }, (await download).url());
}

async function natural(page: Page) {
  return page.locator("[data-demo-image]").evaluate((img: HTMLImageElement) => ({ width: img.naturalWidth, height: img.naturalHeight, overflow: document.documentElement.scrollWidth > innerWidth }));
}

const answering = (t: Trace): Handler => sequence(t.exchanges);

async function fitsWidth(dialog: Locator): Promise<void> {
  const fit = await dialog.evaluate((node) => ({ overflow: node.scrollWidth - node.clientWidth, right: node.querySelector("img")!.getBoundingClientRect().right - node.getBoundingClientRect().right }));
  expect(fit.overflow).toBe(0);
  expect(fit.right).toBeLessThanOrEqual(0);
}

async function awayAndBack(page: Page): Promise<void> {
  await page.getByRole("link", { name: "About" }).click();
  await page.waitForURL(/\/about$/);
  await page.goBack();
  await expect(page.getByLabel("GitHub link")).toBeVisible();
}
const alert = (page: Page) => page.getByRole("alert");

function edited(t: Trace, index: number, change: (body: Record<string, unknown>) => void): Exchange[] {
  return t.exchanges.map((exchange, i) => {
    if (i !== index || !("text" in exchange.body)) return exchange;
    const body = JSON.parse(exchange.body.text);
    change(body);
    return { ...exchange, body: { text: JSON.stringify(body) } };
  });
}

test("T0: the page is styled and hydrated, and Enter sets the status", async ({ page, mock }) => {
  const sheets: Array<{ status: number; type: string }> = [];
  page.on("response", (response) => {
    if (response.request().resourceType() === "stylesheet") sheets.push({ status: response.status(), type: response.headers()["content-type"] ?? "" });
  });
  await open(page, mock);
  expect(sheets.length).toBeGreaterThan(0);
  for (const sheet of sheets) expect(sheet).toEqual({ status: 200, type: "text/css" });
  expect(await page.locator("[data-demo-frame]").evaluate((frame) => getComputedStyle(frame).borderTopLeftRadius)).toBe("15px");
  mock.handle(answering(COMMENT));
  await enter(page, linkOf(COMMENT));
  await expect.poll(async () => (await probe(page)).status.length).toBeGreaterThan(0);
  await png(page);
});

test.describe("T1", () => {
  for (const [index, chip] of CHIPS.entries()) {
    test(`the ${chip.label} chip shows its locked PNG, and Download gives the same bytes`, async ({ page, mock }) => {
      test.setTimeout(60_000);
      const t = trace(CHIP_TRACES[index]!);
      await page.setViewportSize({ width: 390, height: 810 });
      await open(page, mock, { now: t.now });
      mock.handle(answering(t));
      await page.getByRole("button", { name: chip.label, exact: true }).click();
      expect(await png(page)).toBe(LOCK[`${t.name}-390-light.png`]);
      expect(mock.mismatches).toEqual([]);
      const size = await natural(page);
      expect(size.overflow).toBe(false);
      expect(size.width).toBeGreaterThan(0);
      expect(new URL(page.url()).searchParams.get("url")).toBe(chip.link);
    });
  }

  for (const how of ["Enter", "Render"] as const) {
    test(`a link without scheme renders by ${how}`, async ({ page, mock }) => {
      await open(page, mock);
      mock.handle(answering(COMMENT));
      await enter(page, linkOf(COMMENT).replace(/^https:\/\//, ""), how);
      expect(await png(page)).toBe(LOCK["issue-comment-390-light.png"]);
    });
  }

  async function beforeHydration(page: Page, mock: Mock) {
    let hydrate!: () => void;
    const held = new Promise<void>((resolve) => (hydrate = resolve));
    await page.route(/\/_app\/immutable\/nodes\/2\./, async (route) => {
      await held;
      await route.continue();
    });
    await page.setViewportSize({ width: 390, height: 810 });
    await page.clock.setFixedTime(COMMENT.now);
    await page.goto(`${mock.demo}/`, { waitUntil: "load" });
    await expect(page.getByRole("button", { name: "Render", exact: true })).toBeDisabled();
    mock.handle(answering(COMMENT));
    return hydrate;
  }

  test("an Enter pressed before the demo is ready renders once it is ready", async ({ page, mock }) => {
    const hydrate = await beforeHydration(page, mock);
    await page.getByLabel("GitHub link").fill(linkOf(COMMENT));
    await page.getByLabel("GitHub link").press("Enter");
    hydrate();
    expect(await png(page)).toBe(LOCK["issue-comment-390-light.png"]);
  });

  test("a link typed after an early Enter waits for a new Enter", async ({ page, mock }) => {
    const hydrate = await beforeHydration(page, mock);
    await page.getByLabel("GitHub link").press("Enter");
    await page.getByLabel("GitHub link").fill(linkOf(COMMENT));
    hydrate();
    await ready(page);
    await page.waitForTimeout(500);
    expect(mock.requests).toEqual([]);
    expect(new URL(page.url()).searchParams.has("url")).toBe(false);
    await page.getByLabel("GitHub link").press("Enter");
    expect(await png(page)).toBe(LOCK["issue-comment-390-light.png"]);
  });

  test("Ctrl+Enter after an edit submits the same link before and after hydration", async ({ page, mock }) => {
    const field = page.getByLabel("GitHub link");
    const edit = async () => {
      await field.press("Enter");
      await field.fill(linkOf(COMMENT));
      await field.press("Control+Enter");
    };
    const hydrate = await beforeHydration(page, mock);
    await edit();
    hydrate();
    await ready(page);
    const early = new URL(page.url()).searchParams.get("url");
    if (early) expect(await png(page)).toBe(LOCK["issue-comment-390-light.png"]);

    await page.goto(`${mock.demo}/`, { waitUntil: "load" });
    await ready(page);
    mock.handle(answering(COMMENT));
    await edit();
    expect(early).toBe(new URL(page.url()).searchParams.get("url"));
  });

  test("the theme and width toggles redraw without a GitHub request", async ({ page, mock }) => {
    await open(page, mock);
    mock.handle(answering(COMMENT));
    await enter(page, linkOf(COMMENT));
    expect(await png(page)).toBe(LOCK["issue-comment-390-light.png"]);
    const sent = mock.requests.length;
    await page.getByRole("radio", { name: "Dark" }).click();
    await expect.poll(() => png(page), { timeout: 30_000 }).toBe(LOCK["issue-comment-390-dark.png"]);
    await page.getByRole("radio", { name: "Wide" }).click();
    await expect.poll(() => png(page), { timeout: 30_000 }).toBe(LOCK["issue-comment-1011-dark.png"]);
    await page.getByRole("radio", { name: "Light" }).click();
    await expect.poll(() => png(page), { timeout: 30_000 }).toBe(LOCK["issue-comment-1011-light.png"]);
    expect(mock.requests).toHaveLength(sent);
  });
});

test.describe("T2", () => {
  const refused = ["not a link", "javascript:alert(1)", "https://evil.example/github.com/x", "https://github.com.evil.example/x", "https://user@github.com/x", "http://github.com/x", `https://github.com/${"a".repeat(2049 - "https://github.com/".length)}`];
  for (const how of ["Enter", "Render"] as const) {
    test(`refused links show url-unsupported by ${how} and start no worker`, async ({ page, mock }) => {
      await open(page, mock);
      await warmed(mock);
      const before = await probe(page);
      for (const text of refused) {
        await enter(page, text, how);
        await expect(alert(page)).toHaveText(ERROR_COPY["url-unsupported"]!);
      }
      expect((await probe(page)).made).toBe(before.made);
      expect(mock.requests).toEqual([]);
    });
  }

  test("each refused submit of the same link inserts a new alert with the full message", async ({ page, mock }) => {
    await page.addInitScript(() => {
      const alerts: string[] = [];
      Object.assign(window, { alerts });
      new MutationObserver((records) => {
        for (const record of records)
          for (const node of record.addedNodes)
            if (node instanceof Element) for (const alert of [node, ...node.querySelectorAll("*")]) if (alert.getAttribute("role") === "alert") queueMicrotask(() => alerts.push(alert.textContent ?? ""));
      }).observe(document, { subtree: true, childList: true });
    });
    const alerts = () => page.evaluate(() => (window as unknown as { alerts: string[] }).alerts);
    const again = () => page.getByLabel("GitHub link").press("Enter");
    await open(page, mock);
    for (const text of ["", "not a link"]) {
      await enter(page, text);
      await again();
    }
    await expect.poll(alerts).toEqual(Array(4).fill(ERROR_COPY["url-unsupported"]));
    mock.handle(sequence([{ ...COMMENT.exchanges[0]!, status: 403, headers: { "X-RateLimit-Remaining": "0", "X-RateLimit-Reset": String(COMMENT.now / 1000 + 600) }, body: { text: "{}" } }]));
    await enter(page, linkOf(COMMENT));
    await expect(alert(page)).toContainText("The limit resets in 10 minutes.");
    await again();
    await expect.poll(async () => (await alerts()).slice(4).filter((text) => text.includes("The limit resets in 10 minutes.")).length).toBe(2);
  });

  test("markup and a hostile login from GitHub stay text", async ({ page, mock }) => {
    test.setTimeout(60_000);
    const login = `a<b>"c'&`;
    const exchanges = edited(EMOJI, 0, (body) => {
      body.user = { ...(body.user as object), login };
      body.body_html = '<p dir="auto">&lt;b&gt;x&lt;/b&gt; 😀 <script>window.injected = 1</script></p>';
    });
    let dialogs = 0;
    page.on("dialog", (dialog) => {
      dialogs += 1;
      void dialog.dismiss();
    });
    await open(page, mock, { now: EMOJI.now });
    const scripts = (await probe(page)).scripts;
    mock.fail(EMOJI_PACK);
    mock.handle(sequence(exchanges));
    await enter(page, linkOf(EMOJI));
    const text = page.locator("[data-demo-text]");
    await expect(text).toContainText("<b>x</b>", { timeout: 30_000 });
    await expect(text).toContainText(login);
    expect(await text.evaluate((node) => [...node.childNodes].every((child) => child.nodeType === Node.TEXT_NODE))).toBe(true);
    expect((await probe(page)).scripts).toBe(scripts);
    expect(await page.evaluate(() => "injected" in window)).toBe(false);
    expect(dialogs).toBe(0);
  });
});

test.describe("T3", () => {
  for (const name of ["reply", "review-26", "review-comment-reservation", "review-outgrows", "review-page-100"]) {
    test(`the ${name} error shows its copy`, async ({ page, mock }) => {
      test.setTimeout(60_000);
      const t = trace(name);
      await open(page, mock, { now: t.now });
      mock.handle(answering(t));
      await enter(page, linkOf(t));
      const code = JSON.parse(t.expected).code as string;
      await expect(alert(page)).toContainText(ERROR_COPY[code]!, { timeout: 30_000 });
    });
  }

  const PRIMARY = '{"message":"API rate limit exceeded for 203.0.113.7."}';
  const SECONDARY = '{"message":"You have exceeded a secondary rate limit. Please wait a few minutes before you try again."}';
  const PAUSE = `${ERROR_COPY["rate-limited-secondary"]!} Try again in 1 min. Signing in does not lift this pause.`;
  const second = COMMENT.now / 1000;
  const rows: Array<[string, number, string, Record<string, string>, string]> = [
    ["403 with no calls left and a reset 60 s ahead", 403, PRIMARY, { "X-RateLimit-Remaining": "0", "X-RateLimit-Reset": String(second + 60) }, `${LIMIT_NOTICE.lead} The limit resets in 1 minute.`],
    ["403 with no calls left and a reset 120 s ahead", 403, PRIMARY, { "X-RateLimit-Remaining": "0", "X-RateLimit-Reset": String(second + 120) }, `${LIMIT_NOTICE.lead} The limit resets in 2 minutes.`],
    ["403 with no calls left and a reset 23 min ahead", 403, PRIMARY, { "X-RateLimit-Remaining": "0", "X-RateLimit-Reset": String(second + 1380) }, `${LIMIT_NOTICE.lead} The limit resets in 23 minutes.`],
    ["429 with no calls left and a reset 23 min ahead", 429, PRIMARY, { "X-RateLimit-Remaining": "0", "X-RateLimit-Reset": String(second + 1380) }, `${LIMIT_NOTICE.lead} The limit resets in 23 minutes.`],
    ["403 with no calls left and an unreadable reset", 403, PRIMARY, { "X-RateLimit-Remaining": "0", "X-RateLimit-Reset": "soon" }, `${LIMIT_NOTICE.lead} The limit resets in 60 minutes.`],
    ["429 with Retry-After 30", 429, "{}", { "Retry-After": "30" }, PAUSE],
    ["429 with Retry-After 60", 429, "{}", { "Retry-After": "60" }, PAUSE],
    ["403 with Retry-After 30 and no calls left", 403, PRIMARY, { "X-RateLimit-Remaining": "0", "Retry-After": "30" }, PAUSE],
    ["403 with a secondary limit message", 403, SECONDARY, {}, PAUSE],
    ["403 with a secondary limit message and no calls left", 403, SECONDARY, { "X-RateLimit-Remaining": "0", "X-RateLimit-Reset": String(second + 1380) }, `${ERROR_COPY["rate-limited-secondary"]!} Try again in 23 min. Signing in does not lift this pause.`],
    ["429 with no headers", 429, "{}", {}, PAUSE],
    ["429 with 5 calls left", 429, "{}", { "X-RateLimit-Remaining": "5" }, PAUSE],
    ["429 with an empty body", 429, "", {}, PAUSE],
    ["403 for a permission", 403, '{"message":"Resource not accessible by integration"}', {}, ERROR_COPY.forbidden!],
    ["404", 404, '{"message":"Not Found"}', {}, ERROR_COPY["not-found-or-private"]!],
  ];
  for (const [name, status, body, headers, copy] of rows) {
    test(`${name} shows its copy`, async ({ page, mock }) => {
      await open(page, mock);
      mock.handle(sequence([{ ...COMMENT.exchanges[0]!, status, headers, body: { text: body } }]));
      await enter(page, linkOf(COMMENT));
      await expect(alert(page)).toContainText(copy);
    });
  }

  for (const [kind, text] of [["an empty", ""], ["a refused", "not a link"]] as const) {
    test(`${kind} link keeps the hero and the example links and draws the field red until the next keystroke`, async ({ page, mock }) => {
      await open(page, mock);
      const field = page.getByLabel("GitHub link");
      const chips = page.getByRole("group", { name: "Example links" });
      const color = (which: "color" | "placeholder") => field.evaluate((input, which) => getComputedStyle(input, which === "placeholder" ? "::placeholder" : null).color, which);
      const idle = { text: await color("color"), placeholder: await color("placeholder") };
      await enter(page, text);
      await expect(alert(page)).toHaveText(ERROR_COPY["url-unsupported"]!);
      await expect(page.locator("[data-hero]")).toBeVisible();
      await expect(field).toHaveAttribute("aria-invalid", "true");
      await expect(field).toHaveAccessibleDescription(ERROR_COPY["url-unsupported"]!);
      await expect(chips).toBeVisible();
      expect(await alert(page).evaluate((node) => node.getBoundingClientRect().height)).toBeLessThanOrEqual(1);
      expect(await color(text ? "color" : "placeholder")).not.toBe(text ? idle.text : idle.placeholder);
      await field.press("End");
      await field.pressSequentially("x");
      await expect(alert(page)).toHaveCount(0);
      await expect(field).not.toHaveAttribute("aria-invalid", "true");
      expect(await color("color")).toBe(idle.text);
    });
  }

  const quota = (reset: number): Exchange => ({ ...COMMENT.exchanges[0]!, status: 403, headers: { "X-RateLimit-Remaining": "0", "X-RateLimit-Reset": String(reset) }, body: { text: "{}" } });
  test("a missing comment shows one bar on top of the red field, keeps the example links and clears on the next keystroke", async ({ page, mock }) => {
    const copy = ERROR_COPY["not-found-or-private"]!;
    await open(page, mock);
    mock.handle(sequence([notFound(COMMENT)]));
    const field = page.getByLabel("GitHub link");
    await enter(page, linkOf(COMMENT));
    const bar = alert(page);
    await expect(bar).toHaveCount(1);
    await expect(bar).toContainText(copy);
    await expect(field).toHaveAttribute("aria-invalid", "true");
    await expect(field).toHaveAccessibleDescription(copy);
    await expect(page.getByRole("group", { name: "Example links" })).toBeVisible();
    await expect(page.getByRole("button", { name: "Sign in with GitHub" })).toHaveCount(0);
    const [top, box] = await bar.evaluate((node) =>
      [node, document.querySelector("[data-demo-field]")!].map((element) => {
        const { x, y, width, height } = element.getBoundingClientRect();
        return { x, y, width, height };
      }),
    );
    expect(Math.abs(top!.y + top!.height - 1 - box!.y)).toBeLessThanOrEqual(1);
    expect(Math.abs(top!.x - box!.x) + Math.abs(top!.width - box!.width)).toBeLessThanOrEqual(1);
    await field.press("End");
    await field.pressSequentially("x");
    await expect(alert(page)).toHaveCount(0);
    await expect(field).not.toHaveAttribute("aria-invalid", "true");
    await expect(page.locator('[data-demo-field="error"]')).toHaveCount(0);
  });

  const limitNotice = (page: Page) => page.locator("[data-demo-limit]");
  const KIND_TRACES = [
    ["an issue comment", "issue-comment"],
    ["a pull request comment", "pull-comment"],
    ["a review comment", "review-comment-file"],
    ["a whole review", "review-6151527002"],
  ] as const;
  for (const [kind, name] of KIND_TRACES) {
    test(`a used-up quota without sign-in on ${kind} link shows the limit notice in place of the preview and no red bar`, async ({ page, mock }) => {
      const t = trace(name);
      await open(page, mock, { now: t.now });
      mock.handle(sequence([{ ...t.exchanges[0]!, status: 403, headers: { "X-RateLimit-Remaining": "0", "X-RateLimit-Reset": String(t.now / 1000 + 2460) }, body: { text: "{}" } }]));
      await enter(page, linkOf(t));
      const notice = limitNotice(page);
      await expect(notice).toHaveRole("alert");
      await expect(notice.getByRole("paragraph")).toHaveText([LIMIT_NOTICE.title, `${LIMIT_NOTICE.lead} The limit resets in 41 minutes.`]);
      await expect(notice.getByRole("button", { name: LIMIT_NOTICE.action })).toBeEnabled();
      await expect(page.getByRole("region", { name: "Image preview" }).locator("[data-hero]")).toHaveCount(0);
      await expect(page.locator("#demo-url-error")).toHaveCount(0);
      await expect(page.getByRole("button", { name: "Sign in with GitHub" })).toHaveCount(0);
      await expect(page.getByLabel("GitHub link")).not.toHaveAttribute("aria-invalid", "true");
      await expect(page.getByRole("link", { name: "Download PNG" })).toHaveCount(0);
    });
  }

  test("the next keystroke after the limit notice brings back the image drawn before it", async ({ page, mock }) => {
    await open(page, mock);
    mock.handle(sequence(COMMENT.exchanges));
    await enter(page, linkOf(COMMENT));
    const image = page.locator('[data-reveal="done"] [data-demo-image]');
    await expect(image).toBeVisible({ timeout: 30_000 });
    await page.evaluate(() => {
      window.shakes = 0;
      document.addEventListener("animationstart", (event) => (window.shakes += event.animationName.includes("shake") ? 1 : 0));
    });
    mock.handle(sequence([quota(COMMENT.now / 1000 + 1380)]));
    await enter(page, linkOf(COMMENT));
    await expect(limitNotice(page)).toContainText(resetsIn(1380));
    await expect(image).toHaveCount(0);
    await page.getByLabel("GitHub link").press("End");
    await page.getByLabel("GitHub link").pressSequentially("x");
    await expect(limitNotice(page)).toHaveCount(0);
    await expect(image).toBeVisible();
    await expect(page.getByRole("link", { name: "Download PNG" })).toBeVisible();
    await page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))));
    expect(await page.evaluate(() => window.shakes)).toBe(0);
  });

  test("the limit notice ends at GitHub's reset and brings back the image drawn before it", async ({ page, mock }) => {
    await page.clock.install({ time: COMMENT.now });
    await page.goto(`${mock.demo}/`, { waitUntil: "load" });
    await ready(page);
    await page.getByRole("radio", { name: "Light" }).click();
    await page.getByRole("radio", { name: "Narrow" }).click();
    mock.handle(sequence(COMMENT.exchanges));
    await enter(page, linkOf(COMMENT));
    const image = page.locator('[data-reveal="done"] [data-demo-image]');
    await expect(image).toBeVisible({ timeout: 30_000 });
    mock.handle(sequence([quota(COMMENT.now / 1000 + 60)]));
    await enter(page, linkOf(COMMENT));
    await expect(limitNotice(page)).toContainText("The limit resets in 1 minute.");
    await limitNotice(page).getByRole("button", { name: LIMIT_NOTICE.action }).focus();
    await page.clock.fastForward(61_000);
    await expect(limitNotice(page)).toHaveCount(0);
    await expect(page.getByLabel("GitHub link")).toBeFocused();
    await expect(image).toBeVisible();
    await expect(page.getByRole("link", { name: "Download PNG" })).toBeVisible();
  });

  test("a reset that already passed leaves the reset time out of the limit notice", async ({ page, mock }) => {
    await open(page, mock);
    mock.handle(sequence([quota(COMMENT.now / 1000 - 30)]));
    await enter(page, linkOf(COMMENT));
    await expect(limitNotice(page).getByRole("paragraph")).toHaveText([LIMIT_NOTICE.title, LIMIT_NOTICE.lead]);
  });

  test("the limit notice hides the Try again button of an earlier text fallback until the next keystroke", async ({ page, mock }) => {
    await open(page, mock, { now: EMOJI.now });
    mock.fail(EMOJI_PACK);
    mock.handle(answering(EMOJI));
    await enter(page, linkOf(EMOJI));
    const retry = page.getByRole("button", { name: "Try again", exact: true });
    await expect(retry).toBeVisible({ timeout: 30_000 });
    mock.handle(sequence([quota(EMOJI.now / 1000 + 1380)]));
    await enter(page, linkOf(COMMENT));
    await expect(limitNotice(page)).toBeVisible();
    await expect(retry).toHaveCount(0);
    await page.getByLabel("GitHub link").press("End");
    await page.getByLabel("GitHub link").pressSequentially("x");
    await expect(retry).toBeVisible();
  });

  test("a used-up quota in a browser that cannot sign in asks only to wait", async ({ page, mock }) => {
    await page.addInitScript(() => Object.defineProperty(Navigator.prototype, "locks", { get: () => undefined }));
    await open(page, mock);
    mock.handle(sequence([quota(COMMENT.now / 1000 + 1380)]));
    await enter(page, linkOf(COMMENT));
    await expect(alert(page)).toHaveText(`${ERROR_COPY["rate-limited"]!} Try again in 23 min.`);
    await expect(page.getByRole("button", { name: "Sign in with GitHub" })).toHaveCount(0);
    await expect(page.locator("[data-demo-limit]")).toHaveCount(0);
  });

  test("a failed render keeps the image drawn before it", async ({ page, mock }) => {
    await open(page, mock);
    mock.handle(sequence(COMMENT.exchanges));
    await enter(page, linkOf(COMMENT));
    const image = page.locator("[data-demo-image]");
    await expect(image).toBeVisible({ timeout: 30_000 });
    const src = await image.getAttribute("src");
    mock.handle(sequence([notFound(COMMENT)]));
    await enter(page, linkOf(COMMENT));
    await expect(alert(page)).toContainText(ERROR_COPY["not-found-or-private"]!);
    await expect(image).toBeVisible();
    await expect(image).toHaveAttribute("src", src!);
    expect(await image.evaluate((img: HTMLImageElement) => img.decode().then(() => img.naturalWidth > 0, () => false))).toBe(true);
  });

  for (const kind of ["refused", "failed"] as const) {
    test(`after a ${kind} link, Dark redraws the image drawn before it`, async ({ page, mock }) => {
      await open(page, mock);
      mock.handle(sequence(COMMENT.exchanges));
      await enter(page, linkOf(COMMENT));
      const image = page.locator('[data-reveal="done"] [data-demo-image]');
      await expect(image).toBeVisible({ timeout: 30_000 });
      const src = await image.getAttribute("src");
      if (kind === "failed") mock.handle(sequence([notFound(trace("pull-comment"))]));
      await enter(page, kind === "failed" ? linkOf(trace("pull-comment")) : "not a link");
      await expect(alert(page)).toBeVisible();
      await page.getByRole("radio", { name: "Dark" }).click();
      await expect(page.locator("[data-demo-frame]")).toHaveAttribute("data-render-theme", "dark", { timeout: 30_000 });
      await expect(image).not.toHaveAttribute("src", src!);
    });
  }

  test("after a failed render, the address and Try again keep the link of the shown text", async ({ page, mock }) => {
    await open(page, mock, { now: EMOJI.now });
    mock.fail(EMOJI_PACK);
    mock.handle(answering(EMOJI));
    await enter(page, linkOf(EMOJI));
    const fallback = page.locator('[data-demo-banner="fallback"]');
    await expect(fallback).toContainText(fallbackCopy({ file: "NotoColorEmoji.ttf", reason: "pack-failed" }), { timeout: 30_000 });
    const pull = trace("pull-comment");
    mock.handle(sequence([notFound(pull)]));
    await enter(page, linkOf(pull));
    await expect(alert(page)).toHaveText(ERROR_COPY["not-found-or-private"]!);
    await expect(fallback).toBeVisible();
    expect(new URL(page.url()).searchParams.get("url")).toBe(linkOf(EMOJI));
    const sent = mock.requests.length;
    mock.fail(EMOJI_PACK);
    mock.handle(answering(EMOJI));
    await page.getByRole("button", { name: "Try again", exact: true }).click();
    await expect(alert(page)).toHaveCount(0);
    await expect.poll(() => mock.requests.length).toBeGreaterThan(sent);
    await expect(fallback).toContainText(fallbackCopy({ file: "NotoColorEmoji.ttf", reason: "pack-failed" }), { timeout: 30_000 });
    expect(mock.mismatches).toEqual([]);
  });

  test("the theme and width choices are disabled while a text fallback shows", async ({ page, mock }) => {
    await open(page, mock, { now: EMOJI.now });
    mock.fail(EMOJI_PACK);
    mock.handle(answering(EMOJI));
    await enter(page, linkOf(EMOJI));
    await expect(page.locator('[data-demo-banner="fallback"]')).toBeVisible({ timeout: 30_000 });
    for (const name of ["Dark", "Light", "Narrow", "Wide"]) await expect(page.getByRole("radio", { name, exact: true })).toBeDisabled();
  });

  test("an image in the comment shows the missing-media warning below the drawn comment", async ({ page, mock }) => {
    await open(page, mock);
    mock.handle(sequence(edited(COMMENT, 0, (body) => (body.body_html = IMAGE_HTML))));
    await enter(page, linkOf(COMMENT));
    await expect(page.locator("[data-demo-image]")).toBeVisible({ timeout: 30_000 });
    await expect(page.locator('[data-demo-banner="warnings"] li')).toHaveText([WARNING_COPY["missing-media"]!]);
  });

  const CLIPPED = `${WARNING_COPY["overflow-clipped"]} ${CLIP_HINT}`;
  const SIGN_IN_CASES = [
    { kind: "whole review", trace: trace("review-6151527002"), notice: REVIEW_NOTICE, lines: [CLIPPED], unsupported: [CLIPPED, SIGN_IN_WARNING] },
    { kind: "review comment", trace: trace("review-comment-file"), notice: SIGN_IN_NOTICE["thread-state-unknown"], lines: [], unsupported: [WARNING_COPY["thread-state-unknown"]] },
  ];
  const signInNotice = (page: Page) => page.locator('[data-demo-banner="sign-in"]');
  for (const { kind, trace: t, notice: text, lines, unsupported } of SIGN_IN_CASES) {
    test(`a signed-out ${kind} shows its sign-in notice on top of the preview in place of the sign-in warning lines`, async ({ page, mock }) => {
      await open(page, mock, { now: t.now });
      mock.handle(answering(t));
      await enter(page, linkOf(t));
      await expect(page.locator('[data-reveal="done"] [data-demo-image]')).toBeVisible({ timeout: 30_000 });
      const notice = signInNotice(page);
      await expect(notice).toHaveRole("status");
      await expect(notice).toContainText(text);
      await expect(notice.getByRole("button", { name: "Sign in", exact: true })).toBeEnabled();
      const [top, preview] = await Promise.all([notice.boundingBox(), page.getByRole("region", { name: "Image preview" }).boundingBox()]);
      expect(top!.y + top!.height).toBeLessThanOrEqual(preview!.y + 1);
      await expect(page.locator('[data-demo-banner="warnings"] li')).toHaveText(lines);
    });

    test(`a ${kind} in a browser that cannot sign in keeps its sign-in warning line and shows no notice`, async ({ page, mock }) => {
      await page.addInitScript(() => Object.defineProperty(Navigator.prototype, "locks", { get: () => undefined }));
      await open(page, mock, { now: t.now });
      mock.handle(answering(t));
      await enter(page, linkOf(t));
      await expect(page.locator('[data-demo-banner="warnings"] li')).toHaveText(unsupported, { timeout: 30_000 });
      await expect(signInNotice(page)).toHaveCount(0);
    });
  }

  test("the actions of a drawn review show the hand cursor", async ({ page, mock }) => {
    const review = trace("review-comment-file");
    await open(page, mock, { now: review.now });
    mock.handle(answering(review));
    await enter(page, linkOf(review));
    await expect(page.locator('[data-reveal="done"] [data-demo-image]')).toBeVisible({ timeout: 30_000 });
    const full = page.getByRole("button", { name: "Open full size" });
    for (const action of [signInNotice(page).getByRole("button", { name: "Sign in", exact: true }), full, page.getByRole("link", { name: "Download PNG" })]) {
      await expect(action).toHaveCSS("cursor", "pointer");
    }
    await full.click();
    await expect(page.getByRole("dialog", { name: "Full-size image" }).getByRole("button", { name: "Close", exact: true })).toHaveCSS("cursor", "pointer");
  });

  test("Try again shows the hand cursor and the unavailable download of a text fallback the arrow", async ({ page, mock }) => {
    await open(page, mock, { now: EMOJI.now });
    mock.fail(EMOJI_PACK);
    mock.handle(answering(EMOJI));
    await enter(page, linkOf(EMOJI));
    await expect(page.locator('[data-demo-banner="fallback"]')).toBeVisible({ timeout: 30_000 });
    await expect(page.getByRole("button", { name: "Try again", exact: true })).toHaveCSS("cursor", "pointer");
    await expect(page.locator('a[download][aria-disabled="true"]')).toHaveCSS("cursor", "default");
  });

  test("code under the copy button shows no line about clipped content", async ({ page, mock }) => {
    await open(page, mock);
    mock.handle(sequence(edited(COMMENT, 0, (body) => (body.body_html = CODE_HTML.replaceAll(LONG, "x".repeat(40))))));
    await enter(page, linkOf(COMMENT));
    await expect(page.locator('[data-reveal="done"] [data-demo-image]')).toBeVisible({ timeout: 30_000 });
    await expect(page.locator('[data-demo-banner="warnings"]')).toHaveCount(0);
  });

  test("a clipped code line suggests Wide only in the Narrow view", async ({ page, mock }) => {
    await open(page, mock);
    mock.handle(sequence(edited(COMMENT, 0, (body) => (body.body_html = CODE_HTML))));
    await enter(page, linkOf(COMMENT));
    await expect(page.locator("[data-demo-image]")).toBeVisible({ timeout: 30_000 });
    const items = page.locator('[data-demo-banner="warnings"] li');
    await expect(items).toHaveText([`${WARNING_COPY["overflow-clipped"]} ${CLIP_HINT}`]);
    const narrow = await page.locator("[data-demo-image]").evaluate((img: HTMLImageElement) => img.naturalWidth);
    await page.getByRole("radio", { name: "Wide" }).click();
    await expect.poll(() => page.locator('[data-reveal="done"] [data-demo-image]').evaluate((img: HTMLImageElement) => img.naturalWidth)).toBeGreaterThan(narrow);
    await expect(items).toHaveText([WARNING_COPY["overflow-clipped"]!]);
  });

  test("a full block refuses the next link without a worker or a request", async ({ page, mock }) => {
    await open(page, mock);
    mock.handle(sequence([{ ...COMMENT.exchanges[0]!, status: 403, headers: { "X-RateLimit-Remaining": "0", "X-RateLimit-Reset": String(COMMENT.now / 1000 + 600) }, body: { text: "{}" } }]));
    await enter(page, linkOf(COMMENT));
    await expect(alert(page)).toContainText("The limit resets in 10 minutes.");
    await limitNotice(page).evaluate((node) => node.setAttribute("data-seen", ""));
    const before = await probe(page);
    const sent = mock.requests.length;
    await enter(page, linkOf(trace("pull-comment")));
    await expect(alert(page)).toContainText("The limit resets in 10 minutes.");
    await expect(page.locator("[data-demo-limit][data-seen]")).toHaveCount(0);
    expect((await probe(page)).made).toBe(before.made);
    expect(mock.requests).toHaveLength(sent);
  });
});

test.describe("T4", () => {
  test("a chip supersedes a job that waits for the module", async ({ page, mock }) => {
    test.setTimeout(60_000);
    const module = mock.hold(ASSETS.wasm.url, { firstBytes: 65_536 });
    await open(page, mock);
    await module.reached;
    mock.handle(answering(trace("pull-comment")));
    await enter(page, linkOf(COMMENT));
    await expect(page.locator("[data-demo-strip]")).toContainText(/ of [\d.]+ MB/);
    await page.getByRole("button", { name: "Pull request comment", exact: true }).click();
    await Promise.race([module.closed, page.waitForTimeout(2_000).then(() => Promise.reject(new Error("the held module stayed open")))]);
    expect(await png(page)).toBe(LOCK["pull-comment-390-light.png"]);
    await expect(page.getByRole("button", { name: /^(Cancel|Stop)$/ })).toHaveCount(0);
  });

  test("the dot field stays without interim text while the link field shows pack progress, until a chip supersedes the job", async ({ page, mock }) => {
    test.setTimeout(60_000);
    const held = 8 * MiB;
    const total = ASSETS.packs["NotoColorEmoji.ttf"].bytes;
    const pack = mock.hold(EMOJI_PACK, { firstBytes: held });
    await open(page, mock, { now: EMOJI.now });
    mock.handle(sequence([...EMOJI.exchanges, ...COMMENT.exchanges]));
    await enter(page, linkOf(EMOJI));
    await pack.reached;
    await expect(page.locator('[data-reveal="loading"] canvas')).toBeVisible();
    await expect(page.locator("[data-demo-text]")).toHaveCount(0);
    const field = page.getByLabel("GitHub link").locator("xpath=..");
    const line = field.getByRole("progressbar", { name: "Progress" });
    const amount = field.getByText(new RegExp(`^[\\d.]+ of ${(total / 1e6).toFixed(1)} MB$`));
    const expected = Math.round(70 + (24 * held) / total);
    await expect.poll(() => line.evaluate((bar: HTMLProgressElement) => bar.value)).toBeGreaterThanOrEqual(expected - 1);
    expect(await line.evaluate((bar: HTMLProgressElement) => bar.value)).toBeLessThanOrEqual(expected);
    await lagsAtMostOneStep(amount, held, total);
    await expect(line).toHaveAttribute("aria-valuetext", `Loading the emoji font, ${await amount.innerText()}`);
    await expect(page.locator("[data-demo-frame] progress")).toHaveCount(0);
    await page.getByRole("button", { name: "Issue comment", exact: true }).click();
    await pack.closed;
    expect(await png(page)).toBe(LOCK["issue-comment-390-light.png"]);
  });
});

test.describe("T5", () => {
  test("one accepted url submits once, keeps other parameters and the hash, and back and forward do not resubmit", async ({ page, mock }) => {
    mock.handle(answering(COMMENT));
    await page.clock.setFixedTime(COMMENT.now);
    await page.goto(`${mock.demo}/?ref=x&url=${encodeURIComponent(linkOf(COMMENT))}#top`);
    await expect(page.locator("[data-demo-image]")).toBeVisible({ timeout: 30_000 });
    expect(mock.requests).toHaveLength(COMMENT.exchanges.length);
    const length = await page.evaluate(() => history.length);
    const pull = trace("pull-comment");
    mock.handle(answering(pull));
    await page.getByRole("button", { name: "Pull request comment", exact: true }).click();
    await expect(page.locator("[data-demo-image]")).toBeVisible({ timeout: 30_000 });
    expect(mock.requests).toHaveLength(COMMENT.exchanges.length + pull.exchanges.length);
    await expect.poll(() => page.url()).toContain(`url=${encodeURIComponent(CHIPS[1].link)}`);
    expect(new URL(page.url()).searchParams.get("ref")).toBe("x");
    expect(new URL(page.url()).hash).toBe("#top");
    expect(await page.evaluate(() => history.length)).toBe(length);
    const sent = mock.requests.length;
    await awayAndBack(page);
    await page.goForward();
    await page.waitForURL(/\/about$/);
    await page.goBack();
    await expect(page.getByLabel("GitHub link")).toBeVisible();
    await page.waitForTimeout(500);
    expect(mock.requests).toHaveLength(sent);
  });

  test("a plain visit starts with an empty link field under the hero render", async ({ page, mock }) => {
    await open(page, mock);
    await expect(page.getByLabel("GitHub link")).toHaveValue("");
    await expect(page.locator("[data-hero]")).toBeVisible();
  });

  test("a query in the pasted link reaches neither the address, a request nor the worker, and the comment still renders", async ({ page, mock }) => {
    const marker = "SOSIE_TEST_MARKER";
    const pasted = new URL(linkOf(COMMENT));
    pasted.search = `?access_token=${marker}`;
    mock.handle(answering(COMMENT));
    await open(page, mock);
    await enter(page, pasted.href);
    expect(await png(page)).toBe(LOCK["issue-comment-390-light.png"]);
    expect(new URL(page.url()).searchParams.get("url")).toBe(linkOf(COMMENT));
    await expect(page.getByLabel("GitHub link")).toHaveValue(linkOf(COMMENT));
    const links = await page.evaluate(() => window.probe.links);
    mock.handle(answering(COMMENT));
    await page.reload({ waitUntil: "load" });
    await expect(page.locator("[data-demo-image]")).toBeVisible({ timeout: 30_000 });
    links.push(...(await page.evaluate(() => window.probe.links)));
    expect(links).toEqual([linkOf(COMMENT)]);
    expect([...requested, ...mock.requests.map((request) => request.url)].filter((url) => url.includes(marker))).toEqual([]);
  });

  test("reload restores the PNG, and only a new render fetches updated GitHub content", async ({ page, mock }) => {
    await page.setViewportSize({ width: 390, height: 810 });
    await open(page, mock);
    mock.handle(sequence([...COMMENT.exchanges, ...COMMENT.exchanges]));
    await enter(page, linkOf(COMMENT));
    const first = await png(page);
    const sent = mock.requests.length;

    await page.reload();
    expect(await png(page)).toBe(first);
    expect((await probe(page)).made).toBe(0);
    expect(mock.requests).toHaveLength(sent);

    await page.getByRole("radio", { name: "Dark" }).click();
    const dark = LOCK["issue-comment-390-dark.png"];
    await expect.poll(() => png(page), { timeout: 30_000 }).toBe(dark);
    expect(mock.requests).toHaveLength(sent);

    mock.handle(sequence(edited(COMMENT, 0, (body) => {
      body.body = "An updated comment";
      body.body_html = "<p>An updated comment</p>";
    })));
    await page.getByRole("button", { name: "Render", exact: true }).click();
    const updated = await png(page);
    expect(updated).not.toBe(dark);
    expect(mock.requests).toHaveLength(sent + COMMENT.exchanges.length);

    await page.emulateMedia({ colorScheme: "dark" });
    await page.reload();
    expect(await png(page)).toBe(updated);
    expect((await probe(page)).made).toBe(0);
    expect(mock.requests).toHaveLength(sent + COMMENT.exchanges.length);
  });

  test("a link outside the resolver grammar is refused before the address, a request or the worker sees it", async ({ page, mock }) => {
    const marker = "SOSIE_TEST_MARKER";
    const issue = linkOf(COMMENT).split("#")[0]!;
    const refused = [
      issue.replace("https://", `https://user:${marker}@`),
      `https://github.com/password_reset/${marker}`,
      `${issue}/${marker}`,
      `${issue}%2F${marker}`,
      `${issue}#access_token=${marker}`,
      `${issue}#issuecomment-7323763965&access_token=${marker}`,
      `${issue}#%61ccess_token%3D${marker}`,
      `${issue}#issuecomment-7323763965%26access_token%3D${marker}`,
    ];
    await open(page, mock);
    const address = page.url();
    for (const text of refused) {
      await enter(page, text);
      await expect(alert(page)).toHaveText(ERROR_COPY["url-unsupported"]!);
      expect(page.url(), text).toBe(address);
    }
    expect(await page.evaluate(() => window.probe.links)).toEqual([]);
    expect([...requested, ...mock.requests.map((request) => request.url)].filter((url) => url.includes(marker))).toEqual([]);
  });

  for (const query of [`?url=${encodeURIComponent(linkOf(COMMENT))}&url=${encodeURIComponent(linkOf(COMMENT))}`, "?url=not%20a%20link", "?url="]) {
    test(`${query.slice(0, 30)} submits nothing`, async ({ page, mock }) => {
      await page.goto(`${mock.demo}/${query}`, { waitUntil: "load" });
      await ready(page);
      await page.waitForTimeout(500);
      expect(mock.requests).toEqual([]);
      await expect(page.locator("[data-hero]")).toBeVisible();
    });
  }
});

test("the link field carries the progress line and the loaded amount until the reveal ends", async ({ page, mock }) => {
  test.setTimeout(60_000);
  const held = 4 * MiB;
  const module = mock.hold(ASSETS.wasm.url, { firstBytes: held });
  await open(page, mock);
  await module.reached;
  mock.handle(answering(COMMENT));
  await enter(page, linkOf(COMMENT));
  const field = page.getByLabel("GitHub link").locator("xpath=..");
  const line = field.getByRole("progressbar", { name: "Progress" });
  const amount = field.getByText(new RegExp(`^[\\d.]+ of ${(ASSETS.wasm.bytes / 1e6).toFixed(1)} MB$`));
  const percent = Math.round((70 * held) / ASSETS.wasm.bytes);
  await expect.poll(() => line.evaluate((bar: HTMLProgressElement) => bar.value)).toBeGreaterThanOrEqual(percent - 1);
  expect(await line.evaluate((bar: HTMLProgressElement) => bar.value)).toBeLessThanOrEqual(percent);
  await expect(amount).toBeVisible();
  await lagsAtMostOneStep(amount, held, ASSETS.wasm.bytes);
  await expect(line).toHaveAttribute("aria-valuetext", `Loading the renderer, ${await amount.innerText()}`);
  await expect(page.getByRole("status")).toHaveText("Loading the renderer");
  const [fieldBox, lineBox, amountBox, renderBox] = await Promise.all([field.boundingBox(), line.boundingBox(), amount.boundingBox(), page.getByRole("button", { name: "Render", exact: true }).boundingBox()]);
  if (!fieldBox || !lineBox || !amountBox || !renderBox) throw new Error("The link field, its line, the amount and Render must all have bounds");
  expect(lineBox).toEqual({ x: expect.closeTo(fieldBox.x, 1), y: expect.closeTo(fieldBox.y + fieldBox.height - 2, 1), width: expect.closeTo(fieldBox.width, 1), height: expect.closeTo(2, 0) });
  expect(amountBox.y).toBeGreaterThanOrEqual(fieldBox.y);
  expect(amountBox.y + amountBox.height).toBeLessThanOrEqual(fieldBox.y + fieldBox.height);
  expect(amountBox.x + amountBox.width).toBeLessThanOrEqual(renderBox.x);
  expect(amountBox.x + amountBox.width).toBeGreaterThan(renderBox.x - 16);
  await expect(page.locator("[data-demo-frame] [data-demo-banner]")).toHaveCount(0);
  module.release();
  await expect(page.locator('[data-reveal="done"] [data-demo-image]')).toBeVisible({ timeout: 30_000 });
  await expect(line).toHaveCount(0);
  await expect(field).not.toContainText(" MB");
  await expect(page.getByRole("button", { name: "Render", exact: true })).toBeEnabled();
});

test.describe("T6", () => {
  for (const width of [390, 1440]) {
    for (const theme of ["light", "dark"] as const) {
      test(`axe finds no serious violation in each state at ${width} px, ${theme}`, async ({ page, mock }) => {
        test.setTimeout(90_000);
        await page.setViewportSize({ width, height: 900 });
        await page.emulateMedia({ colorScheme: theme });
        const scan = async (state: string) => {
          const { violations } = await new AxeBuilder({ page }).include("main").analyze();
          expect(violations.filter((v) => v.impact === "serious" || v.impact === "critical").map((v) => `${state}: ${v.id}`)).toEqual([]);
        };
        const module = mock.hold(ASSETS.wasm.url, { firstBytes: 65_536 });
        await page.clock.setFixedTime(EMOJI.now);
        await page.goto(`${mock.demo}/`, { waitUntil: "load" });
        await module.reached;
        await scan("idle");
        mock.handle(answering(COMMENT));
        await enter(page, linkOf(COMMENT));
        await expect(page.locator("[data-demo-strip]")).toContainText(/ of [\d.]+ MB/);
        await scan("module");
        module.release();
        await expect(page.locator('[data-reveal="done"] [data-demo-image]')).toBeVisible({ timeout: 30_000 });
        await scan("image");
        mock.handle(sequence(edited(COMMENT, 0, (body) => (body.body_html = IMAGE_HTML))));
        await enter(page, linkOf(COMMENT));
        await expect(page.locator('[data-demo-banner="warnings"]')).toBeVisible({ timeout: 30_000 });
        await expect(page.locator('[data-reveal="done"]')).toBeVisible();
        await scan("warnings");
        mock.fail(EMOJI_PACK);
        mock.handle(answering(EMOJI));
        await enter(page, linkOf(EMOJI));
        await expect(page.locator('[data-demo-banner="fallback"]')).toContainText(fallbackCopy({ file: "NotoColorEmoji.ttf", reason: "pack-failed" }), { timeout: 30_000 });
        await scan("fallback");
        const pack = mock.hold(EMOJI_PACK, { firstBytes: 4096 });
        mock.handle(answering(EMOJI));
        await enter(page, linkOf(EMOJI));
        await pack.reached;
        await expect(page.locator('[data-reveal="loading"]')).toBeVisible();
        await scan("pack");
        pack.release();
        await expect(page.locator('[data-demo-banner="fallback"]')).toHaveCount(0, { timeout: 30_000 });
        await expect(page.locator("[data-demo-image]")).toBeVisible({ timeout: 30_000 });
        mock.handle(sequence([{ ...COMMENT.exchanges[0]!, status: 403, headers: { "X-RateLimit-Remaining": "0", "X-RateLimit-Reset": String(EMOJI.now / 1000 + 600) }, body: { text: "{}" } }]));
        await enter(page, linkOf(COMMENT));
        await expect(alert(page)).toContainText("The limit resets in 10 minutes.");
        await scan("rate limit");
        await enter(page, "not a link");
        await scan("error");
      });
    }
  }
});

test("T7: keyboard order, focus rings, Enter and arrow keys", async ({ page, mock, browserName }) => {
  await page.setViewportSize({ width: 390, height: 810 });
  await open(page, mock);
  await page.getByRole("button", { name: "Copy" }).focus();
  await page.keyboard.press(browserName === "webkit" ? "Alt+Tab" : "Tab");
  const seen: string[] = [];
  for (let i = 0; i < 13; i += 1) {
    const focused = await page.evaluate(() => {
      const el = document.activeElement as HTMLElement;
      const style = getComputedStyle(el instanceof HTMLInputElement ? el.parentElement! : el);
      const label = el instanceof HTMLInputElement ? el.labels?.[0]?.textContent : undefined;
      return { name: el.getAttribute("aria-label") ?? label ?? el.textContent?.trim() ?? "", ring: style.outlineStyle !== "none" && parseFloat(style.outlineWidth) > 0 };
    });
    expect(focused.ring, `focus ring on ${focused.name}`).toBe(true);
    seen.push(focused.name);
    if (focused.name === "Download PNG") break;
    await page.keyboard.press(browserName === "webkit" ? "Alt+Tab" : "Tab");
  }
  expect(seen).toEqual(["GitHub link", "Render", ...CHIPS.map((c) => c.label), "Resize the preview", "Image preview", "Resize the preview", "Dark", "Narrow", "Download PNG"]);
  await page.getByRole("radio", { name: "Light" }).focus();
  await page.keyboard.press("ArrowLeft");
  await expect(page.getByRole("radio", { name: "Dark" })).toBeFocused();
  mock.handle(answering(COMMENT));
  await page.getByLabel("GitHub link").fill(linkOf(COMMENT));
  await page.getByLabel("GitHub link").focus();
  await page.keyboard.press("Enter");
  await png(page);
});

test("a long review scrolls inside the frame while the download stays in place", async ({ page, mock }) => {
  const review = trace("review-6151527002");
  await page.setViewportSize({ width: 390, height: 810 });
  const module = mock.hold(ASSETS.wasm.url, { firstBytes: 65_536 });
  await open(page, mock, { now: review.now });
  await module.reached;

  const card = page.locator("[data-demo-ready]");
  const frame = page.locator("[data-demo-frame]");
  const size = async () => {
    const [outer, preview] = await Promise.all([card.boundingBox(), frame.boundingBox()]);
    if (!outer || !preview) throw new Error("The demo card and preview frame must both have bounds");
    return { card: outer.height, frame: preview.height };
  };
  const idle = await size();
  const stableSize = { card: expect.closeTo(idle.card, 2), frame: expect.closeTo(idle.frame, 2) };
  mock.handle(answering(review));
  await enter(page, linkOf(review));
  await expect(page.locator("[data-demo-strip]")).toContainText(/ of [\d.]+ MB/);
  expect(await size()).toEqual(stableSize);
  module.release();

  await expect(page.getByRole("link", { name: "Download PNG" })).toBeVisible();
  expect(await size()).toEqual(stableSize);
  const preview = page.getByRole("region", { name: "Image preview" });
  await preview.focus();
  await page.keyboard.press("End");
  await expect.poll(() => preview.evaluate((node) => node.scrollTop)).toBeGreaterThan(0);
  expect(await size()).toEqual(stableSize);

  const expand = page.getByRole("button", { name: "Open full size" });
  await expand.click();
  const full = page.getByRole("dialog", { name: "Full-size image" });
  await expect(full).toBeVisible();
  await fitsWidth(full);
  await page.keyboard.press("Escape");
  await expect(full).toBeHidden();
  await expect(expand).toBeFocused();
});

test("the full-size image of a wide review fits the dialog width at 1280 px", async ({ page, mock }) => {
  const review = trace("review-6151527002");
  await page.setViewportSize({ width: 1280, height: 900 });
  await open(page, mock, { now: review.now, width: 1011 });
  mock.handle(answering(review));
  await enter(page, linkOf(review));
  await expect(page.locator("[data-demo-image]")).toBeVisible({ timeout: 30_000 });
  await page.getByRole("button", { name: "Open full size" }).click();
  const full = page.getByRole("dialog", { name: "Full-size image" });
  await expect(full).toBeVisible();
  await fitsWidth(full);
});

test("T8: the status region reads each stage once with the module held until Enter", async ({ page, mock }) => {
  test.setTimeout(60_000);
  const module = mock.hold(ASSETS.wasm.url, { firstBytes: 65_536 });
  await open(page, mock);
  await module.reached;
  mock.handle(answering(COMMENT));
  await enter(page, linkOf(COMMENT));
  await expect.poll(async () => (await probe(page)).status.at(-1)).toBe("Loading the renderer");
  module.release();
  await png(page);
  expect((await probe(page)).status).toEqual(["Loading the renderer", "Fetching from GitHub", "Drawing", "Image ready"]);
});

test.describe("T9", () => {
  type Answer = { wrote: number; closed: boolean };

  async function oversized(page: Page, mock: Mock): Promise<Answer> {
    const answer: Answer = { wrote: 0, closed: false };
    mock.handle((_request, response) => {
      response.on("close", () => (answer.closed = true));
      const write = response.write.bind(response) as (chunk: Buffer, ...rest: unknown[]) => boolean;
      response.write = ((chunk: Buffer, ...rest: unknown[]) => {
        answer.wrote += chunk.length;
        return write(chunk, ...rest);
      }) as typeof response.write;
      stream(response, 256 * MiB, 10e6);
    });
    await enter(page, linkOf(COMMENT));
    await expect.poll(() => answer.wrote, { timeout: 10_000 }).toBeGreaterThan(0);
    return answer;
  }

  async function recovers(page: Page, mock: Mock): Promise<void> {
    mock.handle(answering(COMMENT));
    await enter(page, linkOf(COMMENT));
    expect(await png(page)).toBe(LOCK["issue-comment-390-light.png"]);
    expect(mock.mismatches).toEqual([]);
  }

  test("case a: a new submit supersedes the oversized answer", async ({ page, mock }) => {
    test.setTimeout(60_000);
    await open(page, mock);
    const answer = await oversized(page, mock);
    await page.waitForTimeout(3_000);
    expect(answer.closed, "the answer is still streaming when the new submit starts").toBe(false);
    await recovers(page, mock);
    await expect.poll(() => answer.closed).toBe(true);
  });

  test("case b: the driver ends the oversized answer at its bound", async ({ page, mock }) => {
    test.setTimeout(60_000);
    await open(page, mock);
    const answer = await oversized(page, mock);
    await expect(alert(page)).toHaveText(new RegExp(`(${ERROR_COPY["fetch-timeout"]}|${ERROR_COPY["response-too-large"]})\\s*$`), { timeout: 20_000 });
    await expect.poll(() => answer.closed).toBe(true);
    expect(answer.wrote).toBeLessThanOrEqual(16 * MiB + 16_384);
    await recovers(page, mock);
  });
});

test.describe("T12", () => {
  const hold = (page: Page, on: boolean) => page.evaluate((on) => (window.probe.gate.holding = on), on);
  const releaseAll = (page: Page) => page.evaluate(() => window.probe.gate.held.splice(0).forEach((go) => go()));
  const releaseLast = (page: Page) => page.evaluate(() => window.probe.gate.held.pop()?.());

  test("a held decode of a superseded submit publishes nothing and revokes its URL", async ({ page, mock }) => {
    test.setTimeout(60_000);
    await open(page, mock);
    await hold(page, true);
    mock.handle(sequence([...COMMENT.exchanges, ...trace("pull-comment").exchanges]));
    await enter(page, linkOf(COMMENT));
    await expect.poll(async () => (await probe(page)).held).toBe(1);
    await page.getByRole("button", { name: "Pull request comment", exact: true }).click();
    await expect.poll(async () => (await probe(page)).held).toBe(2);
    await page.evaluate(() => window.probe.gate.held.shift()?.());
    await page.waitForTimeout(300);
    await expect(page.locator("[data-demo-image]")).toHaveCount(0);
    expect(await page.evaluate(() => performance.getEntriesByName("sosie-image").length)).toBe(0);
    expect((await probe(page)).live).toHaveLength(1);
    await hold(page, false);
    await releaseAll(page);
    expect(await png(page)).toBe(LOCK["pull-comment-390-light.png"]);
    expect((await probe(page)).live).toHaveLength(1);
  });

  test("a held first redraw changes nothing after a second redraw shows", async ({ page, mock }) => {
    test.setTimeout(60_000);
    await open(page, mock);
    mock.handle(answering(COMMENT));
    await enter(page, linkOf(COMMENT));
    await png(page);
    await hold(page, true);
    await page.getByRole("radio", { name: "Dark" }).click();
    await expect.poll(async () => (await probe(page)).held).toBe(1);
    await page.getByRole("radio", { name: "Light" }).click();
    await expect.poll(async () => (await probe(page)).held).toBe(2);
    expect((await probe(page)).live.length).toBeLessThanOrEqual(2);
    await releaseLast(page);
    await hold(page, false);
    await releaseAll(page);
    await page.waitForTimeout(300);
    expect(await png(page)).toBe(LOCK["issue-comment-390-light.png"]);
    expect((await probe(page)).live).toHaveLength(1);
  });

  test("a held decode across a route change leaves no trace", async ({ page, mock }) => {
    await open(page, mock);
    await hold(page, true);
    mock.handle(answering(COMMENT));
    await enter(page, linkOf(COMMENT));
    await expect.poll(async () => (await probe(page)).held).toBe(1);
    await awayAndBack(page);
    const marks = await page.evaluate(() => performance.getEntriesByName("sosie-image").length);
    const status = (await probe(page)).status.length;
    const url = page.url();
    await releaseAll(page);
    await page.waitForTimeout(300);
    expect(await page.evaluate(() => performance.getEntriesByName("sosie-image").length)).toBe(marks);
    expect((await probe(page)).status).toHaveLength(status);
    expect(page.url()).toBe(url);
    expect((await probe(page)).live).toHaveLength(0);
  });

  test("a refused submission during a running job stays", async ({ page, mock }) => {
    await open(page, mock);
    const strict = answering(COMMENT);
    mock.handle((request, response, mismatch) => setTimeout(() => strict(request, response, mismatch), 1_000));
    await enter(page, linkOf(COMMENT));
    await enter(page, "not a link");
    await page.waitForTimeout(2_500);
    await expect(alert(page)).toHaveText(ERROR_COPY["url-unsupported"]!);
    await expect(page.locator("[data-demo-image]")).toHaveCount(0);
    expect((await probe(page)).live.length).toBeLessThanOrEqual(1);
  });
});

test("T13: a route change during resolve terminates the worker once, and a full block outlives the route", async ({ page, mock }) => {
  await open(page, mock);
  const strict = answering(COMMENT);
  mock.handle((request, response, mismatch) => setTimeout(() => strict(request, response, mismatch), 2_000));
  await enter(page, linkOf(COMMENT));
  await expect.poll(() => mock.requests.length).toBe(1);
  const before = (await probe(page)).terminated;
  await page.getByRole("link", { name: "About" }).click();
  await expect.poll(async () => (await probe(page)).terminated).toBe(before + 1);
  await page.goBack();
  await expect(page.getByLabel("GitHub link")).toBeVisible();
  mock.handle(sequence([{ ...COMMENT.exchanges[0]!, status: 403, headers: { "X-RateLimit-Remaining": "0", "X-RateLimit-Reset": String(COMMENT.now / 1000 + 600) }, body: { text: "{}" } }]));
  await enter(page, linkOf(COMMENT));
  await expect(alert(page)).toContainText("The limit resets in 10 minutes.");
  await awayAndBack(page);
  const made = (await probe(page)).made;
  const sent = mock.requests.length;
  await enter(page, linkOf(COMMENT));
  await expect(alert(page)).toContainText("The limit resets in 10 minutes.");
  expect((await probe(page)).made).toBe(made);
  expect(mock.requests).toHaveLength(sent);
});

test.describe("T16", () => {
  test("the warm-up waits for the load event, then starts one worker", async ({ page, mock }) => {
    let release!: () => void;
    const gate = new Promise<void>((resolve) => (release = resolve));
    let held = 0;
    await page.route(/\/renders\/hero-[^/]*\.webp$/, async (route) => {
      held += 1;
      await gate;
      await route.continue();
    });
    await page.clock.setFixedTime(COMMENT.now);
    await page.goto(`${mock.demo}/`, { waitUntil: "commit" });
    await expect(page.locator("[data-demo-ready]")).toBeVisible();
    await expect.poll(() => held).toBeGreaterThan(0);
    await page.waitForTimeout(500);
    expect(await page.evaluate(() => document.readyState)).not.toBe("complete");
    expect((await probe(page)).made).toBe(0);
    expect(mock.demoHits.filter((path) => path === ASSETS.worker || path === ASSETS.wasm.url)).toEqual([]);
    release();
    await page.waitForFunction(() => document.readyState === "complete");
    await warmed(mock);
    expect((await probe(page)).made).toBe(1);
    expect(mock.demoHits.filter((path) => path === ASSETS.worker)).toHaveLength(1);
  });

  test("the page warms one worker and the module after load, without GitHub", async ({ page, mock }) => {
    await open(page, mock);
    await warmed(mock);
    expect((await probe(page)).made).toBe(1);
    expect(mock.demoHits.filter((path) => path === ASSETS.worker)).toHaveLength(1);
    expect(mock.requests).toEqual([]);
    mock.handle(answering(COMMENT));
    await enter(page, linkOf(COMMENT));
    await png(page);
    expect((await probe(page)).made).toBe(1);
    expect(mock.demoHits.filter((path) => path === ASSETS.wasm.url)).toHaveLength(1);
  });

  test("a warm worker whose script fails is replaced at the submit", async ({ page, mock }) => {
    mock.fail(ASSETS.worker);
    await open(page, mock);
    await expect.poll(() => mock.demoHits.filter((path) => path === ASSETS.worker).length).toBe(1);
    mock.handle(answering(COMMENT));
    await enter(page, linkOf(COMMENT));
    expect(await png(page)).toBe(LOCK["issue-comment-390-light.png"]);
    expect((await probe(page)).made).toBe(2);
  });
});

test("without JavaScript the form cannot submit the link to the host", async ({ browser, mock }) => {
  const context = await browser.newContext({ javaScriptEnabled: false });
  const page = await context.newPage();
  await page.goto(`${mock.demo}/`);
  await expect(page.getByRole("button", { name: "Render", exact: true })).toBeDisabled();
  const navigations: string[] = [];
  page.on("request", (request) => {
    if (request.isNavigationRequest()) navigations.push(request.method());
  });
  await page.getByLabel("GitHub link").fill(linkOf(COMMENT));
  await page.getByLabel("GitHub link").press("Enter");
  await page.waitForTimeout(300);
  expect(navigations).toEqual([]);
  await context.close();
});

test("the toolbar follows the viewport before a render and the shown image after it", async ({ page, mock }) => {
  await page.setViewportSize({ width: 800, height: 900 });
  await page.clock.setFixedTime(COMMENT.now);
  await page.goto(`${mock.demo}/`, { waitUntil: "load" });
  await expect(page.getByRole("radio", { name: "Narrow" })).toHaveAttribute("data-state", "on");
  await page.setViewportSize({ width: 1000, height: 900 });
  await expect(page.getByRole("radio", { name: "Wide" })).toHaveAttribute("data-state", "on");
  await expect(page.getByRole("link", { name: "Download PNG" })).toHaveAttribute("href", /-1011-/);
  await page.getByRole("radio", { name: "Light" }).click();
  await page.getByRole("radio", { name: "Narrow" }).click();
  mock.handle(answering(COMMENT));
  await enter(page, linkOf(COMMENT));
  expect(await png(page)).toBe(LOCK["issue-comment-390-light.png"]);
  await page.getByRole("switch", { name: "Dark theme" }).click();
  await expect(page.getByRole("radio", { name: "Dark" })).toHaveAttribute("data-state", "on");
  await expect.poll(() => png(page), { timeout: 30_000 }).toBe(LOCK["issue-comment-390-dark.png"]);
});

test.describe("page theme", () => {
  const header = (page: Page) => page.getByRole("switch", { name: "Dark theme" });
  const shownImage = (page: Page) => page.locator("[data-demo-image]");
  const shown = (page: Page) => page.evaluate(() => (window as unknown as { themesShown: string[] }).themesShown);

  test.beforeEach(async ({ page }) => {
    await page.addInitScript(() => {
      const themesShown: string[] = [];
      Object.assign(window, { themesShown });
      if (sessionStorage.getItem("hold-decode")) window.probe.gate.holding = true;
      new MutationObserver(() => {
        const image = document.querySelector<HTMLImageElement>("[data-demo-image]");
        if (!image) return;
        const value = `${document.documentElement.style.colorScheme} page, ${image.alt.includes("dark theme") ? "dark" : "light"} comment`;
        if (themesShown.at(-1) !== value) themesShown.push(value);
      }).observe(document, { subtree: true, childList: true, attributes: true });
    });
    await page.setViewportSize({ width: 390, height: 810 });
    await page.emulateMedia({ colorScheme: "light" });
    await page.clock.setFixedTime(COMMENT.now);
  });

  async function release(page: Page): Promise<void> {
    await page.evaluate(() => {
      window.probe.gate.holding = false;
      window.probe.gate.held.splice(0).forEach((go) => go());
    });
  }

  test("the render follows the page color scheme, live and after a reload, without a GitHub request", async ({ page, mock }) => {
    await page.goto(`${mock.demo}/`, { waitUntil: "load" });
    mock.handle(answering(COMMENT));
    await enter(page, linkOf(COMMENT));
    expect(await png(page)).toBe(LOCK["issue-comment-390-light.png"]);
    const sent = mock.requests.length;
    await page.emulateMedia({ colorScheme: "dark" });
    await expect(page.getByRole("radio", { name: "Dark" })).toHaveAttribute("data-state", "on");
    await expect.poll(() => png(page), { timeout: 30_000 }).toBe(LOCK["issue-comment-390-dark.png"]);
    await page.getByRole("radio", { name: "Light" }).click();
    await expect.poll(() => png(page), { timeout: 30_000 }).toBe(LOCK["issue-comment-390-light.png"]);
    await page.getByRole("radio", { name: "Dark" }).click();
    await expect.poll(() => png(page), { timeout: 30_000 }).toBe(LOCK["issue-comment-390-dark.png"]);
    const address = page.url();
    await page.goto("about:blank");
    await page.emulateMedia({ colorScheme: "light" });
    await page.goto(address, { waitUntil: "load" });
    await expect(page.getByRole("radio", { name: "Light" })).toHaveAttribute("data-state", "on");
    await expect.poll(() => png(page), { timeout: 30_000 }).toBe(LOCK["issue-comment-390-light.png"]);
    expect(await shown(page)).toEqual(["light page, light comment"]);
    expect(mock.requests).toHaveLength(sent);
  });

  test("a page switch while GitHub answers shows only the comment in the new theme", async ({ page, mock }) => {
    await page.goto(`${mock.demo}/`, { waitUntil: "load" });
    let answer!: () => void;
    const held = new Promise<void>((resolve) => (answer = resolve));
    const respond = answering(COMMENT);
    mock.handle((...args) => void held.then(() => respond(...args)));
    await enter(page, linkOf(COMMENT));
    await expect.poll(() => mock.requests.length).toBe(1);
    await header(page).click();
    answer();
    await expect(shownImage(page)).toHaveAttribute("alt", /dark theme/, { timeout: 30_000 });
    expect(await shown(page)).toEqual(["dark page, dark comment"]);
    expect(mock.requests).toHaveLength(COMMENT.exchanges.length);
  });

  test("a page switch reversed during the redraw keeps the light comment", async ({ page, mock }) => {
    await page.goto(`${mock.demo}/`, { waitUntil: "load" });
    mock.handle(answering(COMMENT));
    await enter(page, linkOf(COMMENT));
    await expect(shownImage(page)).toHaveAttribute("alt", /light theme/, { timeout: 30_000 });
    await page.evaluate(() => (window.probe.gate.holding = true));
    await header(page).click();
    await expect.poll(async () => (await probe(page)).held).toBe(1);
    await header(page).click();
    await release(page);
    await page.waitForTimeout(500);
    await expect(shownImage(page)).toHaveAttribute("alt", /light theme/);
    expect(await shown(page)).not.toContain("light page, dark comment");
  });

  test("a page switch while the cached comment decodes shows only the comment in the new theme", async ({ page, mock }) => {
    await page.goto(`${mock.demo}/`, { waitUntil: "load" });
    mock.handle(answering(COMMENT));
    await enter(page, linkOf(COMMENT));
    await expect(shownImage(page)).toHaveAttribute("alt", /light theme/, { timeout: 30_000 });
    const sent = mock.requests.length;
    await page.evaluate(() => sessionStorage.setItem("hold-decode", "yes"));
    await page.reload({ waitUntil: "load" });
    await expect.poll(async () => (await probe(page)).held).toBe(1);
    await header(page).click();
    await release(page);
    await expect(shownImage(page)).toHaveAttribute("alt", /dark theme/, { timeout: 30_000 });
    expect(await shown(page)).toEqual(["dark page, dark comment"]);
    expect(mock.requests).toHaveLength(sent);
  });

  test("a page switch while the comment waits for its cache write shows only the comment in the new theme", async ({ page, mock }) => {
    await page.addInitScript(() => {
      const writes = { count: 0 };
      Object.assign(window, { cacheWrites: writes });
      const transaction = IDBDatabase.prototype.transaction;
      IDBDatabase.prototype.transaction = function (...args) {
        if (args[0] === "images" && args[1] === "readwrite") writes.count += 1;
        return transaction.apply(this, args);
      };
    });
    await page.goto(`${mock.demo}/`, { waitUntil: "load" });
    const holder = await page.context().newPage();
    await holder.clock.setFixedTime(COMMENT.now);
    await holder.goto(`${mock.demo}/`, { waitUntil: "load" });
    mock.handle(answering(COMMENT));
    await enter(holder, linkOf(COMMENT));
    await expect(shownImage(holder)).toHaveAttribute("alt", /light theme/, { timeout: 30_000 });
    await holder.evaluate((key) => new Promise<void>((resolve, reject) => {
      const request = indexedDB.open("sosie-demo", 1);
      request.onerror = () => reject(request.error);
      request.onsuccess = () => {
        const db = request.result;
        const transaction = db.transaction("images", "readwrite");
        transaction.oncomplete = () => db.close();
        const store = transaction.objectStore("images");
        let holding = true;
        const hold = () => {
          store.get(key).onsuccess = () => {
            resolve();
            if (holding) hold();
          };
        };
        Object.assign(window, { releaseCache: () => (holding = false) });
        hold();
      };
    }), linkOf(COMMENT));
    await page.bringToFront();
    const sent = mock.requests.length;
    mock.handle(answering(COMMENT));
    await enter(page, linkOf(COMMENT));
    await expect.poll(() => page.evaluate(() => (window as unknown as { cacheWrites: { count: number } }).cacheWrites.count)).toBe(1);
    await page.emulateMedia({ colorScheme: "dark" });
    await expect(page.locator("html")).toHaveCSS("color-scheme", "dark");
    await holder.evaluate(() => (window as unknown as { releaseCache: () => void }).releaseCache());
    await expect(shownImage(page)).toHaveAttribute("alt", /dark theme/, { timeout: 30_000 });
    expect(await shown(page)).toEqual(["dark page, dark comment"]);
    expect(mock.requests.length - sent).toBe(COMMENT.exchanges.length);
  });
});

test("the controls share one row at 390 px and the action labels expand with room", async ({ page, mock }) => {
  await page.setViewportSize({ width: 390, height: 810 });
  await open(page, mock);
  mock.handle(answering(COMMENT));
  await enter(page, linkOf(COMMENT));
  const image = page.getByRole("img", { name: "Comment drawn by sosie in GitHub's light theme", exact: true });
  const download = page.getByRole("link", { name: "Download PNG" });
  const full = page.getByRole("button", { name: "Open full size" });
  await expect(image).toBeVisible({ timeout: 30_000 });
  await expect(full).toBeVisible();
  await expect(full).toHaveText("", { useInnerText: true });
  await expect(download).toHaveText("PNG", { useInnerText: true });
  await download.scrollIntoViewIfNeeded();
  await expect(download).toBeInViewport({ ratio: 0.99 });
  const [imageBox, themeBox, widthBox, fullBox, downloadBox] = await Promise.all([
    image.boundingBox(),
    page.getByRole("group", { name: "Render theme" }).boundingBox(),
    page.getByRole("group", { name: "Render width" }).boundingBox(),
    full.boundingBox(),
    download.boundingBox(),
  ]);
  if (!imageBox || !themeBox || !widthBox || !fullBox || !downloadBox) throw new Error("The image and all render controls must be visible");
  expect(await page.getByRole("group", { name: "Render theme" }).evaluate((group: HTMLElement) => [group.offsetWidth, group.offsetHeight])).toEqual([92, 32]);
  const controls = [themeBox, widthBox, fullBox, downloadBox];
  expect(Math.min(...controls.map((box) => box.y))).toBeGreaterThanOrEqual(imageBox.y + imageBox.height);
  expect(Math.max(...controls.map((box) => box.y))).toBeLessThan(Math.min(...controls.map((box) => box.y + box.height)));
  expect(themeBox.x + themeBox.width).toBeLessThanOrEqual(widthBox.x);
  expect(widthBox.x + widthBox.width).toBeLessThanOrEqual(fullBox.x);
  expect(fullBox.x + fullBox.width).toBeLessThanOrEqual(downloadBox.x);
  await page.setViewportSize({ width: 1280, height: 810 });
  await expect(full).toHaveText("Open full size", { useInnerText: true });
  await expect(download).toHaveText("Download PNG", { useInnerText: true });
});

test("the handles resize the preview, and a reload draws the stored height in its first frame", async ({ page, mock }) => {
  await open(page, mock);
  const frame = page.locator("[data-demo-frame]");
  const height = async () => Math.round((await frame.boundingBox())!.height);
  const stored = () => page.evaluate(() => localStorage.getItem("sosie-bench"));
  const [top, bottom] = await page.getByRole("separator", { name: "Resize the preview" }).all();
  const start = await height();
  await bottom.click();
  expect(await stored()).toBeNull();
  await bottom.scrollIntoViewIfNeeded();
  const box = (await bottom.boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2 + 80, { steps: 4 });
  await page.mouse.up();
  expect(await height()).toBe(start + 80);
  await top.focus();
  await page.keyboard.press("ArrowUp");
  expect(await height()).toBe(start + 96);
  await expect(top).toHaveAttribute("aria-valuenow", String(start + 96));
  await expect(bottom).toHaveAttribute("aria-valuenow", String(start + 96));
  await page.addInitScript(() => {
    const sample = () => {
      const frame = document.querySelector("[data-demo-frame]");
      if (frame && getComputedStyle(frame).borderTopLeftRadius === "15px") document.documentElement.dataset.firstFrame = String(Math.round(frame.getBoundingClientRect().height));
      else requestAnimationFrame(sample);
    };
    requestAnimationFrame(sample);
  });
  await page.reload();
  await expect(page.locator("html")).toHaveAttribute("data-first-frame", String(start + 96));
  await expect(top).toHaveAttribute("aria-valuenow", String(start + 96));
  await top.focus();
  await page.keyboard.press("Enter");
  expect(await height()).toBe(start);
  expect(await stored()).toBeNull();
  await page.keyboard.press("ArrowUp");
  expect(await height()).toBe(start + 16);
  await bottom.scrollIntoViewIfNeeded();
  const handle = (await bottom.boundingBox())!;
  const [x, y] = [handle.x + handle.width / 2, handle.y + handle.height / 2];
  await page.mouse.click(x, y);
  await page.mouse.down({ clickCount: 2 });
  await page.mouse.move(x, y + 40, { steps: 4 });
  await page.mouse.up({ clickCount: 2 });
  expect(await height()).toBe(start + 56);
  await page.mouse.dblclick(x, y + 40);
  expect(await height()).toBe(start);
  expect(await stored()).toBeNull();
  const reset = (await bottom.boundingBox())!;
  const below = reset.y + reset.height / 2;
  await page.mouse.click(x, below);
  await expect(bottom).toBeFocused();
  await expect(bottom).toHaveCSS("outline-style", "none");
  await page.keyboard.press("ArrowDown");
  expect(await height()).toBe(start + 16);
  await expect(bottom).toHaveCSS("outline-style", "solid");
  await page.mouse.move(x, below + 16);
  await page.mouse.down();
  await page.mouse.move(x, below + 18);
  await page.mouse.up();
  await page.mouse.down({ clickCount: 2 });
  await page.mouse.up({ clickCount: 2 });
  expect(await height()).toBe(start);
  await page.waitForTimeout(600);
  await page.mouse.move(x, below);
  await page.mouse.down();
  await page.mouse.move(x, below + 40, { steps: 4 });
  await page.keyboard.press("Enter");
  await page.mouse.up();
  expect(await height()).toBe(start);
  expect(await stored()).toBeNull();
});

async function joints(page: Page): Promise<Buffer[]> {
  const section = page.locator('section[aria-label="Example render"]');
  await section.evaluate((node) => scrollTo(0, scrollY + node.getBoundingClientRect().top - 20));
  const centers = await section.locator("circle").evaluateAll((circles) =>
    circles.map((circle) => circle.getBoundingClientRect()).map((box) => ({ x: Math.round(box.x + box.width / 2), y: Math.round(box.y + box.height / 2) })),
  );
  const left = Math.min(...centers.map(({ x }) => x)) - 2;
  const top = Math.min(...centers.map(({ y }) => y)) - 14;
  const right = Math.max(...centers.map(({ x }) => x)) + 2;
  const bottom = Math.max(...centers.map(({ y }) => y)) + 14;
  const ratio = await page.evaluate(() => devicePixelRatio);
  const shot = await page.screenshot({ clip: { x: left, y: top, width: right - left, height: bottom - top }, scale: "device" });
  return Promise.all(
    centers.map(({ x, y }) => sharp(shot).extract({ left: (x - 2 - left) * ratio, top: (y - 14 - top) * ratio, width: 4 * ratio, height: 28 * ratio }).greyscale().raw().toBuffer()),
  );
}

function drift(before: Buffer[], after: Buffer[]): number {
  return Math.max(
    ...before.map((pixels, joint) => {
      const contrast = Math.max(...pixels) - Math.min(...pixels);
      return Math.max(...pixels.map((value, index) => Math.abs(value - after[joint][index]))) / contrast;
    }),
  );
}

for (const width of [390, 1280]) {
  test(`the side lines meet every rule circle the same way during and after a bottom handle drag and a top handle step at ${width} px`, async ({ page, mock }) => {
    await page.setViewportSize({ width, height: 900 });
    await open(page, mock);
    const [top, bottom] = await page.getByRole("separator", { name: "Resize the preview" }).all();
    const start = await joints(page);
    expect(start).toHaveLength(8);
    const box = (await bottom.boundingBox())!;
    const [x, y] = [box.x + box.width / 2, box.y + box.height / 2];
    await page.mouse.move(x, y);
    await page.mouse.down();
    await page.mouse.move(x, y - 37, { steps: 4 });
    await expect.poll(async () => drift(start, await joints(page)), { message: `joints during a drag at ${width} px` }).toBeLessThan(0.15);
    await page.mouse.move(x, y + 23, { steps: 6 });
    await page.mouse.up();
    await expect.poll(async () => drift(start, await joints(page)), { message: `joints after a drag at ${width} px` }).toBeLessThan(0.15);
    await top.focus();
    await page.keyboard.press("ArrowUp");
    await expect.poll(async () => drift(start, await joints(page)), { message: `joints after a top handle step at ${width} px` }).toBeLessThan(0.15);
  });
}

test("the hero image keeps its width and proportions while the preview height changes, and the preview scrolls", async ({ page, mock }) => {
  for (const width of [390, 1280]) {
    await page.setViewportSize({ width, height: 900 });
    await open(page, mock, { width: width === 390 ? 390 : 1011 });
    const image = page.locator("img[data-hero]");
    const preview = page.getByRole("region", { name: "Image preview" });
    const shape = () =>
      image.evaluate((img: HTMLImageElement) => {
        const box = img.getBoundingClientRect();
        const room = img.closest('[role="region"]')!;
        const style = getComputedStyle(room);
        return { width: box.width, ratio: box.height / box.width, natural: img.naturalHeight / img.naturalWidth, top: box.top - room.getBoundingClientRect().top, space: room.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight) };
      });
    await expect.poll(async () => {
      const { ratio, natural } = await shape();
      return natural > 0 && Math.abs(ratio - natural) < 0.01;
    }).toBe(true);
    const start = await shape();
    expect(start.width).toBe(Math.min(Number(await image.getAttribute("width")), start.space));
    const handle = page.getByRole("separator", { name: "Resize the preview" }).last();
    await handle.focus();
    for (let step = 0; step < 4; step += 1) await page.keyboard.press("Shift+ArrowUp");
    const short = await shape();
    expect(short.width, `width at ${width} px`).toBe(start.width);
    expect(short.ratio, `proportions at ${width} px`).toBeCloseTo(short.natural, 2);
    expect(short.top, `top edge at ${width} px`).toBe(start.top);
    expect(await preview.evaluate((node) => node.scrollHeight > node.clientHeight)).toBe(true);
    await page.keyboard.press("Enter");
  }
});

test.describe("reveal", () => {
  const LINE = trace("review-comment-file");
  const frames = (page: Page) => page.evaluate(() => window.reveal);
  const phases = (list: Frame[]) => list.map((frame) => frame.phase).filter((phase, index, all) => phase !== all[index - 1]);
  const width = (page: Page, selector: string) => page.locator(selector).evaluate((node) => node.getBoundingClientRect().width);

  test.beforeEach(async ({ page }) => {
    await page.addInitScript(() => {
      window.reveal = [];
      window.midway = {};
      const at = (node: Element, property: "height" | "opacity", ms: number) => {
        const change = node.getAnimations().find((animation) => animation instanceof CSSTransition && animation.transitionProperty === property);
        if (!change) return null;
        const now = change.currentTime;
        change.currentTime = ms;
        const value = parseFloat(getComputedStyle(node)[property]);
        change.currentTime = now ?? 0;
        return value;
      };
      new MutationObserver(() => {
        const field = document.querySelector("[data-reveal]");
        const phase = field?.getAttribute("data-reveal");
        const img = field?.querySelector("img");
        if (field && phase === "sizing" && window.midway.height === undefined) window.midway.height = at(field, "height", 250);
        if (img && phase === "revealed" && window.midway.opacity === undefined) window.midway.opacity = at(img, "opacity", 60);
      }).observe(document, { subtree: true, attributes: true, attributeFilter: ["data-reveal"] });
      const sample = () => {
        const field = document.querySelector("[data-reveal]");
        const region = field?.parentElement;
        if (field && region) {
          const phase = field.getAttribute("data-reveal") ?? "";
          const box = field.getBoundingClientRect();
          const img = field.querySelector("img");
          const shown = img?.getBoundingClientRect();
          const style = getComputedStyle(region);
          const room = region.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight);
          const button = document.querySelector<HTMLButtonElement>('button[aria-label="Open full size"]');
          const progress = document.querySelector("[data-demo-strip] progress");
          const fading = phase === "sizing" || phase === "revealed";
          let focusable = false;
          if (button && fading) {
            button.focus();
            focusable = document.activeElement === button;
            button.blur();
          }
          const loaded = img?.complete && img.naturalWidth > 0 && shown && shown.height > 0;
          window.reveal.push({
            phase,
            width: box.width,
            height: box.height,
            stretch: loaded ? Math.abs(shown.width / shown.height / (img.naturalWidth / img.naturalHeight) - 1) : 0,
            overflow: !!shown && shown.width > room + 0.5,
            focusable,
            exposed: !!progress && fading && !progress.closest('[aria-hidden="true"]'),
            top: shown?.top ?? -1,
            warned: !!document.querySelector('[data-demo-banner="warnings"]'),
            radius: parseFloat(getComputedStyle(field.querySelector(".placeholder") ?? field).borderTopLeftRadius),
          });
        }
        requestAnimationFrame(sample);
      };
      requestAnimationFrame(sample);
    });
  });

  async function hold(page: Page, mock: Mock, link = linkOf(LINE)): Promise<number> {
    await page.evaluate(() => (window.probe.gate.holding = true));
    mock.handle(answering(LINE));
    await enter(page, link);
    await expect.poll(async () => (await probe(page)).held).toBe(1);
    await expect(page.locator('[data-reveal="loading"]')).toBeVisible();
    return width(page, "[data-reveal]");
  }

  async function release(page: Page): Promise<Frame[]> {
    await page.evaluate(() => {
      window.probe.gate.holding = false;
      window.probe.gate.held.splice(0).forEach((go) => go());
    });
    await expect(page.locator('[data-reveal="done"] [data-demo-image]')).toBeVisible();
    await expect.poll(async () => (await frames(page)).at(-1)?.phase).toBe("done");
    return frames(page);
  }

  test("the dot field holds the final width, then eases to the image height and fades the image in", async ({ page, mock }) => {
    await open(page, mock, { now: LINE.now, width: 1011 });
    expect(await hold(page, mock)).toBe(587);
    await expect(page.locator("[data-demo-strip]")).toContainText("Drawing");
    const list = await release(page);
    expect(phases(list)).toEqual(["loading", "sizing", "revealed", "done"]);
    expect([...new Set(list.map((frame) => frame.width))]).toEqual([587]);
    expect([...new Set(list.filter((frame) => frame.phase !== "done").map((frame) => frame.radius))], "the dot field corner radius in CSS px").toEqual([6]);
    const [start, end] = [list[0]!.height, list.at(-1)!.height];
    const midway = await page.evaluate(() => window.midway);
    expect(midway.height, "the field height 250 ms into the ease").toBeGreaterThan(end + 1);
    expect(midway.height, "the field height 250 ms into the ease").toBeLessThan(start - 1);
    expect(midway.opacity, "the image opacity 60 ms into the fade").toBeGreaterThan(0.05);
    expect(midway.opacity, "the image opacity 60 ms into the fade").toBeLessThan(0.95);
    expect(list.filter((frame) => frame.focusable || frame.exposed), "frames before the end of the fade with a focusable action or an exposed progress bar").toEqual([]);
    expect(await width(page, "[data-demo-image]")).toBe(587);
    await expect(page.locator("[data-reveal] canvas")).toHaveCount(0);
    await expect(page.locator("[data-demo-strip]")).toHaveCount(0);
  });

  test("reduced motion shows the image without the sizing and reveal phases", async ({ page, mock }) => {
    await page.emulateMedia({ reducedMotion: "reduce" });
    await open(page, mock, { now: LINE.now, width: 1011 });
    await hold(page, mock);
    expect(phases(await release(page))).toEqual(["loading", "done"]);
  });

  test("an encoded review link and a cached Narrow render reserve the final image width", async ({ page, mock }) => {
    await open(page, mock, { now: LINE.now, width: 1011 });
    const encoded = await hold(page, mock, linkOf(LINE).replace("#discussion", "#%64iscussion"));
    await release(page);
    expect(encoded).toBe(await width(page, "[data-demo-image]"));
    await page.getByRole("radio", { name: "Narrow" }).click();
    await expect(page.locator("[data-demo-image]")).toHaveJSProperty("naturalWidth", 636);
    await page.addInitScript(() => (window.probe.gate.holding = true));
    await page.reload();
    await expect.poll(async () => (await probe(page)).held).toBe(1);
    const cached = await width(page, "[data-reveal]");
    await release(page);
    expect(cached).toBe(await width(page, "[data-demo-image]"));
    expect(cached).toBe(318);
  });

  test("the image keeps its proportions inside the preview when the viewport or the view changes", async ({ page, mock }) => {
    await open(page, mock, { now: LINE.now, width: 1011 });
    await hold(page, mock);
    await page.setViewportSize({ width: 390, height: 810 });
    const resized = await release(page);
    expect(resized.filter((frame) => frame.overflow || frame.stretch > 0.01)).toEqual([]);
    await page.setViewportSize({ width: 1280, height: 720 });
    await page.evaluate(() => (window.reveal = []));
    await hold(page, mock);
    await page.evaluate(() => {
      const watcher = new MutationObserver(() => {
        if (!document.querySelector('[data-reveal="sizing"]')) return;
        watcher.disconnect();
        document.querySelector<HTMLButtonElement>('[role="radio"][data-value="390"]')!.click();
      });
      watcher.observe(document, { subtree: true, attributes: true, attributeFilter: ["data-reveal"] });
    });
    await release(page);
    await expect(page.locator("[data-demo-image]")).toHaveJSProperty("naturalWidth", 636);
    const switched = await frames(page);
    expect(switched.filter((frame) => frame.overflow || frame.stretch > 0.01)).toEqual([]);
    expect(await width(page, "[data-demo-image]")).toBe(318);
  });

  test("the dot field follows the preview size while the render loads", async ({ page, mock }) => {
    await page.setViewportSize({ width: 390, height: 810 });
    await open(page, mock, { now: LINE.now, width: 1011 });
    expect(await hold(page, mock)).toBe(318);
    const corner = () => page.locator("[data-reveal] .placeholder").evaluate((node) => parseFloat(getComputedStyle(node).borderTopLeftRadius));
    expect(await corner(), "the corner radius of a 318 px field for a 587 px image").toBeCloseTo((6 * 318) / 587, 2);
    await page.setViewportSize({ width: 1280, height: 720 });
    await expect.poll(() => width(page, "[data-reveal] canvas")).toBe(587);
    expect(await corner()).toBe(6);
    expect(await width(page, "[data-reveal]")).toBe(587);
    const settled = () => page.locator("[data-reveal]").evaluate((field) => field.getAnimations().length === 0 && field.getBoundingClientRect().height);
    await expect.poll(settled).toBe(337);
    await page.setViewportSize({ width: 880, height: 720 });
    await expect.poll(() => page.locator("[data-reveal]").evaluate((field) => field.parentElement!.scrollHeight - field.parentElement!.clientHeight)).toBe(0);
    expect(await width(page, "[data-reveal]")).toBe(587);
    await release(page);
    expect(await width(page, "[data-demo-image]")).toBe(587);
  });

  test("the dot field keeps square corners for a link without a comment card", async ({ page, mock }) => {
    const description = trace("description");
    await open(page, mock, { now: description.now, width: 1011 });
    await page.evaluate(() => (window.probe.gate.holding = true));
    mock.handle(answering(description));
    await enter(page, linkOf(description));
    await expect.poll(async () => (await probe(page)).held).toBe(1);
    const corner = page.locator('[data-reveal="loading"] .placeholder').evaluate((node) => getComputedStyle(node).borderTopLeftRadius);
    expect(await corner).toBe("0px");
  });

  test("a render warning appears below the image after the reveal and leaves the image in place", async ({ page, mock }) => {
    await open(page, mock);
    mock.handle(sequence(edited(COMMENT, 0, (body) => (body.body_html = IMAGE_HTML))));
    await enter(page, linkOf(COMMENT));
    const warning = page.locator('[data-demo-banner="warnings"]');
    await expect(warning).toBeVisible({ timeout: 30_000 });
    await expect.poll(async () => (await frames(page)).at(-1)?.warned).toBe(true);
    const list = (await frames(page)).filter((frame) => frame.phase !== "loading");
    expect(phases(list)).toEqual(["sizing", "revealed", "done"]);
    expect(list.filter((frame) => frame.warned && frame.phase !== "done").map((frame) => frame.phase), "frames with the warning before the reveal ends").toEqual([]);
    expect([...new Set(list.map((frame) => Math.round(frame.top)))], "image top from the PNG to the warning").toHaveLength(1);
    const [image, shown] = await Promise.all([page.locator("[data-demo-image]").boundingBox(), warning.boundingBox()]);
    if (!image || !shown) throw new Error("The image and the warning must both have bounds");
    expect(shown.y).toBeGreaterThanOrEqual(image.y + image.height);
  });

  test("two warnings below a tall image stay whole at the end of the preview scroll at 320 px and add no tab stop", async ({ page, mock }) => {
    await page.setViewportSize({ width: 320, height: 810 });
    await open(page, mock);
    const paragraphs = Array.from({ length: 28 }, (_, i) => `<p dir="auto">Paragraph ${i + 1} of the comment.</p>`).join("");
    mock.handle(sequence(edited(COMMENT, 0, (body) => (body.body_html = `${paragraphs}${IMAGE_HTML}<p><kbd>Esc</kbd></p>`))));
    await enter(page, linkOf(COMMENT));
    const items = page.locator('[data-demo-banner="warnings"] li');
    await expect(items).toHaveCount(2, { timeout: 30_000 });
    const preview = page.getByRole("region", { name: "Image preview" });
    await page.locator("[data-demo-frame]").evaluate((frame) => frame.scrollIntoView({ block: "center" }));
    const page0 = await page.evaluate(() => scrollY);
    await preview.focus();
    await page.keyboard.press("End");
    await expect.poll(() => preview.evaluate((node) => node.scrollTop + node.clientHeight >= node.scrollHeight - 1)).toBe(true);
    expect(await page.evaluate(() => scrollY)).toBe(page0);
    for (const item of await items.all()) await expect(item).toBeInViewport({ ratio: 1 });
    await page.keyboard.press("Tab");
    expect(await page.evaluate(() => !!document.activeElement?.closest('[data-demo-banner="warnings"]'))).toBe(false);
  });

  test("a lost WebGL context during the reveal ends it with the image and its actions", async ({ page, mock }) => {
    await open(page, mock, { now: LINE.now, width: 1011 });
    const losable = await page.evaluate(() => !!document.createElement("canvas").getContext("webgl")?.getExtension("WEBGL_lose_context"));
    test.skip(!losable, "this browser cannot lose a WebGL context on request");
    for (const phase of ["sizing", "revealed"]) {
      await hold(page, mock);
      await page.evaluate((phase) => {
        window.loss = {};
        const action = () => document.querySelector('button[aria-label="Open full size"]')?.parentElement;
        const shown = () => document.querySelector("[data-reveal]")?.getAttribute("data-reveal") ?? undefined;
        const watcher = new MutationObserver(() => {
          const canvas = document.querySelector<HTMLCanvasElement>(`[data-reveal="${phase}"] canvas`);
          if (canvas) {
            watcher.disconnect();
            const arrive = (event: Event) => {
              window.loss.lost = event.target === canvas && canvas.isConnected ? shown() : "a detached or other canvas";
              requestAnimationFrame(() => (window.loss.next = shown()));
            };
            document.addEventListener("webglcontextlost", arrive, { capture: true, once: true });
            canvas.getContext("webgl")!.getExtension("WEBGL_lose_context")!.loseContext();
          }
        });
        const reachable = new MutationObserver(() => {
          const group = action();
          if (!group || group.inert) return;
          reachable.disconnect();
          window.loss.action = getComputedStyle(group).opacity;
        });
        watcher.observe(document, { subtree: true, attributes: true, attributeFilter: ["data-reveal"] });
        reachable.observe(document, { subtree: true, childList: true, attributes: true, attributeFilter: ["inert"] });
      }, phase);
      await release(page);
      await expect.poll(() => page.evaluate(() => window.loss.next)).toBeDefined();
      expect(await page.evaluate(() => window.loss)).toEqual({ lost: phase, next: "done", action: "1" });
      await expect(page.locator("[data-demo-image]")).toHaveCSS("opacity", "1");
      await expect(page.locator("[data-demo-strip]")).toHaveCount(0);
      const action = page.getByRole("button", { name: "Open full size" });
      await action.focus();
      await expect(action).toBeFocused();
    }
  });

  test("the dots take the color of the render theme, and stay after a lost WebGL context", async ({ page, mock }) => {
    await open(page, mock, { now: LINE.now, width: 1011 });
    await page.getByRole("radio", { name: "Dark" }).click();
    await hold(page, mock);
    const look = async () => {
      const shot = sharp(await page.locator("[data-reveal] .placeholder").screenshot());
      const { width, height } = await shot.metadata();
      const { data, info } = await shot.extract({ left: 20, top: 20, width: width - 40, height: height - 40 }).raw().toBuffer({ resolveWithObject: true });
      const colors = new Set<number>();
      let brightest = 0;
      for (let index = 0; index < data.length; index += info.channels) {
        colors.add((data[index]! << 16) + (data[index + 1]! << 8) + data[index + 2]!);
        brightest = Math.max(brightest, data[index]!);
      }
      return { brightest, colors: colors.size };
    };
    await expect.poll(async () => (await look()).brightest).toBeGreaterThan(60);
    const lost = await page.locator("[data-reveal] canvas").evaluate(async (canvas: HTMLCanvasElement) => {
      const gl = canvas.getContext("webgl");
      const loss = gl?.getExtension("WEBGL_lose_context");
      if (!loss) return false;
      const event = new Promise((resolve) => canvas.addEventListener("webglcontextlost", resolve, { once: true }));
      loss.loseContext();
      await event;
      for (let frame = 0; frame < 2; frame++) await new Promise(requestAnimationFrame);
      return true;
    });
    test.skip(!lost, "the dots draw without WebGL in this browser");
    await expect.poll(async () => (await look()).colors).toBeGreaterThan(20);
    await release(page);
  });

});
