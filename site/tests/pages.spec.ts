import { readFileSync } from "node:fs";
import { basename, join, resolve } from "node:path";
import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Page } from "@playwright/test";
import { variant } from "../plugins/demo.ts";

const OFF = `http://127.0.0.1:${variant(process.cwd(), "off").port}`;

type Theme = "light" | "dark";

const root = resolve("..");
const tokens: { themes: Record<Theme, Record<string, string>> } = JSON.parse(readFileSync(join(root, "assets/primer-tokens.json"), "utf8"));
const THEMES: Theme[] = ["light", "dark"];
const WIDTHS = [390, 1440];

const rgb = (hex: string) => {
  const [r, g, b] = [1, 3, 5].map((at) => parseInt(hex.slice(at, at + 2), 16));
  return `rgb(${r}, ${g}, ${b})`;
};

const TRUST = ["/about", "/contact", "/privacy"];

async function visit(page: Page, path: string, theme: Theme, width: number) {
  await page.setViewportSize({ width, height: 900 });
  await page.addInitScript((mode) => localStorage.setItem("mode-watcher-mode", mode), theme);
  await page.goto(path, { waitUntil: "networkidle" });
  await expect(page.locator("html")).toHaveClass(theme === "dark" ? /\bdark\b/ : /^(?!.*\bdark\b)/);
  await expect(page.locator("[data-tile] svg"), "the tiles swap their placeholders for images once the page has hydrated and loaded").toHaveCount(0);
}

for (const theme of THEMES) {
  for (const width of WIDTHS) {
    test(`the home page in ${theme} at ${width} px uses the ${theme} tokens and shows the ${width === 390 ? 390 : 1011} px render`, async ({ page }) => {
      await visit(page, "/", theme, width);
      await test.info().attach(`home-${theme}-${width}`, { body: await page.screenshot({ fullPage: true }), contentType: "image/png" });
      const values = tokens.themes[theme];
      const css = (locator: ReturnType<Page["locator"]>, property: string) => locator.evaluate((el, p) => getComputedStyle(el).getPropertyValue(p), property);
      expect(await css(page.locator("body"), "background-color")).toBe(rgb(values["bgColor-default"]!));
      expect(await css(page.locator("body"), "color")).toBe(rgb(values["fgColor-default"]!));
      expect(await css(page.getByRole("link", { name: /^v\d+\.\d+\.\d+ is out$/ }), "border-top-color")).toBe(rgb(values["borderColor-default"]!));
      await page.keyboard.press("Tab");
      expect(await css(page.locator(":focus"), "outline-color")).toBe(rgb(values["fgColor-accent"]!));
      const hero = page.locator("img[data-hero]");
      await expect(hero).toBeVisible();
      await expect.poll(async () => basename(await hero.evaluate((img: HTMLImageElement) => img.currentSrc))).toBe(`hero-${width === 390 ? 390 : 1011}-${theme}.webp`);
    });
  }
}

for (const [path, width] of [["/", 360], ["/", 390], ...TRUST.map((path) => [path, 360] as const)] as const) {
  test(`${path} at ${width} px scrolls only vertically and keeps every box inside the viewport`, async ({ page }) => {
      await visit(page, path, "dark", width);
      const outside = await page.evaluate(() => {
        const scrolls = (el: Element) => ["auto", "scroll"].includes(getComputedStyle(el).overflowX);
        const found: string[] = [];
        for (const el of document.body.querySelectorAll("*")) {
          if (el.closest("[aria-hidden=true]")) continue;
          let parent = el.parentElement;
          while (parent && !scrolls(parent)) parent = parent.parentElement;
          if (parent) continue;
          const box = el.getBoundingClientRect();
          if (box.width > 0 && (box.right > innerWidth + 0.5 || box.left < -0.5)) found.push(`${el.tagName}.${el.className} ${box.left}..${box.right}`);
        }
        return { found, scroll: document.documentElement.scrollWidth - innerWidth };
      });
      expect(outside).toEqual({ found: [], scroll: 0 });
  });
}

