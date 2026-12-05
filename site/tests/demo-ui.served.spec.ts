import type { Page } from "@playwright/test";
import AxeBuilder from "@axe-core/playwright";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { CHIPS } from "../src/lib/demo/on/chips.ts";
import { ERROR_COPY } from "../src/lib/demo/on/copy.ts";
import { ASSETS } from "../src/lib/sosie/assets.gen.ts";
import { expect, sequence, stream, test, type Exchange, type Handler, type Mock } from "./mock.ts";
import { trace, TRACES, type Trace } from "./traces.ts";

const LOCK: Record<string, string> = JSON.parse(readFileSync(join(TRACES, "renders.lock.json"), "utf8"));
const MiB = 1 << 20;
const GITHUB = new Set(["https://api.github.com", "https://avatars.githubusercontent.com"]);
const CHIP_TRACES = ["issue-comment", "pull-comment", "issue-comment-emoji", "review-comment-file", "review-6151527002"] as const;
const COMMENT = trace("issue-comment");
const EMOJI = trace("issue-comment-emoji");
const EMOJI_PACK = ASSETS.packs["NotoColorEmoji.ttf"].url;

type Probe = { made: number; terminated: number; live: string[]; status: string[]; held: number; scripts: number };

declare global {
  interface Window {
    probe: { made: number; terminated: number; live: Set<string>; status: string[]; gate: { holding: boolean; held: Array<() => void> } };
  }
}

