import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { basename, join } from "node:path";
import { launch, newPage } from "../lib.mjs";

const BROWSER = "141.0.7390.37";
const SANS = `"Mona Sans VF", -apple-system, BlinkMacSystemFont, "Segoe UI", "Noto Sans", Helvetica, Arial, sans-serif, "Apple Color Emoji", "Segoe UI Emoji"`;
const MONO = `ui-monospace, SFMono-Regular, "SF Mono", Menlo, Consolas, "Liberation Mono", monospace`;
const GOLDENS = process.env.GOLDENS_DIR ?? "target/goldens";
const out = process.argv[2];
if (!out) {
  console.error("usage: verify.mjs <scratch-dir>");
  process.exit(2);
}
if (out.startsWith("tests/golden")) {
  console.error("verify.mjs writes to a scratch folder, never to tests/golden");
  process.exit(2);
}
mkdirSync(out, { recursive: true });

const sha = (bytes) => createHash("sha256").update(bytes).digest("hex");
const checks = [];
const check = (name, ok, detail) => checks.push({ name, ok, ...detail });

const FACES = [
  { label: "body", wrap: [], text: "Plain prose", family: SANS, want: "NotoSans-Regular" },
  { label: "em", wrap: ["em"], text: "Italic prose", family: SANS, want: "NotoSans-Italic" },
  { label: "strong 600", wrap: ['strong style="font-weight:600"'], text: "Bold prose", family: SANS, want: "NotoSans-Bold" },
  { label: "bold italic", wrap: ['strong style="font-weight:600"', "em"], text: "Bold italic", family: SANS, want: "NotoSans-BoldItalic" },
  { label: "backtick", wrap: [], text: "`", family: SANS, want: "NotoSans-Regular" },
  { label: "cyrillic", wrap: [], text: "Привет", family: SANS, want: "NotoSans-Regular" },
  { label: "greek", wrap: [], text: "Καλημέρα", family: SANS, want: "NotoSans-Regular" },
  { label: "mono", wrap: [], text: "let x = 1;", family: MONO, want: "LiberationMono" },
  { label: "mono bold", wrap: ['b style="font-weight:700"'], text: "let x = 1;", family: MONO, want: "LiberationMono-Bold" },
  { label: "emoji", wrap: [], text: "🎉", family: SANS, want: "NotoColorEmoji" },
  { label: "cjk", wrap: [], text: "日本語の文章", family: SANS, want: "NotoSansCJKjp-Regular" },
  { label: "arabic", wrap: [], text: "مرحبا", family: SANS, want: "NotoSansArabic-Regular" },
  { label: "hebrew", wrap: [], text: "שלום", family: SANS, want: "NotoSansHebrew-Regular" },
];

const probe = (f, i) => f.wrap.map((t) => `<${t}>`).join("") + `<span id="f${i}">${f.text}</span>` + f.wrap.map((t) => `</${t.split(" ")[0]}>`).reverse().join("");

async function faces(browser) {
  const { page } = await newPage(browser, { width: 800 });
  const body = FACES.map((f, i) => `<p style="font-family:${f.family.replace(/"/g, "&quot;")};font-size:14px">${probe(f, i)}</p>`).join("");
  await page.setContent(`<!DOCTYPE html><html lang="en"><head><meta charset="utf-8"></head><body>${body}</body></html>`, { waitUntil: "load" });
  await page.evaluate(() => document.fonts.ready);
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("DOM.enable");
  await cdp.send("CSS.enable");
  const { root } = await cdp.send("DOM.getDocument", { depth: -1 });
  const result = [];
  for (const [i, f] of FACES.entries()) {
    const { nodeId } = await cdp.send("DOM.querySelector", { nodeId: root.nodeId, selector: `#f${i}` });
    const { fonts } = await cdp.send("CSS.getPlatformFontsForNode", { nodeId });
    const names = fonts.map((x) => x.postScriptName);
    result.push({ label: f.label, want: f.want, got: names, ok: names.length === 1 && names[0] === f.want });
  }
  await page.context().close();
  return result;
}

function fontFiles() {
  const lock = JSON.parse(readFileSync("assets/fonts.lock.json", "utf8"));
  const want = new Map(lock.reference.files.map((f) => [f.file, f.sha256]));
  const installed = readFileSync("/fonts.list", "utf8").trim().split("\n").filter((p) => /\.(ttf|otf|ttc)$/.test(p));
  const got = new Map(installed.map((p) => [basename(p), sha(readFileSync(p))]));
  const rows = [...new Set([...want.keys(), ...got.keys()])].sort().map((file) => ({ file, want: want.get(file) ?? null, got: got.get(file) ?? null }));
  return { rows, ok: rows.every((r) => r.want && r.want === r.got) };
}

const run = (...args) => execFileSync("node", ["tools/oracle/text-parity.mjs", ...args], { encoding: "utf8" }).trim().split("\n").pop();

function same(a, b) {
  return existsSync(a) && existsSync(b) && readFileSync(a).equals(readFileSync(b));
}

const browser = await launch();
const version = browser.version();
check("browser", version === BROWSER, { want: BROWSER, got: version });
const faceRows = await faces(browser);
await browser.close();
check("faces", faceRows.every((r) => r.ok), { rows: faceRows.filter((r) => !r.ok), count: faceRows.length });
const fonts = fontFiles();
check("font files", fonts.ok, { rows: fonts.rows.filter((r) => r.want !== r.got), count: fonts.rows.length });

for (const set of ["1", "2"]) {
  const mine = join(out, `chrome-${set}.json`);
  run("geometry", `tests/golden/synthetic/text/corpus-${set}.json`, mine);
  const layouts = JSON.parse(readFileSync(mine, "utf8")).length;
  check(`geometry ${set}`, same(mine, `tests/golden/synthetic/text/chrome-${set}.json`), { layouts });
}

for (const set of ["1", "2"]) {
  const dir = join(out, `paint-${set}`);
  run("paint", `tests/golden/synthetic/paint/cases-${set}.json`, dir);
  check(`boxes ${set}`, same(join(dir, "boxes.json"), `tests/golden/synthetic/paint/boxes-${set}.json`), {});
  const golden = join(GOLDENS, "synthetic-paint", set);
  const pngs = readdirSync(dir).filter((n) => n.endsWith(".png")).sort();
  const want = readdirSync(golden).filter((n) => n.endsWith(".png")).sort();
  const differ = want.filter((n) => !same(join(dir, n), join(golden, n)));
  check(`paint ${set}`, differ.length === 0 && pngs.length === want.length, { pngs: pngs.length, golden: want.length, differ: differ.length, first: differ.slice(0, 10) });
}

const ok = checks.every((c) => c.ok);
const env = process.env;
const record = { ok, image: env.SOSIE_IMAGE_ID, host: env.SOSIE_HOST, arch: env.SOSIE_HOST_ARCH, container: env.SOSIE_CONTAINER, date: new Date().toISOString(), browser: version, checks };
writeFileSync(join(out, "verify.json"), JSON.stringify(record, null, 2) + "\n");
for (const c of checks) console.error(`${c.ok ? "ok  " : "FAIL"} ${c.name}${c.differ !== undefined ? ` (${c.differ} of ${c.golden} PNGs differ)` : ""}`);
process.exit(ok ? 0 : 1);