for (const path of ["/", ...TRUST]) {
  for (const theme of THEMES) {
    for (const width of WIDTHS) {
      test(`axe finds no serious or critical violation on ${path} in ${theme} at ${width} px`, async ({ page }) => {
        await visit(page, path, theme, width);
        const { violations } = await new AxeBuilder({ page }).analyze();
        const severe = violations.filter((v) => v.impact === "serious" || v.impact === "critical");
        expect(severe.map((v) => `${v.id}: ${v.nodes.map((n) => n.target.join(" ")).join(", ")}`)).toEqual([]);
      });
    }
  }
}

test("each trust page draws its text in Sosie Sans only, the ü of the address included", async ({ page, browserName }) => {
  test.skip(browserName !== "chromium", "only Chromium reports the platform font of a node");
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("DOM.enable");
  await cdp.send("CSS.enable");
  for (const path of TRUST) {
    await visit(page, path, "light", 1440);
    await page.evaluate(() => document.fonts.ready);
    const { root } = await cdp.send("DOM.getDocument", { depth: -1 });
    const { nodeIds } = await cdp.send("DOM.querySelectorAll", { nodeId: root.nodeId, selector: "article :is(h1, h2, p, a)" });
    const families = new Set<string>();
    for (const nodeId of nodeIds) for (const font of (await cdp.send("CSS.getPlatformFontsForNode", { nodeId })).fonts) families.add(font.familyName);
    expect(families.size, path).toBeGreaterThan(0);
    expect([...families].filter((family) => !family.startsWith("Sosie Sans ")), path).toEqual([]);
  }
});

test("every install command draws in JetBrains Mono only", async ({ page, browserName }) => {
  test.skip(browserName !== "chromium", "only Chromium reports the platform font of a node");
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("DOM.enable");
  await cdp.send("CSS.enable");
  await visit(page, "/", "light", 1440);
  const tabs = await page.locator("#install").getByRole("tab").all();
  expect(tabs.length).toBeGreaterThan(0);
  for (const tab of tabs) {
    await tab.click();
    await page.evaluate(() => document.fonts.ready);
    const { root } = await cdp.send("DOM.getDocument", { depth: -1 });
    const { nodeIds } = await cdp.send("DOM.querySelectorAll", { nodeId: root.nodeId, selector: "#install [role=tabpanel]:not([hidden]) :is(code, code *)" });
    const families = new Set<string>();
    for (const nodeId of nodeIds) for (const font of (await cdp.send("CSS.getPlatformFontsForNode", { nodeId })).fonts) families.add(font.familyName);
    expect([...families], await tab.innerText()).toEqual(["JetBrains Mono"]);
  }
});

test("each site font file draws a new shape at both ends of every weight and width range its CSS declares", async ({ page, browserName }) => {
  test.skip(browserName !== "chromium", "one engine suffices to read the font files");
  await visit(page, "/", "light", 1440);
  const faces = await page.evaluate(async () => {
    const span = (value: string) => value.replace("normal", "100%").split(" ").map(parseFloat);
    const glyphs = (range: string) =>
      range.split(",").flatMap((part) => {
        const [low, high = low] = part.trim().slice(2).split("-").map((hex) => parseInt(hex, 16));
        return Array.from({ length: high! - low! + 1 }, (_, at) => String.fromCodePoint(low! + at));
      });
    const faces = [...document.fonts].filter((face) => !face.family.replaceAll('"', "").endsWith(" Fallback"));
    await Promise.all(faces.map((face) => face.load()));
    const probe = Object.assign(document.createElement("p"), { id: "font-probe" });
    probe.style.cssText = "position: fixed; inset: 0 auto auto 0; z-index: 9; width: 1400px; margin: 0; font-size: 32px; word-break: break-all; background: white; color: black";
    document.body.append(probe);
    return faces.map((face) => ({ family: face.family, text: glyphs(face.unicodeRange).join(""), weight: span(face.weight), stretch: span(face.stretch) }));
  });
  const probe = page.locator("#font-probe");
  for (const { family, text, weight, stretch } of faces) {
    const draw = async (fontWeight: number, fontStretch: number) => {
      await probe.evaluate((el, style) => {
        Object.assign(el.style, { fontFamily: style.family, fontWeight: `${style.fontWeight}`, fontStretch: `${style.fontStretch}%` });
        el.textContent = style.text;
      }, { family, text, fontWeight, fontStretch });
      return probe.screenshot();
    };
    for (const [axis, [low, high = low], step] of [["weight", weight, 10], ["stretch", stretch, 1]] as const) {
      if (low === high) continue;
      const at = (value: number) => (axis === "weight" ? draw(value, stretch[0]!) : draw(weight[0]!, value));
      for (const [end, inside] of [[low!, low! + step], [high!, high! - step]]) {
        expect((await at(end)).equals(await at(inside)), `${family} ${axis} ${end} looks like ${inside} for ${text.slice(0, 6)}`).toBe(false);
      }
    }
  }
});