const linkOf = (t: Trace) => ("link" in t.input ? t.input.link : "");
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
    const probe: Window["probe"] = { made: 0, terminated: 0, live: new Set(), status: [], gate: { holding: false, held: [] } };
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
    const create = URL.createObjectURL.bind(URL);
    const revoke = URL.revokeObjectURL.bind(URL);
    URL.createObjectURL = (blob) => {
      const url = create(blob);
      probe.live.add(url);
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

async function open(page: Page, mock: Mock, { query = "", now = COMMENT.now, width = 390 as 390 | 1011 } = {}): Promise<void> {
  await page.clock.setFixedTime(now);
  await page.goto(`${mock.demo}/${query}`, { waitUntil: "load" });
  await expect(page.locator('meta[name="sosie-demo"]')).toHaveAttribute("content", "on");
  await page.getByRole("radio", { name: "Light" }).click();
  await page.getByRole("radio", { name: width === 390 ? "Narrow" : "Wide" }).click();
}

const warmed = (mock: Mock) => expect.poll(() => mock.demoHits.filter((path) => path === ASSETS.wasm.url).length).toBe(1);

async function enter(page: Page, link: string, how: "Enter" | "Render" = "Enter"): Promise<void> {
  await page.getByLabel("GitHub link").fill(link);
  if (how === "Enter") await page.getByLabel("GitHub link").press("Enter");
  else await page.getByRole("button", { name: "Render", exact: true }).click();
}

async function png(page: Page): Promise<string> {
  await expect(page.locator("[data-demo-image]")).toBeVisible({ timeout: 30_000 });
  const download = page.waitForEvent("download");
  await page.getByRole("link", { name: "Download PNG" }).click();
  return createHash("sha256").update(readFileSync(await (await download).path())).digest("hex");
}

async function natural(page: Page) {
  return page.locator("[data-demo-image]").evaluate((img: HTMLImageElement) => ({ width: img.naturalWidth, height: img.naturalHeight, overflow: document.documentElement.scrollWidth > innerWidth }));
}

const answering = (t: Trace): Handler => sequence(t.exchanges);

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
  expect(await page.locator("form").evaluate((form) => getComputedStyle(form.parentElement!).borderTopLeftRadius)).toBe("20px");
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

  test("the theme and width toggles redraw without a GitHub request", async ({ page, mock }) => {
    await open(page, mock);
    mock.handle(answering(COMMENT));
    await enter(page, linkOf(COMMENT));
    expect(await png(page)).toBe(LOCK["issue-comment-390-light.png"]);
    const sent = mock.requests.length;
    await page.getByRole("radio", { name: "Dark" }).click();
    await expect.poll(() => png(page)).toBe(LOCK["issue-comment-390-dark.png"]);
    await page.getByRole("radio", { name: "Wide" }).click();
    await expect.poll(() => png(page)).toBe(LOCK["issue-comment-1011-dark.png"]);
    await page.getByRole("radio", { name: "Light" }).click();
    await expect.poll(() => png(page)).toBe(LOCK["issue-comment-1011-light.png"]);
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
    const pack = mock.hold(EMOJI_PACK, { firstBytes: 4096 });
    mock.handle(sequence(exchanges));
    await enter(page, linkOf(EMOJI));
    await pack.reached;
    const text = page.locator("[data-demo-text]");
    await expect(text).toContainText("<b>x</b>");
    await expect(text).toContainText(login);
    expect(await text.evaluate((node) => [...node.childNodes].every((child) => child.nodeType === Node.TEXT_NODE))).toBe(true);
    pack.release();
    await expect(page.locator("[data-demo-image]")).toBeVisible({ timeout: 30_000 });
    expect(await page.evaluate((login) => [...document.querySelectorAll("body *")].some((node) => node.textContent === login), login)).toBe(false);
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
      await expect(alert(page)).toContainText(code === "rate-limited" ? "GitHub allows 60 requests an hour" : ERROR_COPY[code]!, { timeout: 30_000 });
    });
  }

  const rows: Array<[string, number, Record<string, string>, string]> = [
    ["rate-limited", 403, { "X-RateLimit-Remaining": "0", "X-RateLimit-Reset": String(COMMENT.now / 1000 + 1380) }, "Try again in 23 min."],
    ["rate-limited-secondary", 429, { "Retry-After": "60" }, "Try again in 1 min."],
    ["not-found-or-private", 404, {}, ERROR_COPY["not-found-or-private"]!],
    ["forbidden", 403, {}, ERROR_COPY.forbidden!],
  ];
  for (const [code, status, headers, copy] of rows) {
    test(`a ${status} answer shows the ${code} copy`, async ({ page, mock }) => {
      await open(page, mock);
      mock.handle(sequence([{ ...COMMENT.exchanges[0]!, status, headers, body: { text: '{"message":"no"}' } }]));
      await enter(page, linkOf(COMMENT));
      await expect(alert(page)).toContainText(copy);
    });
  }

  test("a full block refuses the next link without a worker or a request", async ({ page, mock }) => {
    await open(page, mock);
    mock.handle(sequence([{ ...COMMENT.exchanges[0]!, status: 403, headers: { "X-RateLimit-Remaining": "0", "X-RateLimit-Reset": String(COMMENT.now / 1000 + 600) }, body: { text: "{}" } }]));
    await enter(page, linkOf(COMMENT));
    await expect(alert(page)).toContainText("Try again in 10 min.");
    const before = await probe(page);
    const sent = mock.requests.length;
    await page.getByRole("button", { name: "Pull request comment", exact: true }).click();
    await expect(alert(page)).toContainText("Try again in 10 min.");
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
    await expect(page.locator("[data-demo-strip]")).toContainText("Loading the renderer");
    await page.getByRole("button", { name: "Pull request comment", exact: true }).click();
    await Promise.race([module.closed, page.waitForTimeout(2_000).then(() => Promise.reject(new Error("the held module stayed open")))]);
    expect(await png(page)).toBe(LOCK["pull-comment-390-light.png"]);
    await expect(page.getByRole("button", { name: /^(Cancel|Stop)$/ })).toHaveCount(0);
  });

  test("the text view shows pack progress until a chip supersedes the job", async ({ page, mock }) => {
    test.setTimeout(60_000);
    const pack = mock.hold(EMOJI_PACK, { firstBytes: 1 << 20 });
    await open(page, mock, { now: EMOJI.now });
    mock.handle(sequence([...EMOJI.exchanges, ...COMMENT.exchanges]));
    await enter(page, linkOf(EMOJI));
    await pack.reached;
    await expect(page.locator("[data-demo-text]")).toBeVisible();
    const expected = Math.round((100 * (1 << 20)) / ASSETS.packs["NotoColorEmoji.ttf"].bytes);
    await expect.poll(() => page.locator("[data-demo-strip] progress").evaluate((bar: HTMLProgressElement) => bar.value)).toBeGreaterThanOrEqual(expected - 1);
    expect(await page.locator("[data-demo-strip] progress").evaluate((bar: HTMLProgressElement) => bar.value)).toBeLessThanOrEqual(expected);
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
    mock.handle(answering(trace("pull-comment")));
    await page.getByRole("button", { name: "Pull request comment", exact: true }).click();
    await expect(page.locator("[data-demo-label]")).toContainText("Comment, 2 GitHub requests");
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

  for (const query of [`?url=${encodeURIComponent(linkOf(COMMENT))}&url=${encodeURIComponent(linkOf(COMMENT))}`, "?url=not%20a%20link", "?url="]) {
    test(`${query.slice(0, 30)} submits nothing`, async ({ page, mock }) => {
      await page.goto(`${mock.demo}/${query}`, { waitUntil: "load" });
      await page.waitForTimeout(500);
      expect(mock.requests).toEqual([]);
      await expect(page.locator("[data-hero]")).toBeVisible();
    });
  }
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
        const pack = mock.hold(EMOJI_PACK, { firstBytes: 4096 });
        await page.clock.setFixedTime(EMOJI.now);
        await page.goto(`${mock.demo}/`, { waitUntil: "load" });
        await scan("idle");
        mock.handle(answering(EMOJI));
        await enter(page, linkOf(EMOJI));
        await pack.reached;
        await scan("text");
        pack.release();
        await expect(page.locator("[data-demo-image]")).toBeVisible({ timeout: 30_000 });
        await scan("image");
        await enter(page, "not a link");
        await scan("error");
      });
    }
  }
});

