import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { inParity, resolved } from "./gallery.mjs";

export const SLOTS = "site/renders.json";
export const LOCK = "site/renders.lock.json";
export const THEMES = ["light", "dark"];

const readJson = (root, path) => JSON.parse(readFileSync(join(root, path), "utf8"));

const NESTING = /<\/?(?:p|ul|ol|blockquote|div|pre|table|details)\b[^>]*>/g;

export function topLevel(html) {
  const blocks = [];
  let lines = [];
  let depth = 0;
  for (const line of html.split("\n")) {
    lines.push(line);
    for (const [tag] of line.matchAll(NESTING)) depth += tag.startsWith("</") ? -1 : 1;
    if (depth === 0) {
      blocks.push(lines.join("\n"));
      lines = [];
    }
  }
  if (lines.length) throw new Error(`unclosed block: ${lines[0]}`);
  return blocks;
}

function markdown(root, picks) {
  const html = picks.map(([fixture, index]) => {
    const source = readJson(root, `tests/fixtures/github/markdown/${fixture}.json`);
    if (source.suite !== "parity") throw new Error(`${fixture}: fixture is not in the parity suite`);
    const block = topLevel(source.markdownHtml)[index];
    if (block === undefined) throw new Error(`${fixture}: no block ${index}`);
    return block;
  });
  return { kind: "markdown", body: { html: html.join("\n"), origin: "markdown-endpoint" } };
}

function review(root, { fixture, now }) {
  if (!inParity(root, fixture)) throw new Error(`${fixture}: fixture is not in the parity suite`);
  const source = readJson(root, `tests/fixtures/github/review/resolved/${fixture}.json`);
  return now ? { ...source, now } : source;
}

const fromFile = (root, slot) => readFileSync(join(root, slot.input), "utf8");

const BUILDERS = {
  comment: (root, slot) => JSON.stringify(resolved(root, { id: slot.id, fixture: slot.fixture, width: 390 })),
  markdown: (root, slot) => JSON.stringify(markdown(root, slot.blocks)),
  review: (root, slot) => JSON.stringify(review(root, slot)),
  example: fromFile,
  chart: fromFile,
};

/** @typedef {"light" | "dark"} Theme */
/** @typedef {{ id: string, fixture?: string, source?: string, export: "render" | "chart", widths: number[], input: string }} Slot */

/** @returns {Slot[]} */
export function slots(root, file = SLOTS) {
  return JSON.parse(readFileSync(resolve(root, file), "utf8")).slots.map((slot) => {
    const build = BUILDERS[slot.build];
    if (!build) throw new Error(`${slot.id}: unknown builder ${slot.build}`);
    return { id: slot.id, fixture: slot.fixture, source: slot.input, export: slot.build === "chart" ? "chart" : "render", widths: slot.widths, input: build(root, slot) };
  });
}

/** @typedef {"png" | "webp"} Format */
/** @type {Format[]} */
export const FORMATS = ["png", "webp"];

/** @param {string} id @param {number} width @param {Theme} theme @param {Format} format */
export const name = (id, width, theme, format) => `${id}-${width}-${theme}.${format}`;

/** @param {Slot[]} list @returns {{ slot: Slot, width: number, theme: Theme, format: Format, file: string }[]} */
export function images(list) {
  return list.flatMap((slot) =>
    slot.widths.flatMap((width) =>
      THEMES.flatMap((theme) => FORMATS.map((format) => ({ slot, width, theme, format, file: name(slot.id, width, theme, format) }))),
    ),
  );
}

export const sha256 = (bytes) => createHash("sha256").update(bytes).digest("hex");

export function native(root, bin) {
  const work = mkdtempSync(join(tmpdir(), "slots-"));
  try {
    const hashes = {};
    for (const slot of slots(root)) {
      const input = join(work, `${slot.id}.json`);
      writeFileSync(input, slot.input);
      for (const width of slot.widths) {
        for (const format of FORMATS) {
          const prefix = join(work, `${slot.id}-${width}`);
          execFileSync(bin, [slot.export, input, prefix, "--width", String(width), "--format", format], {
            stdio: ["ignore", "ignore", "inherit"],
          });
          for (const theme of THEMES) hashes[name(slot.id, width, theme, format)] = sha256(readFileSync(`${prefix}-${theme}.${format}`));
        }
      }
    }
    return hashes;
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
}

export function compare(want, have) {
  const errors = [];
  for (const [file, hash] of Object.entries(want)) {
    if (!(file in have)) errors.push(`${file}: missing`);
    else if (have[file] !== hash) errors.push(`${file}: ${have[file]} differs from ${hash}`);
  }
  for (const file of Object.keys(have)) if (!(file in want)) errors.push(`${file}: not in ${LOCK}`);
  return errors;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [mode, bin] = process.argv.slice(2);
  if (!["--check", "--bless"].includes(mode) || !bin) {
    console.error("usage: node tools/slots.mjs --check | --bless <sosie binary>");
    process.exit(2);
  }
  const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
  const hashes = native(root, resolve(bin));
  if (mode === "--bless") {
    writeFileSync(join(root, LOCK), `${JSON.stringify(hashes, null, 2)}\n`);
    console.log(`wrote ${LOCK}: ${Object.keys(hashes).length} renders`);
  } else {
    const errors = compare(readJson(root, LOCK), hashes);
    if (errors.length) {
      console.error(errors.join("\n"));
      process.exit(1);
    }
    console.log(`slots ok: ${Object.keys(hashes).length} native renders match ${LOCK}`);
  }
}