test("every page asks the site fonts only for weights and widths their CSS declares", async ({ page, browserName }) => {
  test.skip(browserName !== "chromium", "one engine suffices for the computed styles of the page's own CSS");
  for (const path of ["/", ...TRUST, "/no-such-page"]) {
    await visit(page, path, "light", 1440);
    const misses = await page.evaluate(() => {
      const span = (value: string) => {
        const [low, high = low] = value.replace("normal", "100%").split(" ").map(parseFloat);
        return (at: number) => at >= low! && at <= high!;
      };
      const faces = [...document.fonts].filter((face) => !face.family.endsWith('Fallback"'));
      const found = new Set<string>();
      for (const element of document.querySelectorAll("body *")) {
        if (![...element.childNodes].some((node) => node.nodeType === Node.TEXT_NODE && node.textContent?.trim())) continue;
        const style = getComputedStyle(element);
        const family = style.fontFamily.split(",")[0]!.replaceAll('"', "").trim();
        const weight = parseFloat(style.fontWeight);
        const stretch = parseFloat(style.fontStretch);
        const own = faces.filter((face) => face.family.replaceAll('"', "") === family);
        const held = own.length > 0 && own.every((face) => span(face.weight)(weight) && span(face.stretch)(stretch));
        if (!held) found.add(`${family} ${style.fontWeight} ${style.fontStretch}`);
      }
      return [...found];
    });
    expect(misses, path).toEqual([]);
  }
});

test("the footer leads to each trust page, and Contact and Privacy name the operator's address", async ({ page }) => {
  await visit(page, "/", "light", 1440);
  for (const [label, path] of [["About", "/about"], ["Contact", "/contact"], ["Privacy", "/privacy"]] as const) {
    await page.getByRole("contentinfo").getByRole("link", { name: label, exact: true }).click();
    await expect(page).toHaveURL(path);
    await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
    await page.goBack();
  }
  for (const path of ["/contact", "/privacy"]) {
    await page.goto(path);
    await expect(page.locator("article")).toContainText("Daniel Sticker, Jülicher Str. 209q/s, 52070 Aachen, Germany.");
  }
});