test("T7: keyboard order, focus rings, Enter and arrow keys", async ({ page, mock, browserName }) => {
  await open(page, mock);
  await page.getByRole("button", { name: "Copy" }).focus();
  await page.keyboard.press(browserName === "webkit" ? "Alt+Tab" : "Tab");
  const seen: string[] = [];
  for (let i = 0; i < 12; i += 1) {
    const focused = await page.evaluate(() => {
      const el = document.activeElement as HTMLElement;
      const style = getComputedStyle(el);
      const label = el instanceof HTMLInputElement ? el.labels?.[0]?.textContent : undefined;
      return { name: el.getAttribute("aria-label") ?? label ?? el.textContent?.trim() ?? "", ring: style.outlineStyle !== "none" && parseFloat(style.outlineWidth) > 0 };
    });
    expect(focused.ring, `focus ring on ${focused.name}`).toBe(true);
    seen.push(focused.name);
    if (focused.name === "Download PNG") break;
    await page.keyboard.press(browserName === "webkit" ? "Alt+Tab" : "Tab");
  }
  expect(seen).toEqual([...CHIPS.map((c) => c.label), "GitHub link", "Render", "Dark", "Narrow", "Download PNG"]);
  await page.getByRole("radio", { name: "Light" }).focus();
  await page.keyboard.press("ArrowLeft");
  await expect(page.getByRole("radio", { name: "Dark" })).toBeFocused();
  mock.handle(answering(COMMENT));
  await page.getByLabel("GitHub link").fill(linkOf(COMMENT));
  await page.getByLabel("GitHub link").focus();
  await page.keyboard.press("Enter");
  await png(page);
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
    await expect(alert(page)).toHaveText(new RegExp(`(${ERROR_COPY["fetch-timeout"]}|${ERROR_COPY["response-too-large"]})$`), { timeout: 20_000 });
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
    await hold(page, false);
    await page.getByRole("button", { name: "Pull request comment", exact: true }).click();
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
  await expect(alert(page)).toContainText("Try again in 10 min.");
  await awayAndBack(page);
  const made = (await probe(page)).made;
  const sent = mock.requests.length;
  await enter(page, linkOf(COMMENT));
  await expect(alert(page)).toContainText("Try again in 10 min.");
  expect((await probe(page)).made).toBe(made);
  expect(mock.requests).toHaveLength(sent);
});

test.describe("T16", () => {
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
  await page.getByLabel("GitHub link").fill(linkOf(COMMENT));
  await page.getByLabel("GitHub link").press("Enter");
  await page.waitForTimeout(300);
  expect(new URL(page.url()).search).toBe("");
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
  await expect(page.getByRole("radio", { name: "Light" })).toHaveAttribute("data-state", "on");
  expect(await png(page)).toBe(LOCK["issue-comment-390-light.png"]);
});