test.describe(() => {
  test.use({ baseURL: OFF });

  test("Tab walks the home page in DOM order with a visible focus ring, and arrows move inside the switch and the tabs", async ({ page, browserName }) => {
    test.skip(browserName === "webkit", "WebKit skips links on Tab unless the system setting is on");
    await visit(page, "/", "dark", 1440);
    const seen: string[] = [];
    for (let step = 0; step < 40; step += 1) {
      await page.keyboard.press("Tab");
      const focused = await page.evaluate(() => {
        const el = document.activeElement as HTMLElement;
        if (el === document.body) return { name: "body", ring: true };
        const style = getComputedStyle(el);
        const ring = style.outlineStyle !== "none" && parseFloat(style.outlineWidth) > 0;
        const name = el.getAttribute("aria-label") ?? el.textContent?.trim().replace(/\s+/g, " ").slice(0, 80) ?? "";
        return { name, ring };
      });
      expect(focused.ring, `focus ring on ${focused.name}`).toBe(true);
      seen.push(focused.name);
      if (focused.name === "Releases") break;
    }
    const order = ["sosie home", "sosie on GitHub", "Dark theme", /^v\d+\.\d+\.\d+ is out$/, "macOS", "All archives", "Copy", "github.com/stickerdaniel/sosie/blob/main/examples/review-comment/resolved.json", "Dark", "Download PNG", "LLMs", "GitHub", "Releases"];
    const at: number[] = [];
    for (const name of order) at.push(seen.findIndex((s, index) => index > (at.at(-1) ?? -1) && (typeof name === "string" ? s === name : name.test(s))));
    expect(at.every((index) => index >= 0), seen.join(" | ")).toBe(true);

    const dark = page.getByRole("radio", { name: "Dark" });
    await dark.focus();
    await page.keyboard.press("ArrowRight");
    await expect(page.getByRole("radio", { name: "Light" })).toBeFocused();
    await page.keyboard.press("Space");
    await expect.poll(() => page.locator("img[data-hero]").evaluate((img: HTMLImageElement) => img.currentSrc)).toMatch(/\/hero-1011-light\.webp$/);

    await page.getByRole("tab", { name: "Linux" }).focus();
    await page.keyboard.press("ArrowRight");
    await expect(page.getByRole("tab", { name: "Windows" })).toBeFocused();
    await expect(page.getByRole("tabpanel")).toContainText("irm https://sosie.page/install.ps1 | iex");
  });
});

test("the install box keeps its width on every tab and leaves a gap between the widest command and the copy button", async ({ page }) => {
  await visit(page, "/", "light", 1440);
  const box = page.locator("#install");
  const gap = async () => {
    const code = (await box.getByRole("tabpanel").locator("code").boundingBox())!;
    const copy = (await box.getByRole("button", { name: "Copy" }).boundingBox())!;
    return copy.x - (code.x + code.width);
  };
  const widths = new Set<number>();
  const gaps: number[] = [];
  for (const tab of await box.getByRole("tab").all()) {
    await tab.click();
    widths.add((await box.boundingBox())!.width);
    gaps.push(await gap());
  }
  expect(widths.size).toBe(1);
  expect(Math.min(...gaps)).toBeGreaterThanOrEqual(15);
  expect(Math.min(...gaps)).toBeLessThan(24);

  await page.setViewportSize({ width: 390, height: 844 });
  for (const tab of await box.getByRole("tab").all()) {
    await tab.click();
    await box.getByRole("tabpanel").evaluate((node) => node.scrollTo({ left: node.scrollWidth }));
    expect(await gap()).toBeGreaterThanOrEqual(15);
  }
});

test("the home headline draws in Sosie Sans while every font file is still loading", async ({ page, browserName }) => {
  test.skip(browserName !== "chromium", "only Chromium reports the platform font of a node");
  let release = () => {};
  const held = new Promise<void>((resolve) => (release = resolve));
  await page.route(/\.woff2$/, async (route) => {
    await held;
    await route.continue();
  });
  await page.goto("/", { waitUntil: "domcontentloaded" });
  await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("DOM.enable");
  await cdp.send("CSS.enable");
  const { root } = await cdp.send("DOM.getDocument", { depth: -1 });
  const { nodeId } = await cdp.send("DOM.querySelector", { nodeId: root.nodeId, selector: "h1" });
  const { fonts } = await cdp.send("CSS.getPlatformFontsForNode", { nodeId });
  release();
  expect(fonts.map((font) => font.familyName)).toEqual([expect.stringMatching(/^Sosie Sans /)]);
});

for (const [formFactor, viewport] of [["desktop", { width: 1350, height: 940 }], ["mobile", { width: 412, height: 823 }]] as const) {
  test(`the ${formFactor} home page shifts by less than 0.002 when its web fonts replace the fallback`, async ({ page, browserName }) => {
    test.skip(browserName !== "chromium", "only Chromium reports layout shifts");
    await page.setViewportSize(viewport);
    await page.addInitScript(() => {
      const shifts: number[] = [];
      Object.assign(window, { shifts });
      new PerformanceObserver((list) => {
        for (const entry of list.getEntries()) if ("value" in entry && typeof entry.value === "number") shifts.push(entry.value);
      }).observe({ type: "layout-shift", buffered: true });
    });
    let release = () => {};
    const held = new Promise<void>((resolve) => (release = resolve));
    await page.route(/\.woff2$/, async (route) => {
      await held;
      await route.continue();
    });
    await page.goto("/", { waitUntil: "domcontentloaded" });
    await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
    await page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))));
    release();
    const { loaded, shift } = await page.evaluate(async () => {
      await document.fonts.ready;
      await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
      return {
        loaded: [...document.fonts].some((face) => face.family.replaceAll('"', "") === "Sosie Sans" && face.status === "loaded"),
        shift: (window as unknown as { shifts: number[] }).shifts.reduce((sum, value) => sum + value, 0),
      };
    });
    expect(loaded).toBe(true);
    expect(shift).toBeLessThan(0.002);
  });
}

test("the install command fades at the right edge only while more of it is hidden", async ({ page }) => {
  await visit(page, "/", "light", 1440);
  const panel = page.locator("#install").getByRole("tabpanel");
  const masked = () => panel.evaluate((node) => (getComputedStyle(node).maskImage || getComputedStyle(node).webkitMaskImage) !== "none");
  const toEnd = () => panel.evaluate((node) => node.scrollTo({ left: node.scrollWidth }));
  for (const tab of await page.locator("#install").getByRole("tab").all()) {
    await tab.click();
    await expect.poll(masked).toBe(false);
  }

  await page.setViewportSize({ width: 390, height: 844 });
  await page.locator("#install").getByRole("tab", { name: "macOS" }).click();
  await expect.poll(masked).toBe(true);
  await page.locator("#install").getByRole("link", { name: "All archives" }).focus();
  await page.keyboard.press("Tab");
  await expect(panel).toBeFocused();
  await expect.poll(masked).toBe(false);
  await panel.evaluate((node) => node.blur());
  await toEnd();
  await expect.poll(masked).toBe(false);
});

test("every image has a width, a height and alt text", async ({ page }) => {
  await page.goto("/");
  const missing = await page.locator("img").evaluateAll((imgs) =>
    imgs.filter((img) => !img.getAttribute("width") || !img.getAttribute("height") || !img.getAttribute("alt")).map((img) => img.outerHTML),
  );
  expect(missing).toEqual([]);
});

for (const scheme of THEMES) {
  test(`with the system theme ${scheme}, hydration leaves the hero picture as prerendered`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await page.setViewportSize({ width: 390, height: 900 });
    await page.addInitScript(() => {
      const changes: string[] = [];
      Object.assign(window, { pictureChanges: changes });
      new MutationObserver((records) => {
        for (const record of records) {
          const node = record.target instanceof Element ? record.target : record.target.parentElement;
          if (node?.closest("picture") && document.querySelector("[data-render-theme]")) changes.push(`${record.type} ${record.attributeName ?? ""}`);
        }
      }).observe(document, { subtree: true, childList: true, attributes: true, attributeFilter: ["src", "srcset", "media", "sizes"] });
    });
    await page.goto("/", { waitUntil: "networkidle" });
    await expect(page.locator("[data-render-theme]")).toHaveAttribute("data-render-theme", scheme);
    await expect.poll(async () => basename(await page.locator("img[data-hero]").evaluate((img: HTMLImageElement) => img.currentSrc))).toBe(`hero-390-${scheme}.webp`);
    expect(await page.evaluate(() => (window as unknown as { pictureChanges: string[] }).pictureChanges)).toEqual([]);
  });
}

test("the tile renders start loading only after the page's load event, so they never compete with the hero", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 900 });
  await page.goto("/", { waitUntil: "networkidle" });
  await page.locator("[data-tile]").first().scrollIntoViewIfNeeded();
  await expect(page.locator("[data-tile] img:visible").first()).toHaveJSProperty("complete", true);
  const timing = await page.evaluate(() => ({
    load: (performance.getEntriesByType("navigation")[0] as PerformanceNavigationTiming).loadEventStart,
    tiles: performance
      .getEntriesByType("resource")
      .filter((entry) => /\/renders\/(?!hero-)/.test(entry.name))
      .map((entry) => ({ name: entry.name, start: entry.startTime })),
  }));
  expect(timing.tiles.length).toBeGreaterThan(0);
  for (const tile of timing.tiles) expect(tile.start, tile.name).toBeGreaterThanOrEqual(timing.load);
});

for (const scheme of THEMES) {
  for (const width of WIDTHS) {
    test(`without JavaScript at ${width} px under a ${scheme} system theme, every tile shows its light render`, async ({ browser, browserName }) => {
      test.skip(browserName !== "chromium", "one engine covers the noscript markup");
      const context = await browser.newContext({ javaScriptEnabled: false, colorScheme: scheme, viewport: { width, height: 900 } });
      const page = await context.newPage();
      const tileRequests: string[] = [];
      page.on("request", (request) => {
        const path = new URL(request.url()).pathname;
        if (path.startsWith("/renders/") && !path.startsWith("/renders/hero-")) tileRequests.push(path);
      });
      await page.goto("/", { waitUntil: "networkidle" });
      const tiles = page.locator("[data-tile]");
      await expect(tiles).toHaveCount(6);
      for (const tile of await tiles.all()) {
        await tile.scrollIntoViewIfNeeded();
        const image = tile.locator("img:visible");
        await expect(image).toHaveCount(1);
        await expect.poll(() => image.evaluate((img: HTMLImageElement) => img.complete && img.naturalWidth)).toBeGreaterThan(0);
        expect(await image.getAttribute("src")).toMatch(/-light\.webp$/);
        expect(await image.getAttribute("alt")).toBeTruthy();
        await expect(tile.locator("svg:visible")).toHaveCount(0);
      }
      expect(tileRequests.filter((path) => !path.endsWith("-light.webp"))).toEqual([]);
      await context.close();
    });
  }
}

test("the footer shows the visitor's current year, also when the build is from an earlier year", async ({ page }) => {
  await page.clock.setFixedTime(new Date("2031-01-02T12:00:00"));
  await page.goto("/", { waitUntil: "networkidle" });
  await expect(page.getByRole("contentinfo")).toContainText("2031 Daniel Sticker");
});

test.describe(() => {
  test.use({ baseURL: OFF });

  test("Download PNG shows the hand cursor and saves the render of the shown theme", async ({ page }) => {
    await visit(page, "/", "dark", 1440);
    await expect(page.getByRole("link", { name: "Download PNG" })).toHaveCSS("cursor", "pointer");
    for (const theme of ["light", "dark"] as const) {
      await page.getByRole("radio", { name: theme === "light" ? "Light" : "Dark" }).click();
      const download = page.waitForEvent("download");
      await page.getByRole("link", { name: "Download PNG" }).click();
      const file = await download;
      expect(file.suggestedFilename()).toBe(`thread-${theme}.png`);
      expect(readFileSync(await file.path())).toEqual(readFileSync(`build/renders/hero-1011-${theme}.png`));
    }
  });
});

test.describe(() => {
  test.use({ baseURL: OFF });

  test("the home page runs no demo: no input, no Render button, no module request, no Worker", async ({ page }) => {
    const requests: string[] = [];
    page.on("request", (request) => requests.push(new URL(request.url()).pathname));
    await page.addInitScript(() => {
      const Original = window.Worker;
      (window as unknown as { workers: number }).workers = 0;
      window.Worker = class extends Original {
        constructor(...args: ConstructorParameters<typeof Worker>) {
          (window as unknown as { workers: number }).workers += 1;
          super(...args);
        }
      };
    });
    await page.goto("/", { waitUntil: "networkidle" });
    await expect(page.locator("input")).toHaveCount(0);
    await expect(page.getByRole("button", { name: "Render" })).toHaveCount(0);
    expect(requests.filter((path) => path.startsWith("/wasm/"))).toEqual([]);
    expect(await page.evaluate(() => (window as unknown as { workers: number }).workers)).toBe(0);
  });
});

for (const theme of THEMES) {
  test(`each of the six tiles shows its slot render in ${theme}`, async ({ page, request }) => {
    await visit(page, "/", theme, 1440);
    const tiles = await page.locator("[data-tile]").evaluateAll((items) =>
      items.map((item) => {
        const shown = [...item.querySelectorAll("img")].filter((img) => getComputedStyle(img).display !== "none");
        return { tile: item.getAttribute("data-tile"), shown: shown.map((img) => img.getAttribute("src")) };
      }),
    );
    expect(tiles.map((t) => t.tile)).toEqual(["issue-comment", "pull-request-comment", "markdown-body", "review", "review-comment", "metric-chart"]);
    for (const { tile, shown } of tiles) {
      expect(shown, tile!).toEqual([`/renders/${tile}-${tile === "metric-chart" ? 814 : 390}-${theme}.webp`]);
      const response = await request.get(shown[0]!);
      expect(response.headers()["content-type"]).toBe("image/webp");
      expect(await response.body()).toEqual(readFileSync(`build${shown[0]}`));
    }
  });
}

test("the site serves the built README as /llms.txt and the font licences as /licences.txt", async ({ request }) => {
  const llms = await request.get("/llms.txt");
  expect(llms.status()).toBe(200);
  expect(await llms.text()).toBe(readFileSync("build/llms.txt", "utf8"));  const licences = await (await request.get("/licences.txt")).text();
  for (const file of ["mona-sans-OFL.txt", "jetbrains-mono-OFL.txt"]) expect(licences).toContain(readFileSync(join("src/lib/fonts", file), "utf8").trimEnd());
  expect(licences).toContain("SIL Open Font License, Version 1.1");
});

test("with reduced motion no element transitions or animates", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  for (const path of ["/"]) {
    await page.goto(path, { waitUntil: "networkidle" });
    const moving = await page.evaluate(() =>
      [...document.querySelectorAll("*")]
        .filter((el) => {
          const style = getComputedStyle(el);
          return style.transitionDuration.split(",").some((d) => parseFloat(d) > 0) || style.animationName !== "none";
        })
        .map((el) => el.tagName),
    );
    expect(moving, path).toEqual([]);
    expect(await page.evaluate(() => document.getAnimations().length)).toBe(0);
  }
});

for (const width of WIDTHS) {
  test(`the home page loads at most 400 KB of images above the fold at ${width} px`, async ({ page, browserName }) => {
    test.skip(browserName !== "chromium", "one engine measures the bytes");
    const sizes = new Map<string, Promise<number>>();
    page.on("response", (response) => {
      if (response.request().resourceType() === "image") sizes.set(response.url(), response.body().then((body) => body.length));
    });
    await page.setViewportSize({ width, height: 900 });
    await page.goto("/", { waitUntil: "networkidle" });
    const fold = await page.evaluate(() =>
      [...document.images].filter((img) => img.checkVisibility() && img.getBoundingClientRect().top < innerHeight).map((img) => img.currentSrc),
    );
    expect(fold.length).toBeGreaterThan(0);
    const bytes = (await Promise.all([...new Set(fold)].map((src) => sizes.get(src)!))).reduce((sum, size) => sum + size, 0);
    test.info().annotations.push({ type: "images", description: `${fold.length} images above the fold, ${bytes} bytes` });
    expect(bytes).toBeLessThanOrEqual(400_000);
  });
}
